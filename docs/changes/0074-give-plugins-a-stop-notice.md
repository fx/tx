# 0074: Give Plugins a Stop Notice

## Summary

Add `tx.stopping(handler)`: a plugin registers one handler while its entry module evaluates, and `tx` calls it once when it stops the plugin on purpose — quitting with F10 or by closing the window, reloading with F8 (the providers the reloaded plugin uses included), a headless command ending, and SIGINT or SIGTERM — then waits until every handler has settled or 2 seconds have passed since the stop began, whichever comes first. Storage writes made meanwhile land before `tx` exits or starts a plugin afresh. No notice is given on leaving a screen, which leaves the plugin running, or after a plugin failure. On the web a reload waits as on the desktop, and closing the page sends the notice without waiting. Implements [Plugin System: Stopping](../specs/plugin-system/index.md#stopping), its member of [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api) and its row of [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), the stop on quitting, reloading and signals in [Architecture: Application Shell](../specs/architecture/index.md#application-shell) and [Architecture: Command Line](../specs/architecture/index.md#command-line), and the rule of [UI: Screens](../specs/ui/index.md#screens) that a plugin being stopped is asked for no description.

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** draft
**Depends On:** 0050, 0060, 0064, 0066

## Motivation

- `tx` gives a plugin no warning before it stops it. A plugin that keeps a draft, a cursor or a cache in memory loses it on F10, on a closed window, on F8, at the end of a command and on Ctrl+C, unless it writes on every change. The workaround seen in practice is to save every two seconds and work out on the next start what happened.
- On the desktop a `tx.storage` write is already performed and kept when the host performs it, so the gap is not durability: it is state the plugin has not yet asked to write. A moment to write it, at the moments `tx` itself decides to stop a plugin, closes the gap.
- Which occasions stop a plugin is not obvious from the outside. In the code on `v3`, F9 and opening another plugin keep the plugin's session and its isolate (`tx-ui` `Sessions` keeps every opened session), F8 retires the providers the reloaded plugin uses and starts the plugin afresh (`tx-plugin` `Routed::reload`), F10 and closing the window end the process at once from the renderer, and no signal is handled, so SIGINT and SIGTERM end the process with their default effect. The spec has to say which of these give a notice.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- `tx.stopping` is not a capability. In place of refusal tests it MUST be tested working for a plugin that declares nothing, in a screen and a provider on both targets and in a command on the desktop; and the members refused during a stop — `tx.select`, `tx.input`, `tx.grid.select`, a command's `open`, and `tx.clipboard.write`, `tx.browse` and `tx.plugins.open` by their key rule — MUST each be tested refused while a plugin is being stopped.
- Window behavior MUST be tested through the session harness and the seams `tx-render` already exposes, never by opening a window on a developer's desktop session. Signals MUST be tested by sending them to spawned child processes, never to the test runner or the developer's session.
- The 2-second bound MUST be tested with a clock tests can set, so no test waits two seconds of real time to observe it; the one test per target that confirms the bound against real time MAY wait.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[Plugin System: Stopping](../specs/plugin-system/index.md#stopping) and its scenarios, `stopping` in [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api), the stop notice in [Plugin System: Isolation](../specs/plugin-system/index.md#isolation), [Plugin System: Plugin Commands](../specs/plugin-system/index.md#plugin-commands) and [Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities), the wait in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), the quit, reload and wait rules of [Architecture: Application Shell](../specs/architecture/index.md#application-shell) and its scenario, the signal rules and exit statuses of [Architecture: Command Line](../specs/architecture/index.md#command-line) and its scenario, the page-close rule of [Architecture: Web Target](../specs/architecture/index.md#web-target), and the description rule of [UI: Screens](../specs/ui/index.md#screens) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The plugin runtime MUST register the handler as `tx.mount`, `tx.command` and `tx.provide` are registered, through the same check that refuses a call after evaluation or a second call, and MUST report whether a handler was registered beside what the plugin offers, so the host skips plugins without one and a stop that notifies nobody ends without waiting.
- The isolate MUST gain a way to call the handler as a run of its own, bounded like any other run, and to report when what it returned has settled, on the desktop engine and in the web worker.
- One stop MUST be driven by one deadline taken from the clock `tx.sleep` already uses, which tests can set. Between runs the host MUST check the deadline, and a run still going when it passes MUST be stopped as the run bound stops one, on the desktop by the engine's interrupt and on the web by ending the worker.
- `Routed::reload` MUST stop before it starts: notify the reloaded plugin and the running providers it uses, keep them running and answering calls until the stop ends, and only then retire the providers and start the plugin afresh. Today the new instance starts before the old one is dropped; after this change the old instance's storage writes MUST be performed before the new instance evaluates its entry module.
- On the desktop the renderer MUST NOT quit on F10 or on a close request. It MUST hand the quit to the plugin thread as a message, keep the window open showing its last frame, and quit when the plugin thread says the stop has ended. The renderer MUST intercept the close request so the window stays open during the wait; a second F10 or close request is forwarded as another quit message.
- `tx-cli` MUST handle SIGINT and SIGTERM while the application or a plugin command runs, and only then: host commands keep the default disposition. A signal MUST reach the plugin thread as a quit; the process then exits with 130 or 143. A headless command whose value settles without handing over to its screen MUST be followed by a stop before the process exits with the command's status; a command that failed MUST NOT notify its own plugin, while the providers it called are still notified. The signal handling MUST NOT run anything through a shell, and MUST leave a program run with `attach` its own handling of the terminal's signals.
- Every line the host writes for a handler that failed, or did not finish within the bound, MUST have the form `tx: <plugin> failed while stopping: <message>` or `tx: <plugin> did not finish stopping within 2 seconds`, so tests and authors can find it.
- On the web, F8 MUST stop and wait as on the desktop. The page MUST listen for `pagehide` and, when the event says the page is not being kept in the back-forward cache, post the notice to every worker running a plugin that registered a handler, without waiting; it MUST NOT listen for `visibilitychange` for this purpose. A failure while stopping on the web MUST be written with `console.error` in the form the desktop writes to standard error.
- `plugins/api/tx.d.ts` MUST gain `stopping(handler: () => void | Promise<void>): void` on `tx`, in the same pull request as the host.
- The demonstration marketplace MUST exercise `tx.stopping`: the storage screen keeps an unsaved draft that its stop handler writes, and shows on its next start that it was restored; and one provider of the marketplace registers a handler, so a reload of the plugin that uses it shows both being notified.
- `docs/manual/plugins.md` MUST describe `tx.stopping`: when it is called and when it is not, leaving a screen included; the 2-second bound for the whole stop and that `tx` does not wait longer; that storage writes made during it land; what is refused during it; what a failure while stopping does; the exit statuses 130 and 143 in its exit code table; and, plainly, that on the web closing, reloading or leaving the page does not wait for the handler, so a web plugin keeps only the writes that had resolved and should save as it goes.

## Design

### Approach

The runtime records the handler as it records a screen. The host, which already sees every plugin's isolate through `Routed`, gains a stop: given the plugins it ends, it calls each handler that exists as a run, then goes on running every isolate as usual — performing their requests, delivering results and calls — until each handler's promise has settled or the deadline passes, and then drops them. A quit, from F10, a close request or a signal, is a message to the plugin thread like any key; the serve loop runs the stop over every opened session and every running provider, keeps asking for no description, ignores input other than what ends the wait, and tells the renderer to quit when it ends. A reload is the same stop over one plugin and its providers, followed by the fresh start. A command's end is the same stop over the process's isolates, between the command settling and the process exiting. On the web the reload path is identical; the page's `pagehide` path only posts.

### Decisions

- **Decision**: One member, `tx.stopping(handler)`, registered once while the entry module evaluates; a later or second call is a plugin failure.
  - **Why**: It matches `mount`, `command` and `provide`, which the maintainer-approved proposal set it beside, and reuses their check. Whether a plugin has a handler is then known when it loads, which lets a stop with no handlers end without waiting. One handler can do whatever several would.
  - **Alternatives considered**: Several handlers called in order, which needs an order and a rule for one failing among them; a second call replacing the first, which hides a mistake; registration at any time, which lets the answer to "will this plugin be told" change while it runs.
- **Decision**: The handler takes no argument.
  - **Why**: What to save does not depend on why the plugin stops, and an argument can be added later without breaking a plugin written against this one.
  - **Alternatives considered**: A reason (`"quit"`, `"reload"`, `"command"`), which no planned use needs.
- **Decision**: The stops are quitting (F10, a close request, SIGINT, SIGTERM), reloading, a command ending, and on the web the page being discarded. F9 and opening another plugin are not stops.
  - **Why**: These are the occasions on which `tx` ends a plugin it chose to end. F9 and opening another plugin keep the session and the isolate, as Architecture: Application Shell requires and `Sessions` implements, so there is nothing to warn about; a notice there would tell a plugin it stops when it does not.
  - **Alternatives considered**: Notifying on leaving a screen, as the proposal listed, which the code shows is not a stop; a general set of lifecycle events, which the brief excludes.
- **Decision**: The providers a reload restarts are notified with the reloaded plugin.
  - **Why**: They are ended on purpose, by the user's reload, and a provider may hold a session or cache of its own. Keeping them running and answering calls until the stop ends lets the reloaded plugin save through them.
  - **Alternatives considered**: Retiring providers before the notice, as the code does today, which would make every call from the reloaded plugin's handler to a provider reject.
- **Decision**: The plugins one stop ends are notified together; none waits for another.
  - **Why**: The bound is for the whole stop, so ordering would let the slowest plugin spend the others' time, and a caller saving through a provider needs both running at once. With both running and answering calls, no order is needed for correctness.
  - **Alternatives considered**: Callers before providers, each in turn, which serialises the bound; providers first, which ends a provider before the caller that saves through it.
- **Decision**: The 2-second bound is for the whole stop, measured from when it begins, and `tx` exits or starts the plugin afresh no later than that, stopping plugin code still running.
  - **Why**: The maintainer set 2 seconds. A bound per plugin would make quitting take as long as two seconds times the number of running plugins, which the user cannot predict.
  - **Alternatives considered**: A bound per plugin; no bound, which lets one plugin keep `tx` from exiting.
- **Decision**: During a stop every member of `tx` works as usual except the dialogs and a command's `open`, which are refused; the clipboard, `browse` and `plugins.open` are refused by their existing key rule.
  - **Why**: Saving may mean storage, a request to a service, a program such as `git`, or a call to a provider, and the bound already limits all of them, so refusing them would cut useful saves for no gain. A dialog cannot be answered while nothing is drawn and no key is delivered, and opening a screen as the process ends means nothing. Leaving the key-press members to their own rule adds no new refusal.
  - **Alternatives considered**: Refusing everything but storage, as the proposal suggested, which forbids saving to a service or through a provider; allowing dialogs, which would leave a promise waiting for an answer that cannot come.
- **Decision**: Storage writes made before the stop ends are performed before `tx` exits or starts anything afresh, and ending the wait early never cuts one short.
  - **Why**: A save that does not land is the failure the notice exists to prevent. On the desktop a write is performed when the host handles it, so this is a matter of handling every request gathered before exiting or starting the new instance.
  - **Alternatives considered**: Writes landing only if they finish before the bound, which makes a write made at 1.99 seconds a coin toss.
- **Decision**: The host draws nothing during the wait; the window keeps its last screen, input reaches no plugin, the plugins being stopped are asked for no description, and F10, a close request, a signal or F8 end the wait as Stopping says.
  - **Why**: The wait is at most two seconds and usually far less; a host-drawn notice would be a new host screen, which Architecture: Product Shape limits to approval and diagnostics. Delivering input to a plugin being stopped would ask it to answer keys while saving. A repeated request is the user saying "now".
  - **Alternatives considered**: A host notice such as "stopping…", a new host screen for a two-second moment; closing the window at once and lingering in the background, which leaves no way to repeat the request except a signal.
- **Decision**: A handler that throws, rejects, exceeds the run bound or is still pending at the bound is reported in one line on standard error, or the browser's console, and is never a diagnostic or a change to the exit status.
  - **Why**: The screen that would show a diagnostic is closing or about to be replaced by a fresh start, and a command's exit status is its own answer. An author who wonders why a save did not happen needs one place to look.
  - **Alternatives considered**: Silence, which hides a broken save; a diagnostic after reload, which replaces the fresh plugin the user asked for.
- **Decision**: SIGINT and SIGTERM begin a quit while the application or a plugin command runs, and the process exits 130 or 143.
  - **Why**: These are how a terminal, a script or a service manager asks a program to stop. 128 plus the signal's number is the status a shell already reports for a process those signals end, so scripts see no difference. SIGHUP, SIGQUIT and the rest keep their default effect, which is the narrowest reading of the brief's two signals.
  - **Alternatives considered**: Exiting 0 for a window session, which hides from a script that the run was interrupted; the command's own status when it settles during the wait, which makes the status depend on timing.
- **Decision**: A command that ends normally is followed by a stop; a command that failed does not notify its own plugin.
  - **Why**: A command's plugin, and the providers it used, may hold state as a screen's does. A command that threw is a plugin failure, and a failed plugin is not notified; the providers it called have not failed and are.
  - **Alternatives considered**: No notice at the end of a command, which leaves every command plugin without a way to save its providers' caches.
- **Decision**: On the web the notice is sent on `pagehide` when the page is not kept in the back-forward cache, without waiting, and `visibilitychange` gives no notice.
  - **Why**: A page cannot wait for a worker as it closes: it cannot block on a message, and nothing it asks of the page afterwards is answered once the page has gone, so the notice is best effort, as the brief accepts. A hidden page keeps running, so a notice on every tab switch would tell plugins they stop when they do not; a page kept in the back-forward cache is frozen with its plugins and resumes, so it is not a stop either. Android and iOS, where `pagehide` may not fire, are not supported targets.
  - **Alternatives considered**: `visibilitychange` to hidden, which fires on every tab switch; reloading a page restored from the back-forward cache so that a notice given there always ends the plugins, which adds a page reload to cover a case the narrower rule avoids; moving storage into the worker so writes could start without the page, which changes how storage works and is out of scope.

### Verification Gates

- The UI framework is expected to let the renderer refuse a window's close request and close the window later, under Wayland and X11. The implementer MUST confirm it in the framework's API before relying on it; if it cannot, stop and report to the maintainer rather than quitting at once.
- Headless Chromium is expected to fire `pagehide` with `persisted` false when the harness closes the page or navigates it to another document that cannot be kept in the back-forward cache, and to keep a write whose promise resolved before that. The implementer MUST confirm both in the browser harness under WebGPU and WebGL 2. If the harness cannot hide a page without discarding it, or cannot keep one in the back-forward cache, record that in the pull request and test only what it can, without a script that stands in for the browser.

### Non-Goals

- A notice when the process is killed, crashes or loses power, after a plugin failure, or on leaving a screen.
- Waiting for the handler at web page close, and any change to how `tx.storage` persists.
- Lifecycle events other than the stop notice: no paused, resumed, shown or hidden events.
- A host-drawn notice during the wait.
- Handling SIGHUP, SIGQUIT or any signal other than SIGINT and SIGTERM.
- Telling a plugin why it is being stopped.

## Tasks

- [ ] The runtime and both engines in `tx-plugin`
  - [ ] `tx.stopping` in the prelude, through the registration check `mount`, `command` and `provide` use; whether a handler was registered reported beside what the plugin offers; tests for a registration after evaluation, a second registration, a handler that is not a function, and a plugin that registers only a handler
  - [ ] Calling the handler as a bounded run and reporting when it has settled, in the desktop engine and in the web worker
  - [ ] The stop in `Routed`: notify the plugins it ends together, keep every isolate running and answering calls, end at the deadline from the settable clock or when every handler has settled, stop a run still going at the deadline, perform every storage request gathered before dropping an isolate; tests with the clock set for each Stopping scenario that does not need a window
  - [ ] `Routed::reload` reordered: stop the plugin and its running providers, then retire the providers and start the plugin afresh; tests that a provider answers a call from the reloaded plugin's handler, that a call still waiting when the stop ends rejects, and that the next call starts the provider afresh
  - [ ] Refusals during a stop: `tx.select`, `tx.input`, `tx.grid.select` and a command's `open`; tests for each, and for `tx.clipboard.write`, `tx.browse` and `tx.plugins.open` refused by their key rule
  - [ ] No notice for a failed plugin, a provider started afresh because it failed, or a plugin whose entry module has not finished evaluating; tests for each
- [ ] The application and the shell
  - [ ] `tx-ui`: a quit message; the stop over every opened session and running provider; no description asked of a plugin being stopped; input withheld during the wait; F10, a close request and F8 ending or widening the wait as Stopping says; F9 and opening another plugin giving no notice; session tests with a fake engine for each rule
  - [ ] `tx-render`: F10 and the close request sent to the plugin thread as quits, the close request intercepted so the window stays open, the last frame kept, and quitting when the plugin thread says the stop has ended; every point of the first verification gate
  - [ ] The stderr lines for a handler that failed or did not finish
- [ ] The command line
  - [ ] `tx-cli`: SIGINT and SIGTERM handled while the application or a plugin command runs, and not for host commands; a stop after a command settles; exit statuses 130 and 143; the command's own status kept whatever the handlers do
  - [ ] Tests on spawned child processes: a command ending with a handler that writes; SIGINT and SIGTERM during a command, with a provider notified; a second signal ending the wait; a handler that throws leaving the status unchanged; a command that fails not notifying its own plugin; a host command keeping the default effect of SIGINT
- [ ] The web
  - [ ] F8 stopping and waiting through the worker, providers included
  - [ ] `pagehide` posting the notice without waiting when the page is not kept in the back-forward cache; no notice on `visibilitychange`; failures written to the console
  - [ ] Browser scenarios under WebGPU and WebGL 2: a reload whose handler's write lands before the fresh start, a resolved write that survives closing the page, a tab switch giving no notice where the harness can hide a page, and every point of the second verification gate
- [ ] Declarations, demonstration and manual
  - [ ] `plugins/api/tx.d.ts`: `stopping(handler: () => void | Promise<void>): void` on `tx`
  - [ ] The demonstration storage screen saving a draft in its stop handler and showing it restored, and a demonstration provider with a handler
  - [ ] Describe `tx.stopping` in `docs/manual/plugins.md`, with 130 and 143 in its exit code table and the web's best effort stated plainly
  - [ ] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request
  - [ ] Mark this change complete in its status, its tasks, `docs/index.yml` and `docs/index.md`

## Open Questions

None.

## Shared Sections

This change adds a member to the `tx` object in [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api), a row to [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), a bullet to [Plugin System: Plugin Commands](../specs/plugin-system/index.md#plugin-commands) and [Plugin System: Constraints](../specs/plugin-system/index.md#constraints), and changes the reload bullet of [Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities), the exit codes of [Architecture: Command Line](../specs/architecture/index.md#command-line), the reload, home and quit rules of [Architecture: Application Shell](../specs/architecture/index.md#application-shell), and the description rules of [UI: Screens](../specs/ui/index.md#screens). [0059](./0059-release-3-0-0.md), the only other draft change, touches none of these sections and depends on this change.

## References

- Spec: [Plugin System: Stopping](../specs/plugin-system/index.md#stopping), [Architecture: Application Shell](../specs/architecture/index.md#application-shell), [Architecture: Command Line](../specs/architecture/index.md#command-line), [UI: Screens](../specs/ui/index.md#screens)
- Related changes: [0060-let-plugins-provide-capabilities](./0060-let-plugins-provide-capabilities.md), [0064-move-plugin-storage-out-of-the-document](./0064-move-plugin-storage-out-of-the-document.md), [0066-let-plugins-sleep](./0066-let-plugins-sleep.md)
- [HTML: the `pagehide` event](https://html.spec.whatwg.org/multipage/indices.html#event-pagehide)
