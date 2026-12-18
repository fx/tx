# 0078: Play Audio

## Summary

Add `tx.audio`, under a capability of its own, which plays sound on the desktop's default output device: `play` takes a WAV file or raw PCM samples, whole or written in pieces through a handle with `write`, `close`, `stop` and `wait`, and several playbacks are mixed at once. A playback ends with the plugin that started it, as a program `tx.spawn` started does. Implements the `audio` capability, the `AudioRequest` and `Playback` types and the bound on input not yet played of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** draft
**Depends On:** 0053, 0077

## Motivation

- A plugin that makes sound — a notification, a metronome, a synthesizer, speech it produced — has no way to play it. Running a player program under `exec` needs a program the user has, approval to run it with the user's whole reach, and a different program on each system.
- Sound produced over time, such as samples from a synthesizer or a decoder, needs to be played while more is produced, and so needs a playback that keeps running between calls and a rule for when it ends.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU, a browser or a sound card; every exclusion MUST be listed in configuration with its reason. The output device is behind a trait, so every test plays into a mixer it reads instead of a sound card.
- Decoding MUST be tested for every sample format accepted, for a WAV file pushed whole and byte by byte, a sample split between two writes, chunks before and after the samples, an odd-sized chunk and its pad byte, a data size that runs to the end of the input, the extensible format, and every malformed or unsupported file. Raw PCM MUST be tested for both encodings, with a frame split between writes and samples that are not finite.
- A playback MUST be tested playing whole data and data written in pieces, being stopped part-way, mixed with another, and ended when its plugin is unloaded, fails, ends the command it was started in and is handed from a command to its screen. A write after `close`, after the playback has ended or been stopped, past the bound on input not yet played, and data `tx` cannot decode MUST be tested rejecting, as MUST every malformed request or write.
- `play` MUST be tested refused when undeclared, when declared but not approved and on the web, and rejecting on the desktop when no output device can be opened.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- A manifest MUST accept `"audio": true` as a capability, and approval MUST show it as `audio: play sound`. Any other value MUST make the manifest invalid.
- `tx.audio.play` MUST be refused when the plugin did not declare `audio` or the user did not approve it, and on a target that does not provide it, with the errors every capability gives. Until the web pull request lands, the web MUST refuse it as a capability the target does not provide.
- `play` MUST accept `{ format: "wav", data? }` and `{ format: "pcm", encoding, rate, channels, data? }`, where `encoding` is `"s16le"` or `"f32le"`, `rate` a whole number from 1,000 to 384,000 and `channels` a whole number from 1 to 8, and MUST reject anything else, a member another format takes included, with a `TypeError`. A WAV file MUST hold integer samples of 8, 16, 24 or 32 bits or float samples of 32 bits, at a rate and a number of channels `pcm` accepts.
- `play` MUST resolve with a frozen handle once the playback has started, and MUST reject when the desktop cannot open an output device or `data` cannot be decoded. With `data`, the playback is given that data and its input is closed.
- `write` MUST accept a `Uint8Array` and reject anything else with a `TypeError`; MUST give the playback the bytes in order, a sample or a WAV header split between writes included; MUST resolve once the data is queued to play; and MUST reject after `close`, once the playback has ended or been stopped, when the input not yet played would pass the bound, leaving it playing, and when the data cannot be decoded, which stops it.
- `close` MUST end the playback's input, so that it ends once everything written has played; `stop` MUST silence it at once. Both MUST do nothing when repeated or once the playback has ended.
- `wait` MUST resolve with `"ended"` once everything written has played after `close`, and with `"stopped"` when the playback was stopped, failed to decode, or was ended with its plugin, and MUST return the same promise on every call. Once it has settled, the host MUST hold nothing more for the playback.
- Several playbacks MUST play at once, mixed.
- A playback MUST end exactly when a program `tx.spawn` started would end: when its plugin fails, is reloaded or exits, or the command it was started in ends, and for a plugin given the stop notice when the stop ends.
- `plugins/api/tx.d.ts`, [Plugin System](../specs/plugin-system/) and `docs/manual/plugins.md` MUST declare `tx.audio`, `AudioRequest` and `Playback`.

## Design

### Approach

Decoding is shared Rust in `tx-plugin`, used by every target: an incremental decoder that takes a WAV file or raw PCM in pieces of any size, parses the RIFF chunks as they arrive, and turns every whole frame into float samples with the format they came in. The request is parsed and checked there too, so the targets agree on what is malformed.

On the desktop, `tx-plugin` plays through `rodio`, which opens the system's default output device through `cpal`. The device is behind a trait: the real device opens the default output on a thread that keeps it open until its last playback has ended, and tests use `rodio`'s own mixer, which they read sample by sample. Each playback is a source added to the device's mixer: it plays the chunks queued by `write`, silence while it waits for more, and a short silence after its input is closed before it ends, so the end of the sound is not cut off. A watcher thread waits for the playback to end or be stopped, answers `wait`, and releases the device once no playback holds it.

The handle is keyed by the id of the `play` request. `write` and `wait` are requests the host answers when the data is queued and when the playback has ended; `close` and `stop` are notices that need no answer. Once `wait` has settled the runtime tells the host to release the playback, and answers later writes itself. Bytes cross beside the request, as for a `fetch` body and `tx.spawn` input.

The host keeps the plugin's playbacks with the rest of its requests. Whatever ends a spawned program — the plugin failing, being reloaded or unloaded, the command ending, or a stop ending — stops every playback and keeps its record, so a handle that outlives a command handed to its screen can still be awaited.

### Decisions

- **A capability of its own, not under `exec`.** Playing sound reaches nothing but the output device, while `exec` approves whatever a program can do. A separate member lets a plugin ask for exactly that, and lets the user approve it as such.
- **WAV and raw PCM only.** They need no codec, cover what a plugin that synthesizes or decodes sound produces, and are a small parser to check. Compressed formats are left to a later change.
- **`rodio` for playback only, over `cpal`.** `rodio` is used without its decoders, for its mixer and its device handling; `cpal` links `libasound` on Linux, which the build installs with the other system packages and the executable then needs at run time, as it needs `libxcb`.
- **No Cargo feature.** Audio is part of every desktop build, as every other capability is, so there is one build to test and to release.
- **The device is opened lazily.** It is opened by the first `play` and closed once the last playback has ended, so a plugin that never plays sound, and every headless command that does not, opens nothing. A desktop with no output device rejects `play` and runs everything else.
- **A bound on input not yet played.** Writes are queued for the device, so a plugin that writes faster than sound plays would otherwise hold any amount in the host. A write counts from when it is queued until it has played, whole, and as at least one byte; past 32 MiB a write rejects and the playback keeps playing. Awaiting each write does not pace a plugin to the device, since it resolves once queued; a plugin that produces sound faster than it plays paces itself by its own clock or by the rejection.
- **A source of its own instead of `rodio`'s player.** `rodio`'s player and queue start the mixer's resampler on the format of an empty queue, before the first data arrives, so the first data is converted at the wrong rate. Each playback is instead a source with the format of its data from the start, added to the mixer when its first samples are decoded.

### Non-Goals

- Playing sound on the web, which a later pull request adds with Web Audio.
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
- [x] Declare `tx.audio`, `AudioRequest` and `Playback` in `plugins/api/tx.d.ts`, the Plugin System spec and `docs/manual/plugins.md`

### The web (second pull request)

- [ ] Play on the web through Web Audio, with browser scenarios under WebGPU and WebGL 2 — pending: until it lands, the web refuses `tx.audio` as a capability the target does not provide

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0077-spawn-running-programs](./0077-spawn-running-programs.md)
- [rodio](https://docs.rs/rodio/0.23.0/rodio/)
- [cpal](https://docs.rs/cpal/)
