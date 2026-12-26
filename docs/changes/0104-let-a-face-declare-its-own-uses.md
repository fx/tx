# 0104: Let a Face Declare Its Own Uses

## Summary

Let a plugin name, in `webUses`, the plugins only its browser module uses. One that is missing or not approved then holds back the face, and the plugin's command or screen goes on. Implements the amended [Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** draft
**Depends On:** 0060, 0086, 0087, 0097

## Motivation

- A plugin can have a command or screen (`entry`) and a face (`web`), but one `uses` for both.
- When its face starts to use a set of components, the command stops too, although it never calls them: it is blocked while they are missing, and withheld while the new `uses` is not approved.
- The author can avoid that today only by copying the components, or by splitting the face into a plugin of its own.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine.
- A command whose browser module's provider is missing, and one whose browser module's provider is not approved, MUST be tested to run through the executable.
- A provider with a `webUses` of its own MUST be tested when it is reached through `uses` and through `webUses`, and so MUST a cycle of each kind.
- Manifests and records without `webUses` MUST be tested to give the texts and records they gave before.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The manifest MUST accept `webUses` as [Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities) and [Plugin System: Marketplace Manifest](../specs/plugin-system/index.md#marketplace-manifest) state.
- Approval MUST treat it as [Plugin System: Approval](../specs/plugin-system/index.md#approval) states.
- `tx.marketplaces.list()` MUST give `withheldWeb` as [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces) states.
- `tx web` MUST NOT serve the face of a plugin `withheldWeb` names, MUST say why in its place, and MUST offer a face the modules its `webUses` names.

## Design

### Two graphs

The host asks two questions of the declared uses. Whether a plugin runs follows `uses` alone, exactly as before. Whether its browser module may be served follows `uses` and `webUses`, through every provider. Each has its own reach, its own cycles and its own answer: granted, withheld or blocked. A provider in `uses` is therefore judged twice: one that is in a cycle only together with `webUses` serves the command, and is unsatisfied for the browser module. The second is never better than the first.

A plugin without `web` in the middle of a chain needs no approval for what only the browser modules of others reach through it, since it has none to hold back. The browser module at the start of the chain shows that reach in its own request.

### The record

An entry of the approval record gets a second map, `webUses`, in the form of `uses`, written only when it is not empty. For the browser module both maps count together; for running only `uses` does. A name that moves from `uses` to `webUses` is therefore still covered, and one that moves the other way is not. What the module may reach through a `uses` provider beyond what running may is recorded there as well.

Approving what only a browser module waits for replaces that second map and leaves the rest of the entry as it is when the user confirms, so a provider or a manifest that has declared less for a while does not cost the command its approval. Approving a provider adds, for each browser module that uses it, what the request showed and no more. Where a module has meanwhile come to reach something else, it stays withheld until its own request, or that of the plugin in between, has shown it.

### What reports it

`tx marketplace list`, the output of `add`, `install` and `remove`, the detail of `tx update`, the approval request, and `withheldWeb` in `tx.marketplaces.list()`. A `problem` there obeys the rule for everything the capability gives, so an approval record that cannot be read is told without its path.

### Effects

- Manifests and records without `webUses` behave as before, texts included.
- When a provider named in `uses` gains a `webUses`, the face of each plugin that uses it is held back until the provider's own is satisfied, and until what it adds is approved. Their commands run.
- An earlier `tx` ignores `webUses` in the manifest and in the record. When it writes the record it drops them, so the face needs approval again after a return to a later one.
- Until the second pull request lands, `tx web` does not read `webUses`: a face that imports a module only `webUses` names is told that the import is not offered. It fails closed.

### Decisions

- **`webUses` beside `web`, not `uses` inside it.** `tx` 3.4 to 3.7 refuse a manifest whose `web` has a member they do not know, 3.4 and 3.5 even when the marketplace raises its `tx` range. A member of the plugin they do not know is ignored, so the command runs there from the same commit.
- **A second map in the record, not a mark on an entry of the first.** An earlier `tx` would read a marked entry as an approval to run with that provider.
- **Two graphs, not one with marked edges skipped at the end.** A cycle or a wider reach that only browser modules have would otherwise keep a command from running.
- **A name in both `uses` and `webUses` is refused.** `uses` counts for the module already, and two ranges for one provider have no single answer.
- **`withheldWeb` apart from `withheld`.** `withheld` keeps its meaning, a plugin that would not run, so a plugin that reads it goes on being right.
- **The standard marketplace's `tx` range stays `^3.5.0`.** `web` looks whether `withheldWeb` is there, and where it is not, refuses a face whose plugin declares `webUses` with that reason.

### Non-Goals

- Separate capabilities for a face: `capabilities` stays one for the plugin.
- Optional uses, without which a plugin runs with less.

## Tasks

Each group is one pull request.

**Host**

- [x] Read `webUses` in the manifest, decide on it, and approve it
  - [x] Read and check `webUses`, with a test for each refusal
  - [x] Record and show what a browser module's providers can reach, and tell its standing apart from the plugin's
  - [x] Say it in `tx marketplace list`, `add`, `install`, `remove` and `approve`, and in the detail of `tx update`
  - [x] Give `withheldWeb` in `tx.marketplaces.list()`, with its declarations and the demonstration plugin
  - [x] Test both ways a face is held back while its command runs, through the executable
  - [x] Amend the Plugin System and Updates specs and `docs/manual/plugins.md`

**Serve** (pending: until it lands, `tx web` does not read `webUses`)

- [ ] Serve a face with the modules its `webUses` names
  - [ ] Hold back the faces `withheldWeb` names in `plugins/web`, with the reason and the remedy, and refuse a face with `webUses` where the host does not give `withheldWeb`
  - [ ] Offer the modules `webUses` names, in the import map, the type declarations and the stand-ins for tests
  - [ ] Browser scenarios for a face held back and a face served
  - [ ] Amend the Web Faces spec and the manual's section on sharing components

## Open Questions

None.

## References

- Spec: [Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities), [Plugin System: Approval](../specs/plugin-system/index.md#approval), [Plugin System: Browser Modules](../specs/plugin-system/index.md#browser-modules), [Web Faces](../specs/web-faces/)
- Related changes: [0060-let-plugins-provide-capabilities](./0060-let-plugins-provide-capabilities.md), [0086-let-a-plugin-declare-a-browser-module](./0086-let-a-plugin-declare-a-browser-module.md), [0087-read-installed-marketplaces](./0087-read-installed-marketplaces.md), [0097-serve-web-faces](./0097-serve-web-faces.md)
