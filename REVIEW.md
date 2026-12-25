# PR Review

## tx 3 conventions that are not findings

- Platforms: tx 3 supports Linux and the web only. macOS, Windows, Android and iOS are planned and must not be claimed as supported, and their builds are a non-goal of the 3.0.0 release. Do not ask for Windows or macOS portability, and do not flag Unix-only APIs (`std::os::unix`, libc flags) in tx 3 crates.
- Change ownership: each pull request implements the change document named in its description. Behaviour that a later change document owns, in its tasks or in this PR's change document Non-Goals, is not a finding here. Before reporting that code violates the spec, confirm the requirement exists in the linked spec or change document. A target whose platform pull request in the same change document is still to land is not a finding if that document's tasks mark it pending and it refuses the new capability as unavailable on the target; one that exposes the capability without refusing it is a finding.
- Path containment races: tx checks that a plugin file or asset resolves inside its marketplace (canonicalize, then open). A race that swaps a path between the check and the read is not a finding. Only a process that can already write to the user's marketplace directory can win it, and it already has the user's file access. A plugin cannot race its own load, and a decoded asset reaches only the screen, never the plugin. The same holds for symbolic links under the data directory (`storage/`, `removed/`): tx follows a link that the user, or a process with the user's file access, placed there, and a plugin cannot create one through `tx.storage`, whose writes rename a file over the key's name. Following such a link is not a finding against the storage capability's per-plugin boundary.
- Plugins sabotaging themselves: a plugin that patches its own globals or prototypes (Array.prototype, Promise, Object) can change how its own results are checked or reported. That is not a finding as long as the host still never draws or accepts a value that is not a valid description, and the plugin still fails within the time and memory bounds. Such a plugin can only harm itself.
- Layout clipping: a node with a fixed `width` or `height` is laid out at exactly that size, and its children are given space within it; whatever falls beyond the parent's edge is then cut off. Children are not re-allocated within the clipped size. This is UI § Cells and Layout ("given exactly that size … cut off if its parent has less"), not a finding.
- Screen handlers: `open`, `key` and `event` return `void` by contract (UI § Screens). `open` is called before the first `view`, and a promise a handler returns is not awaited and does not delay a view; a rejection still fails the plugin. An asynchronous result reaches the screen through the redraw on its delivery. Viewing a screen whose async `open` has not settled is not a finding.
- Empty cell lists: an empty `cells` array is not a list of cells (Dialogs § Select Request). An option declaring a `label` alongside `cells: []` has declared exactly one shape and is accepted; an option with only `cells: []` has declared neither and is rejected. No separate validation of an empty cell list exists or is wanted, so accepting the first is not a finding.
- Version: Release Please writes one version into the Rust workspace and `package.json`, a test holds the two equal, and the release build stamps it into the packaged plugin API declarations. Do not flag code that takes the tx version from the workspace (`CARGO_PKG_VERSION`).
- Workflow lint rules: `project-paginated-list`, `project-polling-read` and `project-workflow-run` read a step's `run` as this repo's workflows write it, an unquoted key with unquoted literal arguments. Quoted keys or flags, and a job `env` entry named `run`, are not findings. For `project-polling-read` neither are a redirect after the whole assignment, a fallback command inside the substitution that can fail too, and a loop without its own `sleep` nested in a polling one.
- Release validation: a Release Please release commit always changes `.release-please-manifest.json`, so its push CI run runs `mise run check` in full, never the documentation-only shortcut.
- Wait registration in end-to-end tests: `crates/tx-cli/tests/launch` runs `tx` as a child process and cannot observe when the driver registers a `wait`. That a command, a key or a leaving client is handled while a wait is pending is asserted deterministically over the socket by `crates/tx-control/tests/connection.rs`, which first waits for the driver's wait tally. A tx-cli test that does not synchronise on registration is not a finding.
- Definitions and reloads: a loaded plugin, its screen included, keeps the definition it was loaded with until it, or a plugin that uses it, is reloaded, whatever its manifest says meanwhile; opening it again shows it as it was left, unless by then it needs approval or is refused. A provider whose manifest dropped its `entry` before its screen was first opened opens as its diagnostic, while calls still reach it until that reload. A plugin's `uses` are checked against its providers' versions when it is opened or reloaded, not when another plugin's reload changes a provider. Which plugin has the home screen is decided at startup: F9 opens it as its manifest then stood, or shows its diagnostic when it can no longer show a screen, never the next claim; sessions are kept by name, so F9 shows a screen already open under that name. A home plugin that was withheld at startup is looked up again by its name.
- Fixtures that count descriptions: a test or browser fixture whose `view` counts its own calls, to show how often the host asked for a description, is an instrument, not a plugin relying on undefined presentation (UI § Screens). The count is only compared with bounds, so it is not a finding.
- Checks without a network: a `mise` task said to need no network, such as `check:vendored`, makes no request in the check it runs. That Cargo may first download the locked dependencies of the tool it builds, as for every `check:*` task, is not a finding.

## tx 3 rules

Request changes for any of these:

- A pull request with significant changes for more than one platform (today desktop and web), or a split that departs from this: shared work lands first, alone or with the first platform's pull request; then one per platform, each passing `mise run check` on its own; the change document's tasks name the split. Mechanical edits that keep another target building and its tests passing are not significant.
- A crate other than `tx-render` that depends on the UI framework, or renderer types that leak into the runtime, marketplaces, capabilities, updates or the command line. Only the renderer and the shell use the UI framework.
- A capability whose refusal paths are untested. Every capability is tested refusing what was not declared, what was declared but not approved, and what the target cannot provide, as well as granting what was approved.
- Any code path that builds a shell command string or runs a program through a shell. A program runs with its arguments as separate values.
- A path by which a plugin reaches anything beyond its declared and approved capabilities: plugins are untrusted, and isolation plus approval is the boundary.
- A change to the plugin API declarations without the matching host change, or the reverse.

## Linting and Comments

Apply [Architecture: Linting and Comments](docs/specs/architecture/index.md#linting-and-comments) to every source file:

- Never ask for a comment, a documentation comment or a `doc` attribute. Ask for a clearer name, a narrower type, a smaller unit, a test, or a change to a spec.
- When you report something a lint rule could have reported, name the rule: the compiler or Clippy lint to enable, or the project rule to add under `lint/`. The finding is closed only when the pull request adds or tightens that rule and fixes every instance it reports. When no rule fits, say so.
- Request changes for any comment in source other than `#!/usr/bin/env bash` as the whole first line of a Bash file, any suppression directive, any attribute that switches off or lowers a check (`#[allow]`, `#[warn]`, `#[rustfmt::skip]`, `coverage(off)` and the like), and any `#[expect]` that lacks a reason, is written as an inner attribute, or sits on anything but one item that contains no other item and no statement-position macro. Request changes when the pull request adds an exception, removes a rule or lowers its level without naming it and its reason in the description.

## Task Cross-Reference

Cross-reference every PR against task lists in `docs/changes/` and `docs/tasks.md`. If the PR completes work tracked in those files, the task checkboxes MUST be updated in this same PR. Request changes if missing.

A change document's Motivation (and the problem framing in its Summary) records the situation as it stood at proposal time and stays written in that moment's present tense; it is deliberately not rewritten to past tense when the document is marked complete. What records completion is `**Status:**`, the task checkboxes, and `docs/index.yml`. Do not request that Motivation prose be retensed or reconciled with a `complete` status.

## Plugin Checklist

Use the [plugin guide](docs/manual/plugins.md) as the practical reference. For changes to plugins, the declarations or the plugin runtime, verify:

- Plugins in this repository type-check against `plugins/api/tx.d.ts` and import only files of their own marketplace by relative path; one plugin uses another only through `provides` and `uses`.
- A failing or refused plugin shows a diagnostic with its reason and remedy, and does not stop another plugin from running.
- Marketplace names and plugin names are safe and unique, and every entry, module and asset resolves inside its marketplace.
- Observable behaviour has tests, on both targets where it differs, coverage stays at 100% outside the excluded crates, and `mise run check` passes.

## Driving Without a Window

- Removing a driven socket — the socket at exit, a stale socket being replaced, or the temporary name the socket is bound under — is a comparison of device and inode against an entry the server holds open, followed by `unlinkat` through the opened directory, exactly as [Architecture: Driving Without a Window](docs/specs/architecture/index.md#driving-without-a-window) sets the standard. Linux has no atomic unlink-if-same-inode call, and processes of the same user are inside the trust boundary: the socket's directory must be owned by the user and writable by neither its group nor others, so only a process with the user's own file access can act in the window between the comparison and the `unlinkat`. That window is not a finding. This does not exempt removing, renaming or replacing anything whose identity was not compared against an entry the server holds open at the moment of comparison, and it does not exempt anything another user could reach.
