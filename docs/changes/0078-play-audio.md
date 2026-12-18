# 0078: Play Audio

## Summary

Add `tx.audio`, under a capability of its own, which plays sound on the system's default output, on the desktop and on the web: `play` takes a WAV file or raw PCM samples, whole or written in pieces through a handle with `write`, `close`, `stop` and `wait`, and several playbacks are mixed at once. A playback ends with the plugin that started it, as a program `tx.spawn` started does. Implements the `audio` capability, the `AudioRequest` and `Playback` types and the bound on input not yet played of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0053, 0077

## Motivation

- A plugin that makes sound — a notification, a metronome, a synthesizer, speech it produced — has no way to play it. Running a player program under `exec` needs a program the user has, approval to run it with the user's whole reach, and a different program on each system.
- Sound produced over time, such as samples from a synthesizer or a decoder, needs to be played while more is produced, and so needs a playback that keeps running between calls and a rule for when it ends.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU, a browser or a sound card; every exclusion MUST be listed in configuration with its reason. The output device is behind a trait, so every test plays into a mixer it reads instead of a sound card.
- Decoding MUST be tested for every sample format accepted, for a WAV file pushed whole and byte by byte, a sample split between two writes, chunks before and after the samples, an odd-sized chunk and its pad byte, data and RIFF sizes of 0 and 0xFFFFFFFF, a data size that runs to the end of the input past the RIFF length, a RIFF length that ends the file and one a chunk before or after the samples runs past, the extensible format and a subformat it does not name, input that ends before the header, before the samples or part-way through a frame, and every malformed or unsupported file. Raw PCM MUST be tested for both encodings, with a frame split between writes and samples that are not finite.
- A playback MUST be tested playing whole data and data written in pieces, at the device's rate and at others, the highest accepted rate included, played for seconds into devices at 44.1 kHz and 48 kHz, being stopped part-way and after it has ended, mixed with another, stopped when its device is lost, and ended when its plugin is unloaded, fails, ends the command it was started in and is handed from a command to its screen. A write after `close`, after the playback has ended or been stopped, past the bound on input not yet played, a sample split between writes counted against that bound, and data `tx` cannot decode MUST be tested rejecting, as MUST every malformed request or write, whole data that ends early, and a `close` after written input that ends early.
- `play` MUST be tested refused when undeclared, when declared but not approved and in a browser that offers no Web Audio, rejecting on the desktop when no output device can be opened, and rejecting on the web before the page has had a user activation. On the web, a playback MUST be tested playing whole data, data written in pieces, the lowest and highest accepted rates, two playbacks at once, being stopped, data `tx` cannot decode, and losing its audio context.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- A manifest MUST accept `"audio": true` as a capability, and approval MUST show it as `audio: play sound`. Any other value MUST make the manifest invalid.
- `tx.audio.play` MUST be refused when the plugin did not declare `audio` or the user did not approve it, and on a target that does not provide it, with the errors every capability gives. On the web, a browser that offers no Web Audio MUST refuse it as a capability the target does not provide.
- `play` MUST accept `{ format: "wav", data? }` and `{ format: "pcm", encoding, rate, channels, data? }`, where `encoding` is `"s16le"` or `"f32le"`, `rate` a whole number from 1,000 to 384,000 and `channels` a whole number from 1 to 8, and MUST reject anything else, a member another format takes included, with a `TypeError`. A WAV file MUST hold integer samples of 8, 16, 24 or 32 bits or float samples of 32 bits, at a rate and a number of channels `pcm` accepts.
- `play` MUST resolve with a frozen handle once the playback has started, and MUST reject when the desktop cannot open the system's default output device, without falling back to another, when it cannot start the playback, or when `data` cannot be decoded or ends before the WAV header, the samples it declares or a whole frame are complete. With `data`, the playback is given that data and its input is closed. A WAV chunk that runs past the length the RIFF header gives, before the samples or after them, MUST be rejected, and what follows that length ignored. A data size of 0 or 0xFFFFFFFF, which a program streaming a WAV file writes before it knows the length, MUST run to the end of the input whatever the RIFF length, and a RIFF length of 0 or 0xFFFFFFFF bounds nothing.
- `write` MUST accept a `Uint8Array` and reject anything else with a `TypeError`; MUST give the playback the bytes in order, a sample or a WAV header split between writes included; MUST resolve once the data is queued to play; and MUST reject after `close`, once the playback has ended or been stopped, when the input not yet played would pass the bound, leaving it playing, and when the data cannot be decoded, which stops it.
- `close` MUST end the playback's input, so that it ends once everything written has played, and MUST stop it when what was written ends before the WAV header, the samples it declares or a whole frame are complete; `stop` MUST silence it at once. Both MUST do nothing when repeated or once the playback has ended.
- `wait` MUST resolve with `"ended"` once everything written has played after `close`, and with `"stopped"` when the playback was stopped, failed to decode, was closed with incomplete input, lost its output device, or was ended with its plugin, and MUST return the same promise on every call. A playback that has ended stays ended whatever stops it afterwards. Once it has ended or been stopped, the host MUST hold nothing for it but its result until `wait` has settled, and nothing after.
- When the output device fails or is disconnected, every playback on it MUST stop, and the next `play` MUST open the default device again.
- On the web, `play` MUST reject at once, with an error saying that sound plays only once the page has been clicked or a key pressed on it, when the page has not yet had a user activation and the plugin's audio context is not already running. A context the browser closes or that otherwise stops on its own MUST stop every playback on it, and the next `play` MUST open a new one.
- Several playbacks MUST play at once, mixed, each converted to the device's rate.
- A playback MUST end exactly when a program `tx.spawn` started would end: when its plugin fails, is reloaded or exits, or the command it was started in ends, and for a plugin given the stop notice when the stop ends.
- `plugins/api/tx.d.ts`, [Plugin System](../specs/plugin-system/) and `docs/manual/plugins.md` MUST declare `tx.audio`, `AudioRequest` and `Playback`.

## Design

### Approach

Decoding is shared Rust in `tx-plugin`, used by every target: an incremental decoder that takes a WAV file or raw PCM in pieces of any size, parses the RIFF chunks as they arrive, and turns every whole frame into float samples with the format they came in. The request is parsed and checked there too, so the targets agree on what is malformed.

On the desktop, `tx-plugin` plays through `rodio`, which opens the system's default output device through `cpal`, trying the device's other configurations when its default one fails but never another device. The device is behind a trait: the real device opens the default output on a thread that keeps it open until its last playback has ended, and tests use `rodio`'s own mixer, which they read sample by sample. The trait hands the device a handle through which it reports errors: an error that ends the stream stops every playback on that device, which then closes once their watchers let go of it, and the next `play` opens a new one; tests report errors through the same handle. Each playback is a source added to the device's mixer: it plays the chunks queued by `write`, silence while it waits for more, and a short silence after its input is closed before it ends, so the end of the sound is not cut off. The source converts its samples to the device's rate itself, by linear interpolation, so `rodio` only mixes them. A watcher thread waits for the playback to end or be stopped, answers `wait`, and releases the device once no playback holds it. Whether a playback ended or was stopped is decided once, under the lock that its source and `stop` share, and at that moment its decoder, its queued samples and its link to the mixer are dropped, leaving only the result for `wait`. No lock is held across a call into `rodio`, which may pull samples at once. A write's charge against the bound is carried until the frame holding its last byte has played: a write whose last bytes the decoder still holds, part of a frame, stays charged with the next samples queued. Whole `data` is decoded and checked completely before the device is opened, so data that `play` rejects never reaches the mixer. The trait also starts the playback's watcher thread, so tests refuse one and see `play` reject and the device close.

The handle is keyed by the id of the `play` request. `write` and `wait` are requests the host answers when the data is queued and when the playback has ended; `close` and `stop` are notices that need no answer. Once `wait` has settled the runtime tells the host to release the playback, and answers later writes itself. Bytes cross beside the request, as for a `fetch` body and `tx.spawn` input.

The host keeps the plugin's playbacks with the rest of its requests. Whatever ends a spawned program — the plugin failing, being reloaded or unloaded, the command ending, or a stop ending — stops every playback and keeps its record, so a handle that outlives a command handed to its screen can still be awaited.

On the web, `tx-web` runs on the page, and the worker passes `play` and the handle's requests to it as it passes `fetch`. The page decodes with the same shared decoder and plays through Web Audio: one `AudioContext` per plugin, opened by its first `play` and closed once its last playback has ended. A playback's decoded samples, converted to the context's rate, are cut into segments of a tenth of a second, each an `AudioBuffer` played by its own source node, scheduled back to back by a frame count kept as a whole number, never more than half a second ahead of the context's clock and starting a fiftieth of a second after it when nothing is queued or when the page has fallen behind the clock, so a late segment never starts in the past over one already played. A segment's end frees its share of the bound and schedules the next ones; the playback ends when its input is closed, everything written has been decoded and its last segment has ended. `stop` stops the segments already scheduled. A segment the browser refuses to create or schedule stops the playback, and the `play` or `write` that asked for it rejects. A playback that has ended or been stopped keeps only its result, with no node, context or samples, until `wait` has settled and the runtime releases it. The ledger behind this, which carries each write's charge, holds back samples until they are scheduled and converts their rate, is shared Rust tested natively: a write is charged whole until the frame holding its last byte has played, so a write that ends part-way through a frame stays charged until a later write completes that frame and it has played, and the conversion is the desktop's own arithmetic, one function both targets call, with 64-bit positions.

### Decisions

- **A capability of its own, not under `exec`.** Playing sound reaches nothing but the output device, while `exec` approves whatever a program can do. A separate member lets a plugin ask for exactly that, and lets the user approve it as such.
- **WAV and raw PCM only.** They need no codec, cover what a plugin that synthesizes or decodes sound produces, and are a small parser to check. Compressed formats are left to a later change.
- **Placeholder sizes mean a streamed file.** A program that writes a WAV file to a pipe or a network stream does not know its length when it writes the header, and gives 0 or 0xFFFFFFFF as the data size, the RIFF length or both, or a RIFF length that covers only the header. A data size of 0 or 0xFFFFFFFF is therefore taken as running to the end of the input, until `close`, whatever the RIFF length; a file of known sizes is checked against its RIFF length, so a chunk after the samples that runs past it is refused, and bytes past it are ignored. An empty data chunk followed by other chunks is the one file this misreads, and it plays those chunks as samples.
- **`rodio` for playback only, over `cpal`.** `rodio` is used without its decoders, for its mixer and its device handling; `cpal` links `libasound` on Linux, which the build installs with the other system packages and the executable then needs at run time, as it needs `libxcb`.
- **No Cargo feature.** Audio is part of every desktop build, as every other capability is, so there is one build to test and to release.
- **The device is opened lazily.** It is opened by the first `play` and closed once the last playback has ended, so a plugin that never plays sound, and every headless command that does not, opens nothing. A desktop with no output device rejects `play` and runs everything else.
- **A bound on input not yet played.** Writes are queued for the device, so a plugin that writes faster than sound plays would otherwise hold any amount in the host. A write counts from when it is queued until it has played, whole, and as at least one byte; past 32 MiB a write rejects and the playback keeps playing. Awaiting each write does not pace a plugin to the device, since it resolves once queued; a plugin that produces sound faster than it plays paces itself by its own clock or by the rejection.
- **Rate conversion in `tx`.** `rodio`'s converter overflows its 32-bit arithmetic for rates whose reduced ratio is large, such as 383,999 to 48,000, within a fraction of a second. Converting in the source, with 64-bit positions, keeps every accepted rate playable on every device rate, and `rodio` is then given the device's own rate.
- **On the web, sound needs a user activation.** A browser starts an audio context suspended until the page has been clicked or a key pressed on it. `play` checks the page's user activation before it opens a context, and rejects at once with an error saying so when there has been none and the plugin's context is not already running, rather than leaving a playback that never starts; once there has been one, it resumes the context and resolves when the context runs. The activation is checked before `data` is decoded, so a page that has had none gets that error whatever the data. A browser that does not report user activation is let resume the context, and `play` rejects with the same error when the context has not started within a second; whatever the browser, `play` waits at most a second for its context to start, so it never stays pending. An approval answered with a key counts, so a plugin approved in the page can play at once.
- **On the web, rate conversion in `tx` too.** A context runs at the rate the browser picks, and browsers differ in the `AudioBuffer` rates they accept, none of them promising the whole range `pcm` takes. Converting to the context's own rate with the desktop's converter, the same function on both targets, makes every accepted rate play the same on every browser and on the desktop.
- **On the web, short scheduled segments.** Samples are scheduled as they are decoded, in segments of a tenth of a second kept at most half a second ahead, so a written playback starts as soon as its first samples arrive, a stop silences at most what was scheduled, and the bound counts what has not yet played rather than what has not yet been scheduled. Positions are counted in whole frames, so segments join without gaps or overlaps however long the playback.
- **On the web, one context per plugin, opened lazily.** A plugin that never plays opens no context, and a context closed once idle holds no output. A context that the browser closes on its own, such as when its output is lost, stops every playback on it, as a failed device does on the desktop, and the next `play` opens a new one, even when it comes before the browser has reported the close. A browser that offers no Web Audio refuses `tx.audio` as a capability the target does not provide.
- **Incomplete input stops the playback.** A `close` is a notice with no answer, so input found incomplete there cannot reject anything; it stops the playback, and `wait` says so. With `data`, the same check runs before the device is opened, and `play` rejects with nothing played.
- **A source of its own instead of `rodio`'s player.** `rodio`'s player and queue start the mixer's resampler on the format of an empty queue, before the first data arrives, so the first data is converted at the wrong rate. Each playback is instead a source with the format of its data from the start, added to the mixer when its first samples are decoded.

### Non-Goals

- Compressed formats and codecs.
- Volume, panning, seeking, pausing, or the position played so far.
- Choosing an output device, or recording.
- Any change to `tx.exec`, `tx.spawn` or `tx.fetch`.
- A bound on the number of playbacks one plugin runs.

## Tasks

### Shared work and the desktop (first pull request)

- [x] Add the `audio` capability to manifests and approval, with the approval line `audio: play sound`, and refuse `tx.audio.play` when undeclared, unapproved or on the web
- [x] Decode WAV and raw PCM incrementally in shared Rust, with tests for every format, split input and every malformed file
- [x] Play on the desktop through `rodio`, the device behind a trait and opened lazily, playbacks mixed, the 32 MiB bound on input not yet played, and playbacks ended with their plugin or command; tests for whole and written data, stop, every rejection, no device, and playbacks ended on unload, failure, command end and handover
- [x] Install the ALSA development headers in `script/linux` for every package manager
- [x] Give the demonstration a sound screen that plays a short tone, tested on the desktop and refused in a browser scenario
- [x] Declare `tx.audio`, `AudioRequest` and `Playback` in `plugins/api/tx.d.ts`, the Plugin System spec and `docs/manual/plugins.md`

### The web (second pull request)

- [x] Play on the web through Web Audio, with browser scenarios under WebGPU and WebGL 2

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0077-spawn-running-programs](./0077-spawn-running-programs.md)
- [rodio](https://docs.rs/rodio/0.23.0/rodio/)
- [cpal](https://docs.rs/cpal/)
