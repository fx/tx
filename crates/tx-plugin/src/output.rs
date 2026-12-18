use std::{
    cell::RefCell,
    collections::BTreeMap,
    mem,
    rc::{Rc, Weak},
};

use js_sys::{Function, Reflect};
use serde_json::Value;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{AudioContext, AudioContextState, AudioScheduledSourceNode, Event};

use crate::{
    capability::{Completion, Delivery, Gate, UNKNOWN, unprovided},
    sound::{AudioRequest, Format},
    track::{Segment, Track, Whole, finished},
};

pub(crate) type Respond = Rc<dyn Fn(Completion)>;
type Listener = Closure<dyn FnMut(Event)>;

const LEAD: f64 = 0.02;
const AHEAD: f64 = 0.5;
const SEGMENTS: u32 = 10;
const INACTIVE: &str = "tx.audio could not start the playback: the browser plays sound only once the page has been clicked or a key pressed on it";
const SILENCED: &str = "tx.audio could not start the playback: the page's sound was stopped";

#[expect(
    clippy::cast_precision_loss,
    reason = "a count of frames stays far below 2^53, which f64 holds exactly"
)]
fn seconds(frames: u64, rate: u32) -> f64 {
    frames as f64 / f64::from(rate)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is clamped to zero and rounded up, and a count of frames or a sample rate stays far below 2^53"
)]
fn whole(value: f64) -> u64 {
    value.max(0.0).ceil() as u64
}

fn frames(seconds: f64, rate: u32) -> u64 {
    whole(seconds * f64::from(rate))
}

fn described(value: &JsValue) -> String {
    value
        .dyn_ref::<js_sys::Error>()
        .map(|error| String::from(error.message()))
        .or_else(|| value.as_string())
        .unwrap_or_else(|| String::from("an unknown error"))
}

fn provided() -> Result<(), String> {
    let window = web_sys::window().map_or_default(JsValue::from);
    let constructor = Reflect::get(&window, &JsValue::from_str("AudioContext")).unwrap_or_default();
    if constructor.is_function() {
        Ok(())
    } else {
        Err(unprovided("audio", ": this browser offers no Web Audio"))
    }
}

fn activated() -> bool {
    let navigator = web_sys::window().map_or_default(|window| JsValue::from(window.navigator()));
    let activation =
        Reflect::get(&navigator, &JsValue::from_str("userActivation")).unwrap_or_default();
    if activation.is_undefined() {
        return true;
    }
    Reflect::get(&activation, &JsValue::from_str("hasBeenActive"))
        .ok()
        .and_then(|active| active.as_bool())
        .unwrap_or(false)
}

fn identified(json: &str) -> Option<u32> {
    serde_json::from_str::<u32>(json).ok()
}

fn input(json: &str) -> Option<u32> {
    let value: Value = serde_json::from_str(json).ok()?;
    u32::try_from(value.get("playback")?.as_u64()?).ok()
}

fn halted(node: &AudioScheduledSourceNode) {
    node.set_onended(None);
    drop(node.stop());
    drop(node.disconnect());
}

fn scheduled(
    context: &AudioContext,
    segment: &Segment,
    at: f64,
    ended: &Function,
) -> Result<AudioScheduledSourceNode, JsValue> {
    let length = u32::try_from(segment.frames).unwrap_or(u32::MAX);
    let buffer =
        context.create_buffer(u32::from(segment.channels), length, context.sample_rate())?;
    let width = usize::from(segment.channels);
    let mut plane = vec![0.0; segment.frames];
    for channel in 0..segment.channels {
        let samples = segment.samples.iter().skip(usize::from(channel));
        for (to, from) in plane.iter_mut().zip(samples.step_by(width)) {
            *to = *from;
        }
        buffer.copy_to_channel(&plane, i32::from(channel))?;
    }
    let source = context.create_buffer_source()?;
    source.set_buffer(Some(&buffer));
    source.connect_with_audio_node(&context.destination())?;
    let node: AudioScheduledSourceNode = source.into();
    node.set_onended(Some(ended));
    node.start_with_when(at)?;
    Ok(node)
}

struct Playing {
    track: Track,
    context: AudioContext,
    rate: u32,
    sources: Vec<(AudioScheduledSourceNode, usize)>,
    next: u64,
}

impl Playing {
    fn pump(&mut self, ended: &Function) {
        let rate = self.rate;
        let most = usize::try_from((rate / SEGMENTS).max(1)).unwrap_or(1);
        let now = self.context.current_time();
        if self.sources.is_empty() {
            self.next = self.next.max(frames(now + LEAD, rate));
        }
        let horizon = frames(now + AHEAD, rate);
        while self.next < horizon {
            let Some(segment) = self.track.segment(most) else {
                return;
            };
            let Ok(node) = scheduled(&self.context, &segment, seconds(self.next, rate), ended)
            else {
                self.track.stop();
                return;
            };
            self.sources.push((node, segment.charge));
            self.next += u64::try_from(segment.frames).unwrap_or(u64::MAX);
        }
    }

    fn halt(&mut self) {
        for (node, _) in mem::take(&mut self.sources) {
            halted(&node);
        }
    }
}

struct Outputs {
    context: Option<AudioContext>,
    generation: u64,
    starting: usize,
    playbacks: BTreeMap<u32, Playing>,
    answers: Vec<Completion>,
    ended: Function,
    changed: Function,
    _listeners: [Listener; 2],
}

impl Outputs {
    fn answer(&mut self, id: u32, outcome: Result<Delivery, String>) {
        self.answers.push(Completion { id, outcome });
    }

    fn settle(&mut self, id: u32) {
        let Some(playing) = self.playbacks.get_mut(&id) else {
            return;
        };
        if playing.track.over().is_none() {
            return;
        }
        playing.halt();
        if let Some((asked, over)) = playing.track.answer() {
            self.answer(asked, Ok(Delivery::value(Value::from(over))));
        }
        self.idle();
    }

    fn advance(&mut self, id: u32) {
        if let Some(playing) = self.playbacks.get_mut(&id) {
            playing.pump(&self.ended);
        }
        self.settle(id);
    }

    fn idle(&mut self) {
        let live = self
            .playbacks
            .values()
            .any(|playing| playing.track.over().is_none());
        if live || self.starting > 0 {
            return;
        }
        if let Some(context) = self.context.take() {
            context.set_onstatechange(None);
            drop(context.close());
        }
    }

    fn opened(&mut self) -> Result<AudioContext, String> {
        if let Some(context) = &self.context {
            return Ok(context.clone());
        }
        let context = AudioContext::new().map_err(|error| {
            format!(
                "tx.audio could not open an output device: {}",
                described(&error)
            )
        })?;
        context.set_onstatechange(Some(&self.changed));
        self.context = Some(context.clone());
        Ok(context)
    }

    fn stop_all(&mut self) {
        self.generation += 1;
        self.starting = 0;
        let ids: Vec<u32> = self.playbacks.keys().copied().collect();
        for id in ids {
            if let Some(playing) = self.playbacks.get_mut(&id) {
                playing.track.stop();
            }
            self.settle(id);
        }
        self.idle();
    }

    fn ended(&mut self, target: &JsValue) {
        let found = self.playbacks.iter_mut().find_map(|(id, playing)| {
            let at = playing
                .sources
                .iter()
                .position(|(node, _)| AsRef::<JsValue>::as_ref(node) == target)?;
            Some((*id, playing.sources.remove(at)))
        });
        let Some((id, (node, charge))) = found else {
            return;
        };
        node.set_onended(None);
        drop(node.disconnect());
        if let Some(playing) = self.playbacks.get_mut(&id) {
            playing.track.played(charge);
        }
        self.advance(id);
    }

    fn changed(&mut self, target: &JsValue) {
        let lost = self.context.as_ref().is_some_and(|context| {
            AsRef::<JsValue>::as_ref(context) == target
                && context.state() == AudioContextState::Closed
        });
        if lost {
            self.context = None;
            self.stop_all();
        }
    }

    fn started(&mut self, id: u32, context: &AudioContext, format: Format, whole: Option<Whole>) {
        let rate = format!("{:.0}", context.sample_rate())
            .parse::<u32>()
            .unwrap_or(1);
        let track = whole.map_or_else(
            || Track::streamed(format, rate),
            |whole| Track::whole(whole, rate),
        );
        self.playbacks.insert(
            id,
            Playing {
                track,
                context: context.clone(),
                rate,
                sources: Vec::new(),
                next: 0,
            },
        );
        self.answer(id, Ok(Delivery::value(Value::Null)));
        self.advance(id);
    }
}

pub(crate) struct Output {
    shared: Rc<RefCell<Outputs>>,
    reply: Respond,
}

fn flushed(shared: &Rc<RefCell<Outputs>>, reply: &Respond, work: impl FnOnce(&mut Outputs)) {
    let answers = {
        let mut outputs = shared.borrow_mut();
        work(&mut outputs);
        mem::take(&mut outputs.answers)
    };
    for answer in answers {
        reply(answer);
    }
}

fn listener(
    shared: &Weak<RefCell<Outputs>>,
    reply: &Respond,
    work: fn(&mut Outputs, &JsValue),
) -> Listener {
    let shared = Weak::clone(shared);
    let reply = Rc::clone(reply);
    Closure::new(move |event: Event| {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let target = event.target().map_or_default(JsValue::from);
        flushed(&shared, &reply, |outputs| work(outputs, &target));
    })
}

impl Output {
    pub(crate) fn new(reply: Respond) -> Self {
        let shared = Rc::new_cyclic(|weak: &Weak<RefCell<Outputs>>| {
            let ended = listener(weak, &reply, Outputs::ended);
            let changed = listener(weak, &reply, Outputs::changed);
            RefCell::new(Outputs {
                context: None,
                generation: 0,
                starting: 0,
                playbacks: BTreeMap::new(),
                answers: Vec::new(),
                ended: ended.as_ref().unchecked_ref::<Function>().clone(),
                changed: changed.as_ref().unchecked_ref::<Function>().clone(),
                _listeners: [ended, changed],
            })
        });
        Self { shared, reply }
    }

    fn with(&self, work: impl FnOnce(&mut Outputs)) {
        flushed(&self.shared, &self.reply, work);
    }

    pub(crate) fn play(&self, id: u32, gate: &Gate, json: &str, bytes: Option<Vec<u8>>) {
        let checked = AudioRequest::parse(json).and_then(|request| {
            gate.audio()?;
            provided()?;
            let whole = request
                .whole
                .then(|| finished(request.format, &bytes.unwrap_or_default()))
                .transpose()?;
            Ok((request.format, whole))
        });
        let (format, whole) = match checked {
            Ok(checked) => checked,
            Err(refusal) => return self.with(|outputs| outputs.answer(id, Err(refusal))),
        };
        let mut opened = None;
        self.with(|outputs| {
            let running = outputs
                .context
                .as_ref()
                .is_some_and(|context| context.state() == AudioContextState::Running);
            if !running && !activated() {
                return outputs.answer(id, Err(INACTIVE.to_owned()));
            }
            match outputs.opened() {
                Ok(context) => {
                    outputs.starting += 1;
                    opened = Some((context, outputs.generation));
                }
                Err(refusal) => outputs.answer(id, Err(refusal)),
            }
        });
        if let Some((context, generation)) = opened {
            let shared = Rc::downgrade(&self.shared);
            let reply = Rc::clone(&self.reply);
            spawn_local(start(
                id,
                context,
                generation,
                (format, whole),
                shared,
                reply,
            ));
        }
    }

    pub(crate) fn write(&self, id: u32, json: &str, bytes: Option<Vec<u8>>) {
        self.with(|outputs| {
            let found = input(json)
                .zip(bytes)
                .filter(|(playback, _)| outputs.playbacks.contains_key(playback));
            let Some((playback, bytes)) = found else {
                return outputs.answer(id, Err(UNKNOWN.to_owned()));
            };
            let written = outputs
                .playbacks
                .get_mut(&playback)
                .map_or(Err(UNKNOWN.to_owned()), |playing| {
                    playing.track.write(&bytes)
                });
            outputs.advance(playback);
            outputs.answer(id, written.map(|()| Delivery::value(Value::Null)));
        });
    }

    pub(crate) fn close(&self, json: &str) {
        self.with(|outputs| {
            let Some(id) = identified(json) else {
                return;
            };
            if let Some(playing) = outputs.playbacks.get_mut(&id) {
                drop(playing.track.close());
            }
            outputs.advance(id);
        });
    }

    pub(crate) fn stop(&self, json: &str) {
        self.with(|outputs| {
            let Some(id) = identified(json) else {
                return;
            };
            if let Some(playing) = outputs.playbacks.get_mut(&id) {
                playing.track.stop();
            }
            outputs.settle(id);
        });
    }

    pub(crate) fn wait(&self, id: u32, json: &str) {
        self.with(|outputs| {
            let playback = identified(json);
            let waited = playback
                .and_then(|playback| outputs.playbacks.get_mut(&playback))
                .map_or(Err(UNKNOWN.to_owned()), |playing| playing.track.wait(id));
            match (waited, playback) {
                (Ok(()), Some(playback)) => outputs.settle(playback),
                (Err(refusal), _) => outputs.answer(id, Err(refusal)),
                (Ok(()), None) => {}
            }
        });
    }

    pub(crate) fn release(&self, json: &str) {
        self.with(|outputs| {
            let Some(mut playing) = identified(json).and_then(|id| outputs.playbacks.remove(&id))
            else {
                return;
            };
            playing.track.stop();
            playing.halt();
            outputs.idle();
        });
    }

    pub(crate) fn forget(&self) {
        let mut outputs = self.shared.borrow_mut();
        outputs.stop_all();
        outputs.answers.clear();
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.forget();
    }
}

async fn start(
    id: u32,
    context: AudioContext,
    generation: u64,
    (format, whole): (Format, Option<Whole>),
    shared: Weak<RefCell<Outputs>>,
    reply: Respond,
) {
    let resumed = match context.resume() {
        Ok(promise) => JsFuture::from(promise).await.map(drop),
        Err(error) => Err(error),
    };
    let Some(shared) = shared.upgrade() else {
        return;
    };
    flushed(&shared, &reply, |outputs| {
        if outputs.generation != generation {
            return outputs.answer(id, Err(SILENCED.to_owned()));
        }
        outputs.starting = outputs.starting.saturating_sub(1);
        let running = resumed.and_then(|()| {
            if context.state() == AudioContextState::Running {
                Ok(())
            } else {
                Err(JsValue::from_str("the output did not start"))
            }
        });
        if let Err(error) = running {
            outputs.answer(
                id,
                Err(format!(
                    "tx.audio could not start the playback: {}",
                    described(&error)
                )),
            );
            return outputs.idle();
        }
        outputs.started(id, &context, format, whole);
    });
}
