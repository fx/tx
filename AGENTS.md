## Task Tracking

**You MUST load the `/project-management` skill before creating, modifying, or completing any task.** It owns all task-tracking rules and knows where tasks belong. Do not manage tasks without it.

## Code Review Rules

Read `REVIEW.md` at the repository root and apply it in full as the review rules for this repo. It is the canonical review-conventions file.

## Linting and Comments

These rules come from [Architecture: Linting and Comments](docs/specs/architecture/index.md#linting-and-comments). They bind every source file of tx 3 — everything `lint/files.toml` classifies as source — in product code, tests, fixtures, build steps and tooling alike. The tx 2 files that `lint/files.toml` lists as excluded are outside them until [0059](docs/changes/0059-release-3-0-0.md) removes them.

- Source carries no comments: no line, block or documentation comment, and no `doc` attribute. What a name, a type or a test cannot say belongs in a spec, a change document or the manual.
- Every diagnostic of the compiler, the formatter and the linter fails validation, and none is suppressed by a comment or switched off by an attribute such as `#[allow]`, `#[warn]`, `#[rustfmt::skip]` or `coverage(off)`. The only exception is `#[expect(<lint>, reason = "<why>")]`, written as an outer attribute on one item that contains no other item and no statement-position macro. A pull request that adds an exception, removes a rule or lowers its level says so in its description, with the reason.
- A review finding that a lint rule can express is closed by adding or tightening that rule — an existing compiler or Clippy lint where one fits, otherwise a project rule under `lint/` with a fixture it rejects and one it accepts — and by fixing every instance the rule then reports. When no rule can express it, the reply to the finding says so.
- Every file is classified in `lint/files.toml`; a file that is not fails validation. Write no shell scripts: build and check steps are `mise` tasks or Rust.
- Run `mise run check` before pushing. CI runs the same task.

## Plugins

Follow the [plugin guide](docs/manual/plugins.md). Place bundled plugins under `plugins/<name>/` and compose ordered defaults only in root `cli.ts`; keep `src/` feature-neutral and keep plugin module graphs out of private `src/` implementation. Import `@fx/tx/plugin` and every published capability contract (`@fx/tx/config`, `@fx/tx/dialogs`, `@fx/tx/theme`, `@fx/tx/theme-override`, `@fx/tx/grid`) type-only — a published specifier is also the only way one bundled plugin may name another's vocabulary — add Bun tests for observable behavior, preserve required coverage, and run `bun run check`.
