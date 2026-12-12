# 0047: Bootstrap the v3 Host

## Summary

Stand up the Rust host that `tx` 3 is built in: the workspace, a window that draws a grid of monospace cells in the bundled font, the pinned toolchain, and the validation task and CI job that every later change is gated by. Implements the foundations of the [Architecture](../specs/architecture/) spec.

**Spec:** [Architecture](../specs/architecture/)
**Status:** draft
**Depends On:** —

## Motivation

- The specs describe a Rust host and a TypeScript plugin API. None of it exists in the repository yet.
- The quality gates in [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions) must exist before any later change can be held to them.
- A prototype outside this repository already proved the renderer, the cell grid, and the bundled font on Linux. Starting from it is cheaper than starting from nothing.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Rust MUST pass the formatter and the linter with warnings treated as errors; the plugin API declarations and every shipped plugin MUST pass the TypeScript compiler in strict mode.
- Committed tests MUST NOT be ignored or focused without a documented reason.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[Architecture: Product Shape](../specs/architecture/index.md#product-shape), [Platforms and Distribution](../specs/architecture/index.md#platforms-and-distribution), [Development Conventions](../specs/architecture/index.md#development-conventions) and [Continuous Integration](../specs/architecture/index.md#continuous-integration) own the behavior this change begins to implement. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- This work MUST land where it cannot break what is released: the default branch MUST keep building and releasing unchanged until [0059](./0059-release-3-0-0.md) replaces what is on it. See Open Questions for where that is.
- The UI framework MUST be depended on by the renderer and shell crates only, and the validation task MUST fail when any other crate depends on it.
- The validation task MUST be one `mise` task that runs formatting, linting, tests, coverage thresholds, and the dependency licence and advisory check. The TypeScript and web steps are added by [0048](./0048-run-plugins-in-an-isolate.md) and [0050](./0050-add-the-web-target.md) to the same task.
- The coverage configuration MUST list every excluded path with its reason, and MUST start with only the renderer and shell crates excluded.
- The CI workflow MUST keep the required job name `CI` and the documentation-only skip the current workflow has.
- The window MUST draw with the bundled font in regular and bold, and the font's licence MUST ship beside it.

#### Scenario: The renderer boundary is enforced

- **GIVEN** a crate other than the renderer or shell that adds a dependency on the UI framework
- **WHEN** the validation task runs
- **THEN** it fails and names the crate

## Design

### Approach

Import the prototype's host as the starting point and split it into a workspace along the components in [Architecture: Design](../specs/architecture/index.md#components):

```text
crates/tx-ui        description types, validation, layout        (no UI framework)
crates/tx-plugin    type stripping, isolate, plugin API          (no UI framework)
crates/tx-market    manifests, marketplaces, approvals           (no UI framework)
crates/tx-update    update driver and items                      (no UI framework)
crates/tx-cli       argument resolution, host commands, `tx` binary
crates/tx-render    renderer and shell                           (the only UI framework users)
```

This change creates the workspace, `tx-render` with a window that draws a sample grid and quits on the quit key, and empty homes for the rest. Tools are pinned in `mise.toml` starting from the prototype's pins.

### Decisions

- **Decision**: Start from the prototype rather than from an empty workspace.
  - **Why**: It already renders, takes keys, and loads the font on Linux; the work is splitting and testing it.
  - **Alternatives considered**: A clean-room rewrite, which repeats solved problems.
- **Decision**: Pin the UI framework to an exact version.
  - **Why**: It is pre-1.0 and its API moves between releases.
  - **Alternatives considered**: A caret range, which would let a routine dependency update break rendering.
- **Decision**: Measure coverage with an LLVM-based coverage tool and check licences and advisories with a dependency auditing tool, both pinned through `mise`.
  - **Why**: They are the standard tools for a Rust workspace and both are permissively licensed.
  - **Alternatives considered**: No coverage gate, which leaves the coverage rule unenforced.

### Non-Goals

- Plugins, the plugin API, and type stripping ([0048](./0048-run-plugins-in-an-isolate.md)).
- Drawing a plugin's description ([0049](./0049-render-the-ui-tree.md)).
- The web target ([0050](./0050-add-the-web-target.md)).
- The release pipeline ([0059](./0059-release-3-0-0.md)).

## Tasks

- [ ] Workspace and toolchain
  - [ ] Create the Cargo workspace and the crates above, with `tx-render` the only crate depending on the UI framework
  - [ ] Pin Rust, the TypeScript compiler, and every build tool in `mise.toml`
  - [ ] Add the bundled font and its licence under `assets/`
- [ ] Window and cell grid
  - [ ] Open a window, draw a sample grid in regular and bold, and quit on the quit key
  - [ ] Report a window that cannot open on standard error and exit 1
  - [ ] Unit-test cell metrics and the quit path that does not need a display
- [ ] Quality gates
  - [ ] Add formatter, linter with warnings as errors, tests, and coverage thresholds with the exclusion list
  - [ ] Add the dependency licence and advisory check with an explicit allow list
  - [ ] Add the check that only the renderer and shell depend on the UI framework
  - [ ] Expose all of it as one `mise` task
- [ ] CI
  - [ ] Add a workflow that runs the validation task with tools and dependencies installed from the committed pins and lockfiles
  - [ ] Keep the required `CI` job name, `workflow_dispatch`, and the fail-safe documentation-only skip

## Open Questions

- [ ] Where does this work land until 3.0.0? Recommended: a long-lived `v3` branch that CI also runs on, with the default branch continuing to release fixes, merged by [0059](./0059-release-3-0-0.md). The alternative, landing on the default branch, makes every merged `feat` a release candidate containing unfinished work.
- [ ] Is 100% line and function coverage for everything outside the renderer and shell the intended bar?

## References

- Spec: [Architecture](../specs/architecture/)
- [GPUI](https://gpui.rs/)
- [mise](https://mise.jdx.dev/)
