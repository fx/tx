# 0047: Bootstrap the v3 Host

## Summary

Stand up the Rust host that `tx` 3 is built in: the workspace, a window that draws a grid of monospace cells in the bundled font, the pinned toolchain, the lint and no-comment gates, and the validation task and CI job that every later change is gated by. Implements the foundations of the [Architecture](../specs/architecture/) spec.

**Spec:** [Architecture](../specs/architecture/)
**Status:** complete
**Depends On:** —

## Motivation

- The specs describe a Rust host and a TypeScript plugin API. None of it exists in the repository yet.
- The quality gates in [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions) must exist before any later change can be held to them.
- A prototype outside this repository already proved the renderer, the cell grid, and the bundled font on Linux. Starting from it is cheaper than starting from nothing.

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

[Architecture: Product Shape](../specs/architecture/index.md#product-shape), [Platforms and Distribution](../specs/architecture/index.md#platforms-and-distribution), [Development Conventions](../specs/architecture/index.md#development-conventions), [Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Continuous Integration](../specs/architecture/index.md#continuous-integration) own the behavior this change begins to implement. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Work for 3.0.0 MUST land on a long-lived `v3` branch. CI MUST run for pull requests that target it and for pushes to it, release tooling MUST NOT release from it, and the default branch MUST keep building and releasing unchanged until `v3` is merged into it. No change document does that: the maintainer merges `v3` by hand once the work is complete.
- The UI framework MUST be depended on by the renderer and shell crates only, and the validation task MUST fail when any other crate depends on it.
- The validation task MUST be one `mise` task that runs formatting, linting, the comment check, the suppression check, the file classification check, the project rules with their fixtures, tests, coverage thresholds, and the dependency licence and advisory check. The TypeScript and web steps are added by [0048](./0048-run-plugins-in-an-isolate.md) and [0050](./0050-add-the-web-target.md) to the same task.
- The coverage configuration MUST list every excluded path with its reason, and MUST start with only the renderer and shell crates excluded.
- The CI workflow MUST keep the required job name `CI` and the documentation-only skip the current workflow has.
- The window MUST draw with the bundled font in regular and bold, and the font's licence MUST ship beside it.
- The lint configuration, the comment check, the suppression check, the file classification and the project rule set MUST be merged in the first pull request of this change that adds a source file, and that pull request MUST pass them.
- The comment check added here MUST cover Rust, including documentation comments and the `doc` attribute. [0048](./0048-run-plugins-in-an-isolate.md) extends it to TypeScript and JavaScript and [0050](./0050-add-the-web-target.md) to the page shell, each before it adds a file in that language. The list of permitted directives MUST start empty.
- Every suppression directive that a tool in the validation task reads from a comment MUST also be rejected as text anywhere in a source file, by a check separate from the comment rule. The rule engine honours its own suppression comment, so the comment rule alone can be switched off from inside a file. Rust attributes are not this check's business: the lint table rejects `#[allow]` and leaves `#[expect]` with a reason as the exception form.
- The lint table does not limit where an `#[expect]` sits, so a project rule MUST reject one that is written as an inner attribute or that sits on anything containing another item. That rule is the requirement; a module, a trait, an `impl` block and a function with an item nested in it are instances of it. Fixtures MUST show the rule rejecting each of those placements, and the lint table rejecting an `#[allow]` wrapped in `cfg_attr`.
- Fixtures that a check must reject MUST live under `lint/` beside the rule they test and MUST be classified as rejected fixtures, so that they are read by that rule's test and by nothing else.
- The files on `v3` when this change starts are awaiting removal by [0059](./0059-release-3-0-0.md) and are outside these checks until then. They MUST be excluded as a list of file names taken from the branch at that point, never as a directory pattern, so that a file added afterwards is always checked. A file MUST NOT be added to the list unless it arrives by merging the default branch.
- `AGENTS.md` and `REVIEW.md` on `v3` MUST state the rules of [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) in this change, ahead of their rewrite in [0059](./0059-release-3-0-0.md): source carries no comments; an exception takes only the form that section allows and is named in the pull request description; a review finding that a rule can express is closed by adding the rule and the fix for every instance; a reviewer names the rule when it reports such a finding and never asks for a comment.

#### Scenario: The renderer boundary is enforced

- **GIVEN** a crate other than the renderer or shell that adds a dependency on the UI framework
- **WHEN** the validation task runs
- **THEN** it fails and names the crate

#### Scenario: The rule engine's own suppression does not hide a comment

- **GIVEN** a Rust file with a comment on a line that ends in the rule engine's suppression directive
- **WHEN** the validation task runs
- **THEN** it fails and names the directive

#### Scenario: A new file under an old directory is checked

- **GIVEN** a pull request that adds a file with a comment beside files that are excluded as awaiting removal
- **WHEN** the validation task runs
- **THEN** it fails on the new file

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
- **Decision**: Lint Rust from one workspace lint table that every crate inherits, denying compiler warnings, `unsafe_code`, Clippy's default and `pedantic` groups, and a named set of `restriction` lints that includes `allow_attributes` and `allow_attributes_without_reason`.
  - **Why**: `pedantic` is the strictest group Clippy publishes for general use; `restriction` is published as a menu to pick from. The two attribute lints leave `#[expect(..., reason = "...")]` as the only way to make an exception: it sits on one item, carries its reason, and is itself reported once the lint stops firing.
  - **Alternatives considered**: Clippy's defaults, which leaves the stricter rules to be introduced later against existing code; `#[allow]`, which never reports that it has gone stale.
- **Decision**: Leave out the lints that demand a comment, with that reason recorded beside them: `missing_docs`, `clippy::missing_errors_doc`, `clippy::missing_panics_doc`, `clippy::missing_safety_doc` and `clippy::undocumented_unsafe_blocks`. The configuration is the authoritative list.
  - **Why**: They contradict the comment ban, and two of them are in `pedantic`, where they would reject every public function that returns a `Result` or can panic.
  - **Alternatives considered**: Keeping them and permitting documentation comments, which reopens the question of which prose is allowed.
- **Decision**: Enforce the comment ban and the project rules with ast-grep, pinned through `mise`, with rules and fixtures in one `lint/` directory.
  - **Why**: It matches syntax-tree nodes, so a string is never taken for a comment; one tool covers Rust, TypeScript, JavaScript, HTML and CSS; a rule is a few lines of configuration with its own test command, which keeps turning a review finding into a rule cheap; and it is MIT licensed. Tried against version 0.51.3: the `line_comment` and `block_comment` kinds reported all six Rust comment forms, an `attribute` rule reported `#[doc = "..."]`, the `comment` kind reported every TypeScript form, and none reported comment markers inside a string or a template literal.
  - **Alternatives considered**: Custom Clippy lints, which need a nightly toolchain and cover only Rust; a text search, which cannot tell a comment from a string; rules written as plugins of the TypeScript linter, whose findings a comment can suppress.
- **Decision**: Reject suppression directives written as comments with a text search, separate from the rule engine.
  - **Why**: In the same trial a comment on a line ending in `ast-grep-ignore` was not reported. A directive is a fixed token, so a text search for it misses nothing, and rejecting the token inside a string as well costs nothing.
  - **Alternatives considered**: Relying on the comment rule alone.
- **Decision**: Write no shell scripts: build and check steps are `mise` tasks or Rust.
  - **Why**: A language may hold source only once it is formatted, linted and checked for comments, and the usual shell linter is licensed GPL-3.0, which the dependency rule sends to the maintainer for acceptance first.
  - **Alternatives considered**: Adding a shell linter now, for scripts that do not exist.

### Non-Goals

- Plugins, the plugin API, and type stripping ([0048](./0048-run-plugins-in-an-isolate.md)).
- Drawing a plugin's description ([0049](./0049-render-the-ui-tree.md)).
- The web target ([0050](./0050-add-the-web-target.md)).
- The release pipeline ([0059](./0059-release-3-0-0.md)).

## Tasks

- [x] Branch
  - [x] Create the `v3` branch from the default branch and run CI on it
  - [x] Confirm release tooling ignores it
- [x] Lint and comment gates, in the first pull request that adds source
  - [x] Add the workspace lint table and the check that fails a crate that does not inherit it
  - [x] Pin the rule engine in `mise`; add the Rust comment rules and the `doc` attribute rule under `lint/`, with a fixture for each comment form and one with comment markers inside strings
  - [x] Add the text check for suppression directives written as comments, with a fixture for each tool's directive
  - [x] Add the project rule that rejects an `#[expect]` as an inner attribute or on anything that contains another item, with a fixture for a module, a trait, an `impl` block and a function with a nested item, and one for `#[allow]` inside `cfg_attr`
  - [x] Add the file classification and the list of files excluded until [0059](./0059-release-3-0-0.md) removes them
  - [x] State the rules in `AGENTS.md` and `REVIEW.md`
- [x] Workspace and toolchain
  - [x] Create the Cargo workspace and the crates above, with `tx-render` the only crate depending on the UI framework
  - [x] Pin Rust, the TypeScript compiler, and every build tool in `mise.toml`
  - [x] Add the bundled font and its licence under `assets/`
- [x] Window and cell grid
  - [x] Open a window, draw a sample grid in regular and bold, and quit on the quit key
  - [x] Report a window that cannot open on standard error and exit 1
  - [x] Unit-test cell metrics and the quit path that does not need a display
- [x] Quality gates
  - [x] Add the formatter, tests, and coverage thresholds with the exclusion list
  - [x] Add the dependency licence and advisory check with an explicit allow list
  - [x] Add the check that only the renderer and shell depend on the UI framework
  - [x] Expose all of it as one `mise` task
- [x] CI
  - [x] Add a workflow that runs the validation task with tools and dependencies installed from the committed pins and lockfiles
  - [x] Keep the required `CI` job name, `workflow_dispatch`, and the fail-safe documentation-only skip

## Open Questions

- [x] Is 100% line and function coverage for everything outside the renderer and shell the intended bar?
  - Resolved 2026-12-12: yes, as [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions) states. The coverage configuration starts with only `tx-render` excluded.
- [x] Which Clippy `restriction` lints join the starting set beyond the two attribute lints? Candidates are `unwrap_used`, `dbg_macro`, `todo` and `unimplemented`.
  - Resolved 2026-12-12: all four join `allow_attributes` and `allow_attributes_without_reason`.

## References

- Spec: [Architecture](../specs/architecture/)
- [GPUI](https://gpui.rs/)
- [mise](https://mise.jdx.dev/)
