# PR Review

## tx 3 conventions that are not findings

- Platforms: tx 3 supports Linux and the web only. macOS, Windows, Android and iOS are planned and must not be claimed as supported, and their builds are a non-goal of the 3.0.0 release. Do not ask for Windows or macOS portability, and do not flag Unix-only APIs (`std::os::unix`, libc flags) in tx 3 crates.
- Version: on `v3` the Rust workspace version is the placeholder `0.0.0` until the release tooling (docs/changes/0059) writes the one version into the workspace, package and plugin API declarations. Do not flag code that takes the tx version from the workspace (`CARGO_PKG_VERSION`) or compatibility results that follow from the placeholder.
- Change ownership: each tx 3 pull request implements the change document named in its description. Behaviour that a later change document owns, in its tasks or in this PR's change document Non-Goals, is not a finding here; command exit-status mapping, for example, belongs to docs/changes/0052. Before reporting that code violates the spec, confirm the requirement exists in the linked spec or change document.
- Path containment races: tx checks that a plugin file or asset resolves inside its marketplace (canonicalize, then open). A race that swaps a path between the check and the read is not a finding. Only a process that can already write to the user's marketplace directory can win it, and it already has the user's file access. A plugin cannot race its own load, and a decoded asset reaches only the screen, never the plugin.
- Plugins sabotaging themselves: a plugin that patches its own globals or prototypes (Array.prototype, Promise, Object) can change how its own results are checked or reported. That is not a finding as long as the host still never draws or accepts a value that is not a valid description, and the plugin still fails within the time and memory bounds. Such a plugin can only harm itself.
- Layout clipping: a node with a fixed `width` or `height` is laid out at exactly that size, and its children are given space within it; whatever falls beyond the parent's edge is then cut off. Children are not re-allocated within the clipped size. This is UI § Cells and Layout ("given exactly that size … cut off if its parent has less"), not a finding.
- Screen handlers: `open`, `key` and `event` return `void` by contract (UI § Screens). `open` is called before the first `view`, and a promise a handler returns is not awaited and does not delay a view; a rejection still fails the plugin. An asynchronous result reaches the screen through the redraw on its delivery, which docs/changes/0053 owns. Viewing a screen whose async `open` has not settled is not a finding.
- Empty cell lists: an empty `cells` array is not a list of cells (Dialogs § Select Request). An option declaring a `label` alongside `cells: []` has declared exactly one shape and is accepted; an option with only `cells: []` has declared neither and is rejected. No separate validation of an empty cell list exists or is wanted, so accepting the first is not a finding.

## Critical: Trusted Marketplace Execution

Marketplace plugins are explicitly trusted code and execute with tx's permissions. Dependency-install lifecycle scripts are therefore not a sandbox boundary. Do not require arbitrary timeouts for Git or Bun operations unless the specification defines one.

## Linting and Comments

Apply [Architecture: Linting and Comments](docs/specs/architecture/index.md#linting-and-comments) to every tx 3 source file:

- Never ask for a comment, a documentation comment or a `doc` attribute. Ask for a clearer name, a narrower type, a smaller unit, a test, or a change to a spec.
- When you report something a lint rule could have reported, name the rule: the compiler or Clippy lint to enable, or the project rule to add under `lint/`. The finding is closed only when the pull request adds or tightens that rule and fixes every instance it reports. When no rule fits, say so.
- Request changes for any comment in source, any suppression directive, any attribute that switches off or lowers a check (`#[allow]`, `#[warn]`, `#[rustfmt::skip]`, `coverage(off)` and the like), and any `#[expect]` that lacks a reason, is written as an inner attribute, or sits on anything but one item that contains no other item and no statement-position macro. Request changes when the pull request adds an exception, removes a rule or lowers its level without naming it and its reason in the description.

## Task Cross-Reference

Cross-reference every PR against task lists in `docs/changes/` and `docs/tasks.md`. If the PR completes work tracked in those files, the task checkboxes MUST be updated in this same PR. Request changes if missing.

A change document's Motivation (and the problem framing in its Summary) records the situation as it stood at proposal time and stays written in that moment's present tense; it is deliberately not rewritten to past tense when the document is marked complete. What records completion is `**Status:**`, the task checkboxes, and `docs/index.yml`. Do not request that Motivation prose be retensed or reconciled with a `complete` status.

## Landing Site Dev Server

`site/` runs in a container and is reached from the maintainer's machine over a Tailscale tailnet, so its Vite dev server binds `0.0.0.0` deliberately. Do not request an interface-specific bind: `localhost` accepts only in-container connections, and a tailnet address is assigned per workspace, so committing one breaks every other checkout. This is a dev-only server and is never part of the published artifact — the Pages workflow deploys static output from `site/dist`.

DNS-rebinding protection stays on instead: `server.allowedHosts` is the `.ts.net` suffix rather than `true`, so tailnet hosts are accepted and everything else is rejected.

## Plugin Checklist

Use the [plugin guide](docs/manual/plugins.md) as the practical reference. For plugin changes, verify:

- Core and plugin ownership boundaries remain intact, including type-only use of `@fx/tx/plugin` and of every published capability contract (`@fx/tx/config`, `@fx/tx/dialogs`, `@fx/tx/theme`, `@fx/tx/theme-override`, `@fx/tx/grid`). A bundled plugin may name another bundled plugin's vocabulary only through such a published specifier, never through a relative path into its directory; no module under `src/` may import one at all.
- A failed plugin contributes nothing and does not block healthy plugins.
- Marketplace plugin names are unique and safe; configured entries are non-empty repository-relative regular files contained after resolution.
- React and Ink come from injected dependencies rather than separate runtime imports.
- `plugins/dialogs` intentionally uses `require("node:stream")` under pinned Bun 1.4.4 because every tested non-require loader creates a synthetic uncovered function; do not request conversion until Bun coverage is fixed or Ink is replaced.
- The text input dialog has no control-sequence filter of its own. Since Ink 8, every complete `CSI` or `SS3` sequence is either resolved to a key, which `useInput` reports with empty input, or discarded before any handler runs, so text shaped like a sequence's payload — `[25~` on its own, say — was typed or pasted and appends. Do not request a shape test to reintroduce: it could only ever drop such literal text. A sequence that arrives incomplete and is flushed after Ink's escape timeout may still append its payload; do not request handling for it either, because provenance is unavailable — Ink strips the leading escape before `useInput` runs and exposes no flag saying it did, the same handler must append multi-character pastes so length cannot discriminate, and reading the raw stream would put a `data` listener on the stream Ink reads with `read()`.
- `plugins/dialogs/columns.ts` lays a row of cells into exactly its column's width inside `cell()`, which pads or cuts — the same construction the single-label path has always used. A column too narrow even for the fixed two-space gaps between its fields (nine or more fields in the narrowest supported terminal) therefore ends in an ellipsis. That is construction, not the frame's row truncation rescuing an over-wide row: the frame never receives one, and `docs/specs/dialogs/index.md` requires only that the frame not be what makes a cell fit. Do not request that the layout drop or elide a whole field instead — `docs/changes/0027-add-multi-cell-select-rows.md` records eliding a field as a non-goal.
- "Namespace-free" describes a bundled capability provider plugin itself — it claims no CLI command namespace — and says nothing about how its registry key is spelled; a capability's key becoming `@fx/tx/<name>` records that its contract has been published, and a bare key merely means that capability's contract is not published yet. Do not request that the two be made consistent with each other.
- Observable behavior has Bun tests, required coverage is preserved, and `bun run check` passes.
