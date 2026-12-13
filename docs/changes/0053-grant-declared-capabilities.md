# 0053: Grant Declared Capabilities

## Summary

Make capabilities real: record approvals, ask for them on the command line and in the application, withhold plugins that declare more than was approved, and implement `clipboard`, `fetch` and `exec`. Implements [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities) and [Approval](../specs/plugin-system/index.md#approval).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0048, 0050, 0051, 0052

## Motivation

- Until this change a plugin can only compute and draw. Real plugins call services and run local tools.
- The prototype had one capability, clipboard writes limited to key presses, with no declaration and no approval.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities) and [Approval](../specs/plugin-system/index.md#approval) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- This change gives untrusted code outbound network access and the ability to run local programs, gated by approval. It MUST be reviewed for security before it merges, and every refusal path in the spec MUST have a test.
- Comparison of declared against approved capabilities MUST be exact and canonical: origins compared after normalising case and default ports, program names compared byte for byte.
- Approval records MUST be written atomically under the per-user data directory. What a record holds is owned by the spec; [0060](./0060-let-plugins-provide-capabilities.md) adds what it holds for the plugins a plugin uses.
- The approval text MUST be produced by one function used by the command line and the application, so both always show the same thing.
- `fetch` on the desktop MUST check the origin before connecting and on every redirect, and MUST NOT send cookies, stored credentials, or identifying headers. On the web it MUST go through the page with credentials omitted and with a redirect treated as a failed request.
- `exec` MUST spawn the program directly with an argument vector. No code path may build a command string.
- The size bounds on clipboard writes, responses, and collected output MUST be enforced and tested. The bounds on a response and on collected output MUST be chosen here and recorded in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits).
- Deleting approval records on removal, ordered before the marketplace is removed, and discarding stale records on `add`, extend the commands from [0051](./0051-add-marketplaces.md).
- The request and result types of `fetch` and `exec` MUST be added to the published declarations exactly as [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities) defines them.
- The `plugins` capability MUST read the same name ownership the command line uses, and its `open` MUST go through the shell's own path for opening a plugin's screen, so approval, refusal and state keeping cannot differ between a launcher and any other way a screen is opened. It never runs a headless command.

#### Scenario: Both surfaces show the same approval

- **GIVEN** a marketplace whose plugins declare `fetch` to two origins and `exec` of one program
- **WHEN** approval is requested by `tx marketplace add` and by opening a withheld plugin in the application
- **THEN** the two list the same plugins, capabilities, origins, programs and statement, from the same source

## Design

### Approach

`tx-market` gains the approval store and the comparison. `tx-plugin` gains a capability gate consulted on every capability call, with the grant computed once when the plugin is loaded. Each capability is a host function behind that gate: clipboard through the renderer during a key or event; fetch through an HTTP client on the desktop and the page's own facility on the web; exec through direct process spawning, desktop only. The approval screen is a host screen drawn through the description path.

### Decisions

- **Decision**: Compute the grant when the plugin loads and never widen it.
  - **Why**: A grant that cannot change at run time is one thing to reason about and test.
  - **Alternatives considered**: Asking at first use, which the spec rejects.
- **Decision**: On the desktop, follow redirects in the host, one hop at a time; on the web, follow none.
  - **Why**: It is the only way to check every hop against the declared origins. A page cannot inspect a redirect before the browser follows it, so the web target cannot check a hop and refuses them all.
  - **Alternatives considered**: Letting the HTTP client follow redirects, which can leave the declared origins unseen.
- **Decision**: Use the platform's certificate trust for `fetch`.
  - **Why**: Users expect `tx` to trust what their system trusts, including private authorities.
  - **Alternatives considered**: A bundled trust store, which ignores system configuration and must be updated by releasing `tx`.

### Non-Goals

- The `storage` capability ([0054](./0054-add-plugin-storage.md)).
- Capabilities the spec lists as not offered: timers, files, environment variables, sockets, clipboard reads.
- Revoking approval without removing the marketplace.
- Reporting capability changes during `tx update` ([0058](./0058-add-updates.md)).

## Tasks

- [x] Declarations and approval records
  - [x] Canonical capability sets and the declared-versus-approved comparison
  - [x] The approval store, atomic writes, and deletion on `marketplace remove`
  - [x] Withhold plugins that declare more than was approved, and report them as withheld
- [x] Approval on the command line
  - [x] The shared approval text
  - [x] `marketplace add` and `install` asking on a terminal and honouring `--approve` off one
  - [x] `marketplace approve`
- [x] Approval in the application
  - [x] Approval screen for a withheld plugin on the desktop
  - [x] The same on the web, recorded in browser storage per deployment
- [x] Clipboard
  - [x] Writes honoured only while answering a key or the event it caused
  - [x] Refusal in headless commands and the size bound
- [x] Fetch
  - [x] Origin check before connecting and on each redirect
  - [x] No ambient credentials or identifying headers; response size bound
  - [x] Web implementation with credentials omitted and redirects failing
- [x] Exec
  - [x] Direct spawn by name from `PATH` with an argument vector and bounded collected output
  - [x] The attached mode for headless commands
  - [x] Refusal on the web
- [x] Plugins
  - [x] `list` from name ownership without loading a plugin
  - [x] `open` with no arguments, honoured only for the plugin on screen while it answers a key; refusal elsewhere and in headless commands
  - [x] A launcher in the demonstration marketplace that claims the home screen and uses it

## Open Questions

- [x] Which HTTP client is used on the desktop? It must be maintained and able to disable automatic redirects.
  - **Decision (2026-12-13)**: `reqwest` 0.13, blocking, with `rustls` (the `aws-lc-rs` provider and the platform's certificate verifier), built with automatic redirects disabled (`redirect::Policy::none()`) and with no proxy taken from the environment. It is the most widely used maintained Rust HTTP client and it can turn redirects off, which is what lets the host follow them itself: one hop at a time, at most 10, checking each hop's origin against the declared origins before connecting to it, refusing a hop to any other origin with nothing sent there, dropping `authorization`, `cookie` and `proxy-authorization` when a hop changes origin, and turning a `303`, or a `301` or `302` answering a `POST`, into a `GET` without a body. It is a desktop-only dependency; the web target uses the browser's `fetch` and never enters the WebAssembly build.

## References

- Spec: [Plugin System](../specs/plugin-system/)
- Related changes: [0048-run-plugins-in-an-isolate](./0048-run-plugins-in-an-isolate.md), [0050-add-the-web-target](./0050-add-the-web-target.md), [0051-add-marketplaces](./0051-add-marketplaces.md), [0052-add-the-launch-surface](./0052-add-the-launch-surface.md)
