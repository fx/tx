# 0079: Share the Desktop Audio Output

## Summary

On the desktop, open one output device for every plugin instead of one per plugin, mixing their playbacks while each plugin keeps its own; wait for a closed device to be released before opening the next; and open the device off the plugin's thread, so `play` answers once it has opened and the time it takes is not charged to the plugin's run. Records that a RIFF length leaving out the data chunk's pad byte is accepted. Refines `tx.audio` of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), as [0078](./0078-play-audio.md) added it.

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0078

## Motivation

- Each plugin opens its own output device. Two plugins playing at once open two streams on the default device, and on a device only one stream can hold, such as an ALSA hardware device with no mixer in front of it, the second plugin's `play` rejects although sound is playing.
- A device is released on a thread of its own after its last playback has ended, and nothing waits for that. A `play` soon after the last playback ended can open the device before the previous stream has let go of it, and fail on an exclusive device.
- `play` opens the device on the plugin's thread while the plugin's code is running, so the time the system takes to open it counts against the one-second bound on one run. A slow sound server fails the plugin, which did nothing wrong.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU, a browser or a sound card; every exclusion MUST be listed in configuration with its reason. The output device stays behind a trait, so the order of opening and releasing devices is tested against devices the tests control.
- Two plugins started from one desktop engine MUST be tested playing at once on one device, against a device that refuses a second stream while an earlier one has not been released, with their sound mixed; ending one plugin MUST be tested leaving the other playing, and a lost device MUST be tested stopping every plugin's playbacks before any plugin's next `play` opens it again.
- A device MUST be tested not being opened again until the previous one has been released, after its last playback ended and after it was lost, and an open that fails MUST be tested holding up no later one.
- `play` MUST be tested answering only once the device has opened, without failing a plugin whose bound on one run is shorter than the open takes; rejecting when the device cannot be opened; and, for a plugin that ends while its device opens — unloaded, ending the command, or handing it to its screen — playing nothing, opening nothing when it ended before its turn or while the previous device was being released, and resolving with a handle whose `wait()` gives `"stopped"`.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- On the desktop, every plugin `tx` runs MUST play on one output device at a time, opened by the first `play` of any plugin whose playback needs a device and closed once the last playback of every plugin has ended, and playbacks from several plugins MUST be mixed on it.
- Each plugin MUST keep its own playbacks: whatever ends a plugin or its command MUST stop only that plugin's playbacks, and a playback MUST be reached only through the plugin that started it.
- When the device fails or is disconnected, every playback on it MUST stop, whichever plugin started it, and the next `play` of any plugin whose playback needs a device MUST open the default device again.
- A device MUST NOT be opened until the one before it has been released. Several plays at once, from one plugin or several, MUST open at most one device.
- `play` MUST check its request and decode whole `data` before it returns, as before, and, for a playback that needs a device, MUST then open it without holding up the plugin, resolving once the device has opened and the playback has started, and rejecting when the device cannot be opened. The time the device takes to open MUST NOT count against the plugin's bound on one run.
- A playback whose whole `data` holds no samples needs no device: it MUST open none and MUST end at once, so that its `play` resolves with a handle whose `wait()` resolves with `"ended"`.
- A playback that needs a device and whose plugin or command ends before or while its device opens MUST play nothing; when it ends before the playback's turn to open, or while the previous device is being released, no device MUST be opened for it. Its `play` MUST resolve with a handle whose `wait()` resolves with `"stopped"` once the device has opened or would not have been opened, and MUST reject as any `play` does when the device cannot be opened.
- The web MUST behave as before.

## Design

### Approach

The desktop engine holds one output for every plugin it starts, and each plugin's host is given it. The output keeps the speaker, the device currently open — held weakly, so it closes once its last playback lets go of it — and the signal that tells when that device has been released. Opening is serialised by a lock that only the threads opening devices take, never a plugin's thread: the thread that holds it reuses the open device unless it was lost, and otherwise waits, without a bound, for the previous device's release signal, then opens a new one.

The speaker trait is handed a closer along with the error handle. The closer signals when it is dropped; the real device moves it onto the thread that holds the stream and drops it once the stream is gone, so the signal means the system has the device back. An open that fails drops its closer, so nothing ever waits on it.

`play` checks the request and decodes whole `data` on the plugin's thread, as before, so data it rejects never reaches a device. It then records the playback, so that whatever ends the plugin can reach it, and starts the playback's thread, which opens the device, starts the playback, posts `play`'s answer, and then watches it as before. `play` answers later, as `fetch` does, and the plugin's code is not running meanwhile, so the open is not charged to its run. A playback already over — stopped, or given whole `data` that holds no samples — opens nothing: its thread checks before it takes the lock, so it never waits behind another plugin's opener, and again once it holds the lock and once the previous device has been released. One stopped while the device opens is enlisted on it and ends at once, adding nothing to the mixer. A `play` whose device cannot be opened rejects through that same answer, and its record is dropped at the plugin's next `play` or when its playbacks are stopped. A thread the system refuses still rejects `play` at once, before any device is asked for.

### Decisions

- **One device for every plugin.** Several plugins playing at once is the normal case for a window with a plugin playing a notification over another playing music. One stream mixed by `tx` works on every device, exclusive ones included, and costs one stream however many plugins play.
- **Playbacks stay per plugin.** Sharing the device does not share the playbacks: a plugin's ids are its own, and ending a plugin stops what it started and nothing else. A lost device is the exception, since every playback on it has lost its output.
- **Release before reopening, without a bound.** A sound server or driver that is slow to release a stream would otherwise refuse the next one. The wait has no bound because a device that is never released could not be opened again anyway; it happens on the playback's own thread, so it holds up only other opens, never a plugin.
- **Open off the plugin's thread.** Opening a device can take as long as the sound server takes. Answering `play` later, as other requests that wait on the system do, keeps a slow open from failing a plugin and keeps the plugin's screen responsive meanwhile.
- **A play ended while opening still answers.** The plugin may be a command handing over to its screen, which can still await the handle. It resolves, stopped, so the screen sees the same result as for a playback stopped after it started; a device that cannot be opened still rejects, as it does for any `play`.
- **A RIFF length without the data chunk's pad byte is accepted.** A data chunk of odd size is followed by a pad byte, and many programs that write WAV files leave it out of the RIFF length when nothing follows the samples. A RIFF length that ends at the last byte of an odd-sized data chunk is therefore accepted, as `tx` already decodes it since [0078](./0078-play-audio.md), and anything after that length is ignored. The pad byte of every other chunk, and of a data chunk the RIFF length goes past, stays within the length that is checked.

### Non-Goals

- Any new member of `tx.audio`: volume, choosing the output device, or other formats.
- Any change to playing sound on the web.
- Any change to `tx.exec`, `tx.spawn` or `tx.fetch`.

## Tasks

- [x] Share one output across the plugins of a desktop engine, with playbacks kept per plugin, a lost device stopping every plugin's playbacks, and tests with two plugins on a device that refuses a second stream
- [x] Hand the speaker a closer and wait for the previous device's release before opening another, with tests after the last playback ended, after a loss, and after a failed open
- [x] Open the device on the playback's thread and answer `play` once it has opened, with tests for a slow open, a failed open, and a plugin unloaded, ended or handed to its screen while the device opens
- [x] Record the pad-byte decision in the Plugin System spec, and update the spec and `docs/manual/plugins.md` for the shared device

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities)
- Related changes: [0078-play-audio](./0078-play-audio.md)
- [rodio](https://docs.rs/rodio/0.23.0/rodio/)
