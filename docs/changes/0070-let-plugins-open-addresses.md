# 0070: Let Plugins Open Addresses

## Summary

Add `tx.browse(url)`, a host capability beside `tx.clipboard.write` that opens an address in the user's browser, or mail client for `mailto`, from the plugin's own code. It is declared as `browse` and approved, honoured only while the plugin answers a key the user pressed and once for each such key, refused in a headless command as a capability that target does not provide, and held to the check [0069](./0069-open-links-on-nodes.md) defines for links. It returns nothing: the host opens the address as it opens a link, through the renderer on the desktop and in the page on the web, where nothing opens, and nothing fails, when the page holds no user activation. Implements the `browse` capability of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities) and its member of [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api), the opening of an address among the capabilities [UI: Paste](../specs/ui/index.md#paste) and [UI: Pointer Input](../specs/ui/index.md#pointer-input) do not count as a key press for, and the opening of web and mail addresses in [Architecture: Components](../specs/architecture/index.md#components).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0069

## Motivation

- A link covers what the user clicks. A key whose meaning the plugin decides — `o` on the selected row, a row action of a grid-select, a command in a palette — has to open an address from code, and the only route today is `tx.exec` of a browser, which needs `exec`, runs a program of the plugin's choosing, and does not exist on the web.
- A browser opens a new browsing context only within a user activation, and a plugin on the web runs in a worker. What the user sees when the browser would refuse has to be specified, the same way for every plugin, and testable.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- The capability MUST be tested refusing what was not declared, what was declared but not approved, what the target cannot provide, and an address the check refuses, as well as granting what was approved; and refusing a call made while the plugin answers no key, and a second call for one key.
- A test MUST NOT launch a browser or mail client on the desktop, and MUST NOT send a request off the machine: an open is observed at the seam [0069](./0069-open-links-on-nodes.md) adds.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

The `browse` bullet of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities) and its scenarios, the general refusal rules of that section, `browse` in [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api), what [Plugin System: Approval](../specs/plugin-system/index.md#approval) shows, the check and the opening of [UI: Links](../specs/ui/index.md#links), and the key-press rules of [UI: Paste](../specs/ui/index.md#paste) and [UI: Pointer Input](../specs/ui/index.md#pointer-input) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- `tx-market` MUST read `browse` in a manifest entry's `capabilities`, accepting only `true`, MUST record it in approvals, and MUST show it on every approval request as `browse: open web addresses in your browser and mail addresses in your mail client while you press a key in it`, marked new when a declaration widens to it, as the other capabilities are.
- `tx-plugin`'s gate MUST refuse a call in this order: not declared or not approved, naming the capability; in a headless command, as a capability the target does not provide because a command has no window; while the plugin answers no key; an address [0069](./0069-open-links-on-nodes.md)'s check refuses, with its reason; and a second honoured call for the key being answered. A refused call MUST NOT count as the key's one call. An honoured call MUST become an effect carrying the serialised address, on the path a clipboard write takes.
- On the desktop, the engine MUST judge a call when it is made, as it judges a clipboard write.
- On the web, the worker MUST judge a call when it is made, as it judges a clipboard write, so that a refusal throws from `tx.browse` on both targets: the verdicts the host gives the worker for each run MUST cover `browse`, including whether the run's key has had its call, and the worker MUST apply the address check before it forwards the call. The host side of the worker MUST check the address again with `tx-plugin`'s function before it records the effect, so that only an address that function accepts is ever opened. One table of addresses MUST be run against the worker's check in the browser harness and against `tx-plugin`'s function, and they MUST agree.
- `tx-ui` MUST hand an honoured call's address to `tx-render` through the path [0069](./0069-open-links-on-nodes.md) adds for links, and `tx-render` MUST open it exactly as it opens a link: through the UI framework's open-URL on the desktop, and on the web with `window.open` and `noopener,noreferrer` after checking the page's user activation. No crate other than `tx-render` MAY open an address, and this change adds no second way to open one.
- Tests observe an open as [0069](./0069-open-links-on-nodes.md) does: on the desktop through the addresses `tx-ui` hands out, recorded where the session harness reads them, and on the web through the harness's record of `window.open` calls and the pages the DevTools protocol reports. The browser refusal is driven by a key the browser does not count as a user activation, with no prepared script standing in for the browser.
- `plugins/api/tx.d.ts` MUST gain `browse(url: string): void` on `tx`, in the same pull request as the host.
- The demonstration marketplace MUST exercise `tx.browse`: a plugin that declares `browse`, a key that opens the address of the row or link it has selected, and a key that tries an address the check refuses and shows the error.
- `docs/manual/plugins.md` MUST describe `browse` in the capabilities table, its approval line, the key-press rule and the one call for each key, the check it shares with links, that it returns nothing and never says whether the address opened, that it is refused in a command, and that on the web a key the browser does not count as an activation, such as Escape, opens nothing.

## Design

### Approach

The capability follows `tx.clipboard.write` through every layer: a manifest member and an approval line in `tx-market`, a grant and a gate in `tx-plugin`, an effect the session collects after the plugin answers, and an update the shell acts on. What the shell does with it is what [0069](./0069-open-links-on-nodes.md) already does for a link: the same address check, the same hand-over from `tx-ui` to `tx-render`, and on the web the same activation check before the page opens anything. On the web the worker judges the call synchronously from the verdicts it is given, so a refused call throws in the plugin, and the host side checks the address once more before anything opens.

### Decisions

- **Decision**: `tx.browse` needs a declared and approved `browse` capability.
  - **Why**: This is the maintainer-accepted recommendation. The plugin, not the user, chooses the address and the moment, and the user is shown nothing before it opens; approval is where the user learns that the plugin can do so. A link, which shows its address and is chosen by the user, needs none.
  - **Alternatives considered**: No capability, as for links, which lets any plugin open addresses the user never saw; folding it into `plugins` or `exec`, which approve unrelated things.
- **Decision**: A call is honoured only while the plugin answers a key the user pressed, and only once for each such key.
  - **Why**: It is the rule `tx.clipboard.write` and `tx.plugins.open` already follow, and the one that makes the targets agree: a browser opens a new browsing context only within a user activation, which a key press gives, and opening one consumes it, so a second open for the same key is refused there anyway. Holding the desktop to the same rule means the same plugin behaves the same on both, and no plugin can open tabs from a timer or a network response.
  - **Alternatives considered**: Any time on the desktop and whatever the browser allows on the web, which differs by target and lets a plugin open pages on its own; counting a click as a key press, which [UI: Open Questions](../specs/ui/index.md#open-questions) keeps open and which links make unnecessary for clicks.
- **Decision**: `tx.browse` returns nothing; a refusal throws when the call is made, and nothing is reported afterwards.
  - **Why**: It matches `tx.clipboard.write`. Whether an address opened cannot be known honestly: on the web `window.open` with `noopener` returns nothing either way, and on the desktop the platform hands the address on without saying whether a browser took it. A promise would resolve with nothing to say.
  - **Alternatives considered**: A promise resolving to whether the address opened, which the web cannot answer truthfully.
- **Decision**: When the page holds no user activation as it comes to open an address, it opens nothing and asks the browser for nothing; nothing fails and the plugin is told nothing.
  - **Why**: The call has already returned, so there is no one to tell. It is how the platform refusing a clipboard write is already treated, it leaves no blocked pop-up notice the user did not cause, and it can be tested: no `window.open` call and no new page. With the key-press rule it is reached only by a key the browser does not count, such as Escape, or by an activation that lapsed while earlier input was answered.
  - **Alternatives considered**: Showing the address on an address line for the user to click, which would give the user a fresh activation but puts on screen a link the plugin never drew, and is left for later if the case proves common; opening at the next activation, which opens a page at a moment the user did not expect; asking the browser anyway, whose answer the page cannot observe.
- **Decision**: A headless command is refused as a target that does not provide `browse`.
  - **Why**: A command has no window, and only the renderer, which a command never starts, opens addresses. A command that needs a browser can run one through `exec`, declared and approved as such.
  - **Alternatives considered**: Opening from the command line through a program the host runs, which adds a second opening path outside `tx-render` and runs a program on the plugin's behalf that `exec` never approved.
- **Decision**: `tx.browse` uses the check links use, so this change depends on [0069](./0069-open-links-on-nodes.md).
  - **Why**: An address a link could not name should not open by code either, and one check defined and tested once cannot drift into two rules. [0069](./0069-open-links-on-nodes.md) also adds the opening in `tx-render` and the page's activation check this change reuses.
  - **Alternatives considered**: A check of its own here, which would duplicate the rule; landing this change first and moving the check into it, which reverses the order the maintainer accepted.
- **Decision**: On the web the worker checks the address before forwarding, and the host side checks it again with the Rust function.
  - **Why**: A refusal must throw from the call on both targets, and the worker answers a call synchronously, without waiting on the page, so it needs the check itself. Checking again on the host side means what opens is always decided by the one function links use, whatever the worker's copy does; the shared table keeps the two in agreement.
  - **Alternatives considered**: Refusing asynchronously after forwarding, which a call that returns nothing cannot report; trusting the worker's check alone, which would let a second implementation decide what opens.

### Verification Gates

- A browser is expected not to count an Escape key press as a user activation, as the HTML Standard says. The implementer MUST confirm, in the browser harness under WebGPU and WebGL 2, that a plugin calling `tx.browse` on Escape opens nothing and throws nothing, and that the same call on another key, with the round trip through the worker, opens the address. If headless Chromium counts Escape, stop and report to the maintainer rather than standing in for the browser with a script.

### Non-Goals

- A click counting as a key press; [UI: Open Questions](../specs/ui/index.md#open-questions) keeps it open.
- Showing the address before `tx.browse` opens it, or asking the user to confirm.
- Telling the plugin whether the address opened.
- Opening into a named window or reusing one.
- Schemes other than those [UI: Links](../specs/ui/index.md#links) accepts.
- Copying an address, and links, which [0069](./0069-open-links-on-nodes.md) adds.

## Tasks

- [x] The capability in `tx-market`
  - [x] Read `browse: true` in a manifest's `capabilities`, refusing any other shape; record it in approvals; show its approval line, marked new when a declaration widens to it; manifest, approval and record tests
- [x] The gate and both engines in `tx-plugin`
  - [x] Grant and gate `browse` in the order the functional requirements give, with the address check from [0069](./0069-open-links-on-nodes.md) and one honoured call for each key; an effect carrying the serialised address
  - [x] Desktop: judge the call when it is made
  - [x] Web: verdicts covering `browse` and the key's one call; the worker's address check before forwarding; the host side's second check before the effect
  - [x] Refusal tests on both engines: undeclared, unapproved, in a headless command on the desktop, while answering no key — after a sleep, from a click, `enter` or `leave`, from `paste`, and as a provider answering a call — a refused address, and a second call for one key; the address table against the worker's check and the Rust function
- [x] Opening
  - [x] `tx-ui`: hand an honoured call's address to `tx-render` through the path [0069](./0069-open-links-on-nodes.md) adds; session tests with a fake engine for each Plugin System scenario of `browse`
  - [x] Browser scenarios under WebGPU and WebGL 2, opening only addresses the harness serves: a key opens the address, a second call for the key is refused, a refused address throws, a key the browser does not count opens nothing and throws nothing; every point of the verification gate
- [x] Declarations, demonstration and manual
  - [x] `plugins/api/tx.d.ts`: `browse(url: string): void` on `tx`
  - [x] Declare `browse` for a demonstration plugin, with a key that opens the selected address and a key that shows the refusal of an address the check refuses
  - [x] Describe `browse` in `docs/manual/plugins.md`
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None.

## Shared Sections

This change adds a capability and its scenarios to [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), a member to [Plugin System: Plugin API](../specs/plugin-system/index.md#plugin-api) and a bullet to its Constraints; touches the bullets of [UI: Paste](../specs/ui/index.md#paste) and [UI: Pointer Input](../specs/ui/index.md#pointer-input) that list the capabilities needing a key press, the click question of [UI: Open Questions](../specs/ui/index.md#open-questions), and [UI: Links](../specs/ui/index.md#links), which [0069](./0069-open-links-on-nodes.md) adds; and adds rows to the changelogs of [Plugin System](../specs/plugin-system/), [UI](../specs/ui/) and [Architecture](../specs/architecture/), which [0065](./0065-stream-fetch-responses.md) and [0069](./0069-open-links-on-nodes.md) also change. It depends on 0069 and not on 0065; whichever of this change and 0065 lands later merges its rows beside the earlier's.

## References

- Spec: [Plugin System](../specs/plugin-system/), [UI: Links](../specs/ui/index.md#links), [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0069-open-links-on-nodes](./0069-open-links-on-nodes.md)
- [HTML: Tracking user activation](https://html.spec.whatwg.org/multipage/interaction.html#tracking-user-activation)
