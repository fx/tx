# 0082: Configure Plugin Bounds

## Summary

Let a plugin declare its own memory bound and its own bound on one whole `tx.fetch` response, as `memory` and `response` under `capabilities` in its manifest entry, in place of the defaults of 64 MiB and 4 MiB. A bound above its default is shown and approved like a capability; one at or below it applies without approval. Both have a fixed ceiling. Implements the `memory` and `response` members in [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities) and their rows in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0048, 0053

## Motivation

- Every plugin runs with 64 MiB of memory on the desktop, and the bounds taken from it — 4 MiB for one module, 64 MiB for all modules of a plugin, 4 MiB for the result of one run — hold on both targets. A plugin that edits a large file, or keeps a large data set in memory to show it, fails on a bound that suits most plugins but not it, and there is nothing its author or its user can do about it.
- `tx.fetch` refuses any response over 4 MiB. A client that reads a large export or a large document from a service it is approved to reach cannot read it at all, and streaming it is not always an answer: some formats are only useful whole.
- A smaller plugin cannot ask for less either, so a plugin whose author knows it needs little still holds the whole default.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and the web MUST be tested on both, the web's in the worker harness (`crates/tx-plugin/tests/worker.rs`), the deployment tests (`crates/tx-web/tests/address.rs`) and the browser harness.
- The manifest MUST be tested accepting each bound at 1 and at its ceiling, and refusing 0, a value past the ceiling, a negative number, a fraction, a string, a boolean and `null`, and a `response` past a quarter of the default and of a declared memory, each with a message naming the field; and accepting a memory below 16 MiB with no `response`, whose grant keeps the default response bound.
- Approval MUST be tested for what lies beyond a record, what lies within it, the union of two reaches, the request's text and its `(new)` marker, a record that reads back as written, a lowered bound needing nothing, a recorded bound past its ceiling approving nothing, and a provider whose raised bound leaves its users' approvals as they are.
- The desktop MUST be tested unchanged at the default bounds, with a raised memory bound letting a run that exhausts 64 MiB succeed and failing past it with a message naming the raised bound, with a lowered memory bound failing earlier, and with the module and result bounds following the memory bound; `tx.fetch` MUST be tested unchanged at 4 MiB and, with a raised bound, delivering a body over 4 MiB and refusing one a byte past the raised bound with a message naming it, and with a lowered bound delivering a body at it and refusing one past it.
- An approved raise MUST be tested reaching the plugin's grant in bytes, and an unapproved one being withheld, on the desktop and the web.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- A plugin's `capabilities` MAY declare `memory`, a whole number of MiB from 1 to 1,024, and `response`, a whole number of MiB from 1 to 256. A `response` greater than a quarter of the plugin's memory — its declared `memory`, or 64 MiB when it declares none — MUST make the manifest invalid, as MUST a value of any other shape or outside its range, with a message naming the field, such as `plugins[0].capabilities.memory: must be a whole number of MiB from 1 to 1024`. The quarter rule applies only to a declared `response`: a plugin that declares none MUST keep the 4 MiB default whatever its memory, so `memory: 8` with no `response` is valid.
- A plugin MUST run with the bounds it declares, and with the defaults for those it does not. Its memory bound MUST set the memory the desktop gives its isolate, and the bounds taken from it on both targets: one module a sixteenth of it, all modules together as much as it, the result of one run a sixteenth of it. Its `response` MUST bound one `fetch` response that is not streamed, on both targets. A failure MUST name the bound in force.
- A bound at or below its default MUST apply without approval and MUST NOT be shown. A bound above its default MUST be shown for approval, as `memory: up to 256 MiB` and `response: fetch responses up to 16 MiB`, and MUST withhold the plugin until approved. A bound raised beyond what is recorded MUST withhold the plugin again, its line marked `(new)`; a bound lowered needs nothing.
- The approval record MUST hold an approved bound, and an entry holding a bound past its ceiling MUST approve nothing, as any entry this `tx` cannot read.
- A bound MUST NOT count toward what a provider can reach: a provider's raised bound is not part of what the plugins that use it reach, so their approvals stay as they are and they need no new approval. Like the users of any provider awaiting approval, they run again once the provider's raise is approved.

## Design

`tx-market` reads `memory` and `response` as two optional members of `Capabilities`, in MiB, with public constants for the defaults (64 and 4) and the ceilings (1,024 and 256). The manifest parser and the approval record share one parser, so a record entry past a ceiling fails to read and approves nothing. Approval compares a bound against the larger of its default and what is recorded: a declared bound beyond that is what needs approval, the bound a plugin runs with is the smaller of what it declares and that allowance, and the union of two reaches takes the larger bound. The request shows a line for each bound above its default. A provider's reach — what its users' approval records — leaves the bounds out.

`tx-plugin`'s `Grant` carries the bounds in bytes, `None` standing for the default. `Limits::of` gives the limits for one plugin, its own memory bound in place of the engine's, and both engines start a plugin with them: the desktop's isolate memory, module budget, failure message and result bound, and the web's module budget and the result limit its worker is given. `Gate::response` gives the plugin's response bound, which the desktop's and the web's whole-response reads use in place of `RESPONSE_BOUND`, and the message naming a response that is too large names it. `tx-ui` turns the MiB of an approved declaration into the grant's bytes with checked arithmetic.

### Decisions

- **A member of `capabilities`, not a member of its own.** An earlier `tx` refuses a capability it does not know, so a plugin that needs a larger bound is refused there with a clear message, rather than run with less memory than it needs and failing as it runs. A member of the plugin entry beside `capabilities` would not be refused by every earlier `tx`.
- **Fixed ceilings.** A bound is approved with one key press, so the ceilings keep one approval from handing a plugin the whole machine: 1,024 MiB is far beyond what a screen needs, and 256 MiB is a quarter of that. A declared response is held to a quarter of the plugin's memory, whatever is approved, which keeps its bound well inside the memory bound. It is not a guarantee that any response within it fits: a response is delivered whole, as `bytes` and as `text`, and text that expands on delivery, such as text full of control characters, can still exhaust the plugin's memory, so a plugin that reads such data raises its memory or streams it. An omitted `response` stays at the 4 MiB default whatever the memory, rather than following it down, so declaring a small memory never silently narrows `fetch`.
- **Raising needs approval, lowering does not.** A larger bound gives a plugin more of the user's machine, which is what approval is for; a smaller one gives less, like a narrowed declaration.
- **No setting overrides the manifest.** The approval record is the user's grant: the user sees the bound the plugin declares and approves it or not. A user or deployment setting that raised a bound beside that would be a second, unshown way to give a plugin more.
- **The web follows the bounds it can.** A browser gives a page no way to cap a worker's memory, so the web does not enforce the memory bound itself; the module and result bounds taken from it, and the response bound, it enforces as the desktop does.

### Non-Goals

- Any other bound: the time bound, the bounds on modules and results other than through the memory bound, a streamed response's held bytes, the call arguments bound, the storage bounds, the image bounds, collected program output and queued writes.
- A user or deployment setting that raises or lowers a plugin's bounds.
- Enforcing plugin memory on the web.

## Tasks

- [x] Read `memory` and `response` in the manifest with their ranges and the quarter rule; compare, record and show them in approval, leaving them out of a provider's reach; carry them into the grant in bytes and start each plugin with its own limits on the desktop and the web, bounding a whole `fetch` response by its own bound; tests for the manifest, approval, the desktop's memory, module, result and response bounds, the worker's limits, the grant on the desktop and the web, and the browser harness
- [x] State the bounds in the Plugin System spec, the plugin guide's bounds, manifest and approval sections, and reword Config's reason for the value bound

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), [Plugin System: Approval](../specs/plugin-system/index.md#approval), [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits)
- Related changes: [0048-run-plugins-in-an-isolate](./0048-run-plugins-in-an-isolate.md), [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md)
