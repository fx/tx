## Task Tracking

**You MUST load the `/project-management` skill before creating, modifying, or completing any task.** It owns all task-tracking rules and knows where tasks belong. Do not manage tasks without it.

## Code Review Rules

Read `REVIEW.md` at the repository root and apply it in full as the review rules for this repo. It is the canonical review-conventions file.

## Layout

`tx` is a Rust host that runs TypeScript plugins as a desktop window, a command line, and a web page. [Architecture](docs/specs/architecture/index.md) owns the design; the other specs under `docs/specs/` own their parts, and `docs/changes/` holds the change documents.

- `crates/` — the host. `tx-cli` is the executable and command line; `tx-plugin` the isolate and plugin API; `tx-ui` the screen description, layout, dialogs, grids and sessions; `tx-market` marketplaces, manifests, capabilities and approval; `tx-update` `tx update`; `tx-json` shared JSON handling; `tx-control` the driver that runs the application without a window, with its protocol, socket and client; `tx-render` the renderer and shell, the only crate that uses the UI framework; `tx-web` the web target. Tools: `tx-bundle` assembles and measures the web bundle, and writes and checks the vendored React files, `tx-browser` drives it, and the pages of a running `tx web`, in headless Chromium, `tx-loopback` serves the tests and the harness over `https` on loopback, `tx-release` builds and checks release assets, `tx-site` builds the description site.
- `plugins/api/tx.d.ts` — the plugin API declarations; `plugins/demo` — the demonstration marketplace, which exercises every node and capability. The repository is itself the standard marketplace: `.tx/config.json` is its manifest, `plugins/launcher` its launcher, `plugins/web` the plugin `web`, whose command serves plugins' browser modules as web pages, and `plugins/notes` the example for authors, a small server with a face. `plugins/web/shell` runs in those pages, and `plugins/web/types/face.d.ts` declares what it gives them, the module `tx:web` and the global `tx`. It also holds React as npm publishes it, with its type declarations: `mise run vendor:react` writes those files from `plugins/web/react/vendor.json`, and nobody edits them by hand.
- `web/` — the page shell and worker bootstrap; `assets/` — the bundled font; `site/` — the description site's text and stylesheet; `lint/` — file classification, lint configuration, and project rules with their fixtures.

Run the demonstration plugin with `mise run demo:desktop` (the window) or `mise run demo:web` (the web bundle on a local address).

## Linting and Comments

These rules come from [Architecture: Linting and Comments](docs/specs/architecture/index.md#linting-and-comments). They bind every source file — everything `lint/files.toml` classifies as source — in product code, tests, fixtures, build steps and tooling alike. No file is excluded as awaiting removal.

- Source carries no comments: no line, block or documentation comment, and no `doc` attribute. What a name, a type or a test cannot say belongs in a spec, a change document or the manual. The one permitted directive is `#!/usr/bin/env bash` as the whole first line of a Bash file.
- Every diagnostic of the compiler, the formatter and the linter fails validation, and none is suppressed by a comment or switched off by an attribute such as `#[allow]`, `#[warn]`, `#[rustfmt::skip]` or `coverage(off)`. The only exception is `#[expect(<lint>, reason = "<why>")]`, written as an outer attribute on one item that contains no other item and no statement-position macro. A pull request that adds an exception, removes a rule or lowers its level says so in its description, with the reason.
- A review finding that a lint rule can express is closed by adding or tightening that rule — an existing compiler or Clippy lint where one fits, otherwise a project rule under `lint/` with a fixture it rejects and one it accepts — and by fixing every instance the rule then reports. When no rule can express it, the reply to the finding says so.
- Every file is classified in `lint/files.toml`; a file that is not fails validation. Write no shell scripts: build and check steps are `mise` tasks or Rust. The one exception is `script/linux`, which installs the Linux system packages the build needs before any toolchain exists, as Zed's does.
- Run `mise run check` before pushing. CI runs the same task.

## Testing

- New observable behaviour has automated tests; behaviour that differs between the desktop and the web is tested on both. Line and function coverage stay at 100% outside the crates `mise.toml` excludes with a reason.
- Test a capability's refusal paths, not only its grant: undeclared, unapproved, and unavailable on the target.
- Committed tests are never focused, skipped, or ignored without a reason the test tool records.

## Host Rules

- Only `tx-render` depends on the UI framework; `mise run check:crates` enforces it.
- No code path builds a shell command string. A program is run with its arguments as separate values, never through a shell.
- The plugin API declarations and the host change together: a declaration the host does not implement, or a host behaviour the declarations omit, is a defect.

## Pull Requests

- A change with significant work for more than one platform is split into pull requests by platform, so each platform's specifics stay isolated and each pull request stays small. Today's platforms are the desktop and the web: the desktop is `tx-cli`, the window, the command line and the embedded engine; the web is `tx-web`, `tx-bundle`, `tx-browser`, `web/` and the worker.
- Significant means platform-specific behaviour or code. The small mechanical edits that keep another target building and its tests passing are not significant and ride with the pull request that needs them.
- Shared work — specs and the crates more than one target uses, such as `tx-ui` and `tx-render` — lands first, on its own or with the first platform's pull request; then one pull request follows per platform.
- A change document that plans such work names the split in its tasks, one group of tasks per pull request.
- Every pull request of a split passes `mise run check` on its own.
- The declarations and the host still change together across a split: the declarations land with the first platform's pull request, and each target whose pull request has not landed is marked pending in the change document's tasks and refuses a new capability as unavailable on the target. That allowance ends when the change document's last pull request lands; after it, a declaration a target does not implement is a defect.

## Plugins

Follow the [plugin guide](docs/manual/plugins.md). Plugins in this repository are written against `plugins/api/tx.d.ts` and type-checked by `mise run check:types`; they import only files of their own marketplace by relative path, and a plugin uses another only through `provides` and `uses`.
