use std::{
    cell::RefCell,
    collections::BTreeMap,
    mem,
    rc::{Rc, Weak},
};

use js_sys::{Array, Function, Promise, Reflect};
use serde_json::Value;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{AudioContext, AudioContextState, AudioScheduledSourceNode, Event};

use crate::{
    capability::{Completion, Delivery, Gate, UNKNOWN, unprovided},
    sound::{AudioRequest, Format},
    track::{Segment, Track, Whole, finished, resumed},
};

pub(crate) type Respond = Rc<dyn Fn(Completion)>;
type Listener = Closure<dyn FnMut(Event)>;

const LEAD: f64 = 0.02;
const AHEAD: f64 = 0.5;
const SEGMENTS: u32 = 10;
const STARTING: i32 = 1000;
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

fn activated() -> Option<bool> {
    let navigator = web_sys::window().map_or_default(|window| JsValue::from(window.navigator()));
    let activation =
        Reflect::get(&navigator, &JsValue::from_str("userActivation")).unwrap_or_default();
    if activation.is_undefined() {
        return None;
    }
    Some(
        Reflect::get(&activation, &JsValue::from_str("hasBeenActive"))
            .ok()
            .and_then(|active| active.as_bool())
            .unwrap_or(false),
    )
}

fn bounded(promise: &Promise) -> Promise {
    let timer = Promise::new(&mut |resolve: Function, _| {
        if let Some(window) = web_sys::window() {
            drop(window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, STARTING));
        }
    });
    Promise::race(&Array::of2(promise, &timer))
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
    let node: AudioScheduledSourceNode = source.clone().into();
    let started = source
        .connect_with_audio_node(&context.destination())
        .and_then(|_| {
            node.set_onended(Some(ended));
            node.start_with_when(at)
        });
    if let Err(error) = started {
        halted(&node);
        return Err(error);
    }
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
    fn pump(&mut self, ended: &Function) -> Result<(), String> {
        let rate = self.rate;
        let most = usize::try_from((rate / SEGMENTS).max(1)).unwrap_or(1);
        let now = self.context.current_time();
        self.next = resumed(
            self.next,
            frames(now, rate),
            frames(LEAD, rate),
            self.sources.is_empty(),
        );
        let horizon = frames(now + AHEAD, rate);
        while self.next < horizon {
            let Some(segment) = self.track.segment(most) else {
                return Ok(());
            };
            match scheduled(&self.context, &segment, seconds(self.next, rate), ended) {
                Ok(node) => self.sources.push((node, segment.charge)),
                Err(error) => {
                    self.halt();
                    self.track.stop();
                    return Err(format!(
                        "tx.audio could not play the sound: {}",
                        described(&error)
                    ));
                }
            }
            self.next += u64::try_from(segment.frames).unwrap_or(u64::MAX);
        }
        Ok(())
    }

    fn halt(&mut self) {
        for (node, _) in mem::take(&mut self.sources) {
            halted(&node);
        }
    }
}

enum Slot {
    Live(Playing),
    Over(Track),
}

impl Slot {
    fn track(&mut self) -> &mut Track {
        match self {
            Self::Live(playing) => &mut playing.track,
            Self::Over(track) => track,
        }
    }
}

struct Outputs {
    context: Option<AudioContext>,
    generation: u64,
    starting: usize,
    playbacks: BTreeMap<u32, Slot>,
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
        let over = self
            .playbacks
            .get_mut(&id)
            .is_some_and(|slot| slot.track().over().is_some());
        if !over {
            return;
        }
        let Some(slot) = self.playbacks.remove(&id) else {
            return;
        };
        let mut track = match slot {
            Slot::Live(mut playing) => {
                playing.halt();
                playing.track
            }
            Slot::Over(track) => track,
        };
        if let Some((asked, over)) = track.answer() {
            self.answer(asked, Ok(Delivery::value(Value::from(over))));
        }
        self.playbacks.insert(id, Slot::Over(track));
        self.idle();
    }

    fn advance(&mut self, id: u32) -> Result<(), String> {
        let pumped = match self.playbacks.get_mut(&id) {
            Some(Slot::Live(playing)) => playing.pump(&self.ended),
            _ => Ok(()),
        };
        self.settle(id);
        pumped
    }

    fn idle(&mut self) {
        let live = self
            .playbacks
            .values()
            .any(|slot| matches!(slot, Slot::Live(_)));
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
            if context.state() != AudioContextState::Closed {
                return Ok(context.clone());
            }
            context.set_onstatechange(None);
            self.context = None;
            self.stop_all();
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
            if let Some(slot) = self.playbacks.get_mut(&id) {
                slot.track().stop();
            }
            self.settle(id);
        }
        self.idle();
    }

    fn ended(&mut self, target: &JsValue) {
        let found = self.playbacks.iter_mut().find_map(|(id, slot)| {
            let Slot::Live(playing) = slot else {
                return None;
            };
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
        if let Some(slot) = self.playbacks.get_mut(&id) {
            slot.track().played(charge);
        }
        drop(self.advance(id));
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
        let mut playing = Playing {
            track,
            context: context.clone(),
            rate,
            sources: Vec::new(),
            next: 0,
        };
        if let Err(reason) = playing.pump(&self.ended) {
            self.answer(id, Err(reason));
            return self.idle();
        }
        self.playbacks.insert(id, Slot::Live(playing));
        self.answer(id, Ok(Delivery::value(Value::Null)));
        self.settle(id);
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
            let running = self
                .shared
                .borrow()
                .context
                .as_ref()
                .is_some_and(|context| context.state() == AudioContextState::Running);
            let activation = activated();
            if !running && activation == Some(false) {
                return Err(INACTIVE.to_owned());
            }
            let whole = request
                .whole
                .then(|| finished(request.format, &bytes.unwrap_or_default()))
                .transpose()?;
            Ok((request.format, whole, activation.is_some()))
        });
        let (format, whole, reported) = match checked {
            Ok(checked) => checked,
            Err(refusal) => return self.with(|outputs| outputs.answer(id, Err(refusal))),
        };
        let mut opened = None;
        self.with(|outputs| match outputs.opened() {
            Ok(context) => {
                outputs.starting += 1;
                opened = Some((context, outputs.generation));
            }
            Err(refusal) => outputs.answer(id, Err(refusal)),
        });
        if let Some((context, generation)) = opened {
            let shared = Rc::downgrade(&self.shared);
            let reply = Rc::clone(&self.reply);
            spawn_local(start(
                id,
                (context, generation, reported),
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
                .map_or(Err(UNKNOWN.to_owned()), |slot| slot.track().write(&bytes));
            let pumped = outputs.advance(playback);
            outputs.answer(
                id,
                written.and(pumped).map(|()| Delivery::value(Value::Null)),
            );
        });
    }

    pub(crate) fn close(&self, json: &str) {
        self.with(|outputs| {
            let Some(id) = identified(json) else {
                return;
            };
            if let Some(slot) = outputs.playbacks.get_mut(&id) {
                drop(slot.track().close());
            }
            drop(outputs.advance(id));
        });
    }

    pub(crate) fn stop(&self, json: &str) {
        self.with(|outputs| {
            let Some(id) = identified(json) else {
                return;
            };
            if let Some(slot) = outputs.playbacks.get_mut(&id) {
                slot.track().stop();
            }
            outputs.settle(id);
        });
    }

    pub(crate) fn wait(&self, id: u32, json: &str) {
        self.with(|outputs| {
            let playback = identified(json);
            let waited = playback
                .and_then(|playback| outputs.playbacks.get_mut(&playback))
                .map_or(Err(UNKNOWN.to_owned()), |slot| slot.track().wait(id));
            match (waited, playback) {
                (Ok(()), Some(playback)) => outputs.settle(playback),
                (Err(refusal), _) => outputs.answer(id, Err(refusal)),
                (Ok(()), None) => {}
            }
        });
    }

    pub(crate) fn release(&self, json: &str) {
        self.with(|outputs| {
            let Some(slot) = identified(json).and_then(|id| outputs.playbacks.remove(&id)) else {
                return;
            };
            if let Slot::Live(mut playing) = slot {
                playing.track.stop();
                playing.halt();
            }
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
    (context, generation, reported): (AudioContext, u64, bool),
    (format, whole): (Format, Option<Whole>),
    shared: Weak<RefCell<Outputs>>,
    reply: Respond,
) {
    let resumed = match context.resume() {
        Ok(promise) => JsFuture::from(bounded(&promise)).await.map(drop),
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
            let refusal = if reported {
                format!(
                    "tx.audio could not start the playback: {}",
                    described(&error)
                )
            } else {
                INACTIVE.to_owned()
            };
            outputs.answer(id, Err(refusal));
            return outputs.idle();
        }
        outputs.started(id, &context, format, whole);
    });
}
