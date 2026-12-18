use std::{
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{Context, TALL, displays, function, letter};
use crate::{fixtures, page::Page};

const PATIENCE: Duration = Duration::from_secs(20);
const STEP: Duration = Duration::from_millis(25);
const INACTIVE: &str = "tx.audio could not start the playback: the browser plays sound only once the page has been clicked or a key pressed on it";
const REFUSED: &str = "tx.audio could not play the sound: refused for the test";
const UNREPORTED: &str = "Object.defineProperty(Navigator.prototype, \"userActivation\", { get: () => undefined, configurable: true }); window.txAudio.hold = true;";
const WITHOUT_WEB_AUDIO: &str =
    "Object.defineProperty(window, \"AudioContext\", { value: undefined, configurable: true });";

const RECORDER: &str = r#"(() => {
  const recorded = { contexts: [], started: [], stopped: 0, fail: 0, hold: false, quiet: false };
  Object.defineProperty(window, "txAudio", { value: recorded });
  const Native = window.AudioContext;
  window.AudioContext = class extends Native {
    constructor(options) {
      super({ ...options, sampleRate: RATE });
      recorded.contexts.push(this);
    }
    resume() {
      if (!recorded.hold) return super.resume();
      recorded.resumed = performance.now();
      return new Promise(() => {});
    }
    get onstatechange() {
      return super.onstatechange;
    }
    set onstatechange(handler) {
      super.onstatechange = recorded.quiet ? null : handler;
    }
  };
  for (const prototype of [AudioBufferSourceNode.prototype, AudioScheduledSourceNode.prototype]) {
    for (const name of ["start", "stop"]) {
      if (!Object.prototype.hasOwnProperty.call(prototype, name)) continue;
      const original = prototype[name];
      prototype[name] = function (...args) {
        if (name === "start" && recorded.fail > 0) {
          recorded.fail -= 1;
          throw new Error("refused for the test");
        }
        if (name === "stop") {
          recorded.stopped += 1;
        } else {
          let peak = 0;
          for (let channel = 0; channel < this.buffer.numberOfChannels; channel += 1) {
            for (const sample of this.buffer.getChannelData(channel)) peak = Math.max(peak, Math.abs(sample));
          }
          recorded.started.push({
            context: recorded.contexts.indexOf(this.context),
            when: args[0] ?? 0,
            frames: this.buffer.length,
            rate: this.buffer.sampleRate,
            channels: this.buffer.numberOfChannels,
            peak,
          });
        }
        return original.apply(this, args);
      };
    }
  }
})();"#;

pub fn recorder(rate: u32) -> String {
    RECORDER.replace("RATE", &rate.to_string())
}

#[derive(Clone, Copy, Debug)]
struct Started {
    context: i64,
    when: f64,
    frames: u64,
    rate: f64,
    channels: u64,
    peak: f64,
}

fn started(page: &mut Page<'_>) -> Result<Vec<Started>, String> {
    let recorded = page.evaluate("JSON.stringify(window.txAudio.started)")?;
    let list: Vec<Value> = serde_json::from_str(recorded.as_str().unwrap_or("null"))
        .map_err(|error| format!("the page recorded no started sources: {error}"))?;
    Ok(list
        .iter()
        .map(|entry| Started {
            context: entry["context"].as_i64().unwrap_or(-1),
            when: entry["when"].as_f64().unwrap_or_default(),
            frames: entry["frames"].as_u64().unwrap_or_default(),
            rate: entry["rate"].as_f64().unwrap_or_default(),
            channels: entry["channels"].as_u64().unwrap_or_default(),
            peak: entry["peak"].as_f64().unwrap_or_default(),
        })
        .collect())
}

fn number(page: &mut Page<'_>, expression: &str) -> Result<u64, String> {
    let value = page.evaluate(expression)?;
    value
        .as_u64()
        .ok_or_else(|| format!("{expression} is not a count: {value}"))
}

fn until(page: &mut Page<'_>, what: &str, expression: &str) -> Result<(), String> {
    let began = Instant::now();
    loop {
        if page.evaluate(expression)?.as_bool() == Some(true) {
            return Ok(());
        }
        if began.elapsed() > PATIENCE {
            return Err(format!("timed out waiting for {what}"));
        }
        thread::sleep(STEP);
    }
}

fn played(
    page: &mut Page<'_>,
    after: usize,
    peak: f64,
    frames: u64,
    channels: u64,
) -> Result<String, String> {
    let sources: Vec<Started> = started(page)?
        .into_iter()
        .skip(after)
        .filter(|source| (source.peak - peak).abs() < 1e-3)
        .collect();
    let total: u64 = sources.iter().map(|source| source.frames).sum();
    if total != frames || sources.iter().any(|source| source.channels != channels) {
        return Err(format!(
            "the page scheduled {total} frames, not {frames} of {channels} channels at a peak of {peak}: {sources:?}"
        ));
    }
    for pair in sources.windows(2) {
        let end = pair[0].when
            + f64::from(u32::try_from(pair[0].frames).unwrap_or(u32::MAX)) / pair[0].rate;
        if pair[1].when < end - 1e-6 || pair[1].context != pair[0].context {
            return Err(format!(
                "the page overlapped segments of one playback: {pair:?}"
            ));
        }
    }
    let rate = sources.first().map_or(0.0, |source| source.rate);
    Ok(format!(
        "{frames} frames of {channels} channels in {} segments at {rate} Hz, peak {peak}",
        sources.len()
    ))
}

fn heard(page: &mut Page<'_>, key: &'static str, shown: &str) -> Result<usize, String> {
    let before = started(page)?.len();
    page.key(&letter(key).down)?;
    displays(page, shown, shown)?;
    Ok(before)
}

pub fn audible(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    context.deployment.audible()?;
    context.deployment.offer(&[fixtures::AUDIBLE])?;
    let outcome = hearing(context);
    context.deployment.offer(&[])?;
    outcome
}

fn hearing(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let url = context.server.address("?plugin=audible");
    let mut page = Page::prepared(context.browser, &url, TALL, &[&recorder(44_100)])?;
    displays(
        &mut page,
        "audible needs your approval",
        "audio: play sound",
    )?;
    let mut notes = vec![String::from(
        "the approval request showed audio: play sound",
    )];
    page.key(&letter("y").down)?;
    displays(&mut page, "start 1: ended", "start 1: ended")?;
    notes.push(played(&mut page, 0, 0.5, 2205, 1)?);
    notes.extend(kinds(&mut page)?);
    notes.extend(lost(&mut page)?);
    page.close()?;
    let mut page = Page::prepared(context.browser, &url, TALL, &[&recorder(48_000)])?;
    notes.push(displays(&mut page, "start 1: Error", INACTIVE)?);
    if number(&mut page, "window.txAudio.contexts.length")? != 0 {
        return Err(String::from(
            "a playback refused for want of a user activation opened an audio context",
        ));
    }
    page.click()?;
    let before = heard(&mut page, "w", "whole 1: ended")?;
    notes.push(played(&mut page, before, 0.5, 9600, 1)?);
    let before = heard(&mut page, "h", "high 1: ended")?;
    notes.push(played(&mut page, before, 0.5, 4800, 2)?);
    page.close()?;
    notes.extend(refused(context)?);
    notes.extend(faults(context)?);
    Ok(notes)
}

fn closed(page: &mut Page<'_>, what: &str) -> Result<(), String> {
    until(
        page,
        what,
        "window.txAudio.contexts.length > 0 && window.txAudio.contexts.every((context) => context.state === \"closed\")",
    )
}

fn faults(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let url = context.server.address("?plugin=audible");
    let mut notes = Vec::new();
    let mut page = Page::prepared(
        context.browser,
        &url,
        TALL,
        &[&recorder(48_000), UNREPORTED],
    )?;
    displays(&mut page, "start 1: Error", INACTIVE)?;
    let waited = page
        .evaluate("performance.now() - window.txAudio.resumed")?
        .as_f64()
        .ok_or("the page recorded no held start")?;
    if !(1000.0..2500.0).contains(&waited) {
        return Err(format!(
            "a start held without a reported user activation was refused {waited:.0} ms after it began, not within its one-second bound"
        ));
    }
    closed(&mut page, "the context a held start opened to close")?;
    notes.push(format!(
        "without a reported user activation, a start held past the bound was refused {waited:.0} ms after it began and its context closed"
    ));
    page.close()?;
    let mut page = Page::prepared(context.browser, &url, TALL, &[&recorder(48_000)])?;
    displays(&mut page, "start 1: Error", INACTIVE)?;
    page.click()?;
    page.evaluate("window.txAudio.fail = 1")?;
    page.key(&letter("w").down)?;
    let whole = format!("whole 1: Error: {REFUSED}");
    displays(&mut page, "whole 1: Error", &whole)?;
    closed(
        &mut page,
        "the context of a playback that could not be scheduled to close",
    )?;
    notes.push(whole);
    page.evaluate("window.txAudio.fail = 1")?;
    page.key(&letter("f").down)?;
    let failing = format!("failing 1: Error: {REFUSED}, then stopped");
    displays(&mut page, "failing 1: Error", &failing)?;
    closed(
        &mut page,
        "the context of a write that could not be scheduled to close",
    )?;
    notes.push(failing);
    notes.push(unannounced(&mut page)?);
    let contexts = number(&mut page, "window.txAudio.contexts.length")?;
    heard(&mut page, "u", "unwaited 1: started")?;
    until(
        &mut page,
        "the context of a playback nobody waited for to close",
        &format!(
            "window.txAudio.contexts.length === {} && window.txAudio.contexts.at(-1).state === \"closed\"",
            contexts + 1
        ),
    )?;
    notes.push(String::from(
        "a playback nobody waited for closed its context once it ended",
    ));
    page.close()?;
    Ok(notes)
}

fn unannounced(page: &mut Page<'_>) -> Result<String, String> {
    page.evaluate("window.txAudio.quiet = true")?;
    page.key(&letter("l").down)?;
    displays(page, "long 1: written", "long 1: written")?;
    let contexts = number(page, "window.txAudio.contexts.length")?;
    page.evaluate("window.txAudio.contexts.at(-1).close().then(() => true)")?;
    heard(page, "w", "whole 2: ended")?;
    displays(page, "long 1: stopped", "long 1: stopped after writing")?;
    if number(page, "window.txAudio.contexts.length")? != contexts + 1 {
        return Err(String::from(
            "a play after an unannounced close did not open a new context",
        ));
    }
    page.evaluate("window.txAudio.quiet = false")?;
    closed(
        page,
        "the context opened after an unannounced close to close",
    )?;
    Ok(String::from(
        "a play after a close the page had not yet announced stopped the playbacks on the closed context and played on a new one",
    ))
}

fn kinds(page: &mut Page<'_>) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let before = heard(page, "w", "whole 1: ended")?;
    notes.push(played(page, before, 0.5, 8820, 1)?);
    let before = heard(page, "h", "high 1: ended")?;
    notes.push(played(page, before, 0.5, 4410, 2)?);
    let before = heard(page, "p", "pieces 1: ended")?;
    notes.push(played(page, before, 0.5, 11_025, 1)?);
    let before = heard(page, "t", "two 1: ended and ended")?;
    let quiet = played(page, before, 0.25, 13_230, 1)?;
    let loud = played(page, before, 0.5, 13_230, 1)?;
    let first = |peak: f64, sources: &[Started]| {
        sources
            .iter()
            .find(|source| (source.peak - peak).abs() < 1e-3)
            .map_or(f64::INFINITY, |source| source.when)
    };
    let sources: Vec<Started> = started(page)?.into_iter().skip(before).collect();
    if (first(0.25, &sources) - first(0.5, &sources)).abs() > 0.1 {
        return Err(format!("two playbacks did not play at once: {sources:?}"));
    }
    notes.push(format!("two at once: {quiet}; {loud}"));
    let halted = number(page, "window.txAudio.stopped")?;
    page.key(&letter("s").down)?;
    let stopped = "stop 1: stopped, then Error: tx.audio failed: the playback has ended";
    displays(page, "stop 1: stopped", stopped)?;
    notes.push(stopped.to_owned());
    if number(page, "window.txAudio.stopped")? <= halted {
        return Err(String::from("a stopped playback silenced no source"));
    }
    page.key(&letter("d").down)?;
    let undecodable = "undecodable 1: Error: tx.audio failed: the data does not begin as a RIFF WAVE file, then stopped";
    displays(page, "undecodable 1: Error", undecodable)?;
    notes.push(undecodable.to_owned());
    Ok(notes)
}

fn lost(page: &mut Page<'_>) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    page.key(&letter("l").down)?;
    displays(page, "long 1: written", "long 1: written")?;
    page.evaluate("window.txAudio.contexts.at(-1).close().then(() => true)")?;
    displays(page, "long 1: stopped", "long 1: stopped after writing")?;
    let contexts = number(page, "window.txAudio.contexts.length")?;
    heard(page, "w", "whole 2: ended")?;
    if number(page, "window.txAudio.contexts.length")? != contexts + 1 {
        return Err(String::from(
            "the next play after the context closed did not open a new one",
        ));
    }
    until(
        page,
        "the idle context to close",
        "window.txAudio.contexts.at(-1).state === \"closed\"",
    )?;
    notes.push(String::from(
        "a context closed under its playbacks stopped them, the next play opened another, and it closed once idle",
    ));
    page.key(&letter("l").down)?;
    displays(page, "long 2: written", "long 2: written")?;
    let halted = number(page, "window.txAudio.stopped")?;
    let writing = number(page, "window.txAudio.contexts.length - 1")?;
    page.key(&function(8).down)?;
    until(
        page,
        "the reloaded plugin's playback to stop",
        &format!(
            "window.txAudio.stopped > {halted} && window.txAudio.contexts[{writing}].state === \"closed\""
        ),
    )?;
    displays(page, "start 1: ended", "start 1: ended")?;
    notes.push(String::from(
        "F8 stopped the playback the plugin was writing and closed its context",
    ));
    Ok(notes)
}

fn refused(context: &mut Context<'_>) -> Result<Vec<String>, String> {
    let url = context.server.address("?plugin=inaudible");
    let mut page = Page::open(context.browser, &url, TALL)?;
    let undeclared = displays(
        &mut page,
        "inaudible Error",
        "inaudible Error: tx.audio is refused: the plugin has not declared the audio capability, or it was not approved",
    )?;
    page.close()?;
    let url = context.server.address("?plugin=audible");
    let mut page = Page::prepared(context.browser, &url, TALL, &[WITHOUT_WEB_AUDIO])?;
    let unprovided = displays(
        &mut page,
        "start 1: Error",
        "start 1: Error: tx.audio is refused: this target does not provide the audio capability: this browser offers no Web Audio",
    )?;
    page.close()?;
    Ok(vec![undeclared, unprovided])
}

pub fn tone(page: &mut Page<'_>, least: f64, frames: u64) -> Result<String, String> {
    let sources = started(page)?;
    let total: u64 = sources.iter().map(|source| source.frames).sum();
    let peak = sources.iter().map(|source| source.peak).fold(0.0, f64::max);
    if total != frames || !(least..=0.25 + 1e-6).contains(&peak) {
        return Err(format!(
            "the tone was scheduled as {total} frames at a peak of {peak}, not {frames} frames at a peak from {least} to 0.25: {sources:?}"
        ));
    }
    Ok(format!(
        "the tone was scheduled as {total} frames in {} segments at a peak of {peak:.3}",
        sources.len()
    ))
}
