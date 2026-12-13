# 0050: Add the Web Target

## Summary

Build `tx` for the browser: the same shell and renderer compiled to WebAssembly, plugins isolated in dedicated workers, a static bundle servable from any path, and automated tests that run it in a real browser engine. Implements [Architecture: Web Target](../specs/architecture/index.md#web-target) and the web side of [Plugin System: Isolation](../specs/plugin-system/index.md#isolation).

**Spec:** [Architecture](../specs/architecture/)
**Status:** complete
**Depends On:** 0049

## Motivation

- The web is one of the two supported targets of 3.0.0.
- The prototype ran in Chromium with WebGPU and isolated a plugin in a worker, with known gaps: dynamic `import()` was neither blocked nor tested, there was no content security policy, only one browser was tried, the reload key was not verified in a real browser, and there were no automated web tests.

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

[Architecture: Web Target](../specs/architecture/index.md#web-target), [Platforms and Distribution](../specs/architecture/index.md#platforms-and-distribution) and [Plugin System: Isolation](../specs/plugin-system/index.md#isolation) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The worker runtime MUST implement the same runtime interface as the desktop engine from [0048](./0048-run-plugins-in-an-isolate.md), so nothing above it knows which is running.
- Each isolation gap listed in Motivation MUST be closed and covered by a browser test that probes for it from inside a plugin.
- The time bound MUST be enforced by stopping the worker; the memory bound cannot be enforced in a browser, and the documentation MUST say so.
- The bundle MUST build with the stable toolchain, MUST NOT need cross-origin isolation headers, and MUST be tested served from a path below the origin root.
- The browser tests MUST be part of the validation task and MUST run the built bundle, including the layout and key parity cases from [0049](./0049-render-the-ui-tree.md).
- A browser test MUST show, in every tested browser, that each reserved key in [Architecture: Application Shell](../specs/architecture/index.md#application-shell) reaches the application and that the browser does not act on it. A key a browser withholds MUST be rebound in the Architecture spec for every target, not worked around on the web alone.
- This change adds code that restricts what untrusted plugin code can reach in a browser. It MUST be reviewed for security before it merges.
- The page shell's HTML, CSS and JavaScript MUST be formatted, linted and checked for comments, with fixtures for their comment forms, before this change adds a file in any of them, as [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) requires.

#### Scenario: Isolation probes run in a real browser

- **GIVEN** a fixture plugin that tries every network, storage, worker, script-loading and timer facility it can name, including dynamic `import()`
- **WHEN** the browser tests run it in the built bundle
- **THEN** every probe fails and the test records which facility each probe tried

## Design

### Approach

The renderer and shell compile to WebAssembly and run single-threaded on the page. The embedded engine does not build for the browser, so each plugin runs in a dedicated worker created from the stripped source, behind a lockdown script that removes the worker's platform facilities before plugin code runs and leaves a single message channel to the host. A watchdog on the page stops a worker that does not answer within the time bound. Marketplaces are read from the deployment per [Plugin System: Web Deployments](../specs/plugin-system/index.md#web-deployments); until [0051](./0051-add-marketplaces.md) provides `export`, tests use a fixture deployment.

### Decisions

- **Decision**: Single-threaded WebAssembly on the stable toolchain.
  - **Why**: It needs no cross-origin isolation headers and no nightly compiler, so the bundle works on any static host.
  - **Alternatives considered**: A threaded build, which is faster and cannot be served from a plain static host.
- **Decision**: A worker per plugin rather than an engine compiled to WebAssembly.
  - **Why**: The browser already has an engine and a boundary; the prototype used it successfully.
  - **Alternatives considered**: Compiling the desktop engine to WebAssembly, which the engine binding does not support for this target.
- **Decision**: Drive browser tests with a browser automation tool pinned through `mise`.
  - **Why**: The prototype was verified by hand the same way.
  - **Alternatives considered**: Hand verification only, which is how the known gaps stayed open.

- **Decision**: The runtime interface is asynchronous on both targets.
  - **Why**: A worker answers through messages, so a call on the web cannot return before the worker replies. The desktop engine implements the same asynchronous interface over its synchronous one, and nothing above the interface knows which is running.
  - **Alternatives considered**: Blocking the page until the worker answers, which a browser does not allow on its main thread.
- **Decision**: A dynamic `import()` whose specifier is a string literal is resolved and fetched with the entry's modules before the worker starts, and one whose specifier is computed at run time is refused on the web.
  - **Why**: The worker has no way to fetch, so everything a plugin may import has to be in the script it is created from. A literal specifier can be checked against the rules of a static import beforehand; a computed one cannot. The desktop still resolves a computed specifier inside the marketplace when it is called.
  - **Alternatives considered**: Letting the worker ask the page for a module at run time, which reopens a channel to the deployment that the lockdown closed.
  - **How**: The distinction is made when the source is transformed, not by the value at run time. A template literal without substitutions counts as a string literal on both targets. A computed specifier is refused even when its value names a module the plugin also imports literally. On the web a plugin may not name an identifier beginning `__vite_ssr_`, which the module transform reserves, and its modules' `arguments` do not reach the host's importers.
- **Decision**: Everything the web target reads from a deployment is read as a stream and abandoned as soon as it passes its bound: a module at the module budget it has left, an asset at 8 MiB, and the marketplace index or a manifest at 1 MiB. A declared length over the bound fails at once, and one within it is not trusted.
  - **Why**: [Plugin System: Isolation](../specs/plugin-system/index.md#isolation) bounds what a plugin can make the host hold, and a body read whole before its length is checked is not bounded. The 1 MiB bound on the index and manifests is a design value; the desktop reads a manifest from its own disk.
- **Decision**: A run past the time bound is reported on the web without a source position.
  - **Why**: The page stops the worker from outside, so nothing is left to say where it was running. The desktop reports the position its engine was interrupted at.
- **Decision**: The plugin memory bound is not enforced on the web.
  - **Why**: A browser gives a page no way to cap a worker's memory. [Plugin System: Isolation](../specs/plugin-system/index.md#isolation) asks for the bound only where the target can enforce one, and [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) records that the web cannot.
- **Decision**: The worker's lockdown removes every global and every member of the global's prototype chain that is not a language intrinsic, and leaves in place only a non-writable, non-configurable data property holding a primitive.
  - **Why**: Chromium defines `TEMPORARY` and `PERSISTENT` on the worker's global as permanent number constants. They grant nothing, and refusing to start every plugin because of them would make the web target unusable.
- **Decision**: `F10` does nothing on the web, and the hint line there names only `F8` and `F9`.
  - **Why**: A page cannot close the browser tab that holds it. The key still reaches the application, and the browser does not act on it.
- **Decision**: The web target reads the layout `tx marketplace export` from [0051](./0051-add-marketplaces.md) writes: `marketplaces/_index.json` lists the marketplaces, and each `.tx/config.json` lists its plugins. Until [0052](./0052-add-the-launch-surface.md) adds the launch surface, the plugin of the marketplace whose name sorts first by code unit runs, per [Plugin System: Plugin Names](../specs/plugin-system/index.md#plugin-names), whatever order the index lists them in. Every manifest read on the way is validated by the same code and with the same message as on the desktop, and an address naming a name reserved for a command of tx is refused. Checks that need the marketplace's own files — an entry resolving to a regular file inside it — become the deployment's read of that entry, and the compatibility of a marketplace's `tx` range is left to the launch surface.

### Non-Goals

- Marketplace export ([0051](./0051-add-marketplaces.md)).
- Capabilities on the web ([0053](./0053-grant-declared-capabilities.md)).
- Publishing the bundle as a release asset ([0059](./0059-release-3-0-0.md)).
- Touch input.

## Tasks

- [x] Worker runtime and isolation
  - [x] Implement the runtime interface over a dedicated worker with the lockdown script
  - [x] Stop a worker that exceeds the time bound and report it as a plugin failure
  - [x] Close dynamic `import()`, script loading, nested workers, storage, and timers
- [x] Page shell and bundle
  - [x] Extend formatting, linting and the comment rules to HTML, CSS and the page's JavaScript
  - [x] Page shell, worker bootstrap, and address handling that names a plugin
  - [x] Production bundle build that works from a sub-path
  - [x] Report raw and compressed bundle size in CI
- [x] Browser tests
  - [x] Harness that serves the built bundle and drives a browser engine
  - [x] Rendering, keys, reload, failure screen, time bound, isolation probes
  - [x] Layout and key parity with the desktop
- [x] Reserved keys on the web
  - [x] Browser test that each reserved key reaches the application; rebind in the Architecture spec if a browser withholds one

## Open Questions

- [x] Can a content security policy restrict plugin workers without also blocking the `fetch` capability, which must reach origins unknown when the bundle is built? Tracked in [Plugin System: Open Questions](../specs/plugin-system/index.md#open-questions).
  - **Decision (2026-12-13)**: The page ships a strict policy in a `meta` element: `default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; connect-src *; base-uri 'none'; form-action 'none'; object-src 'none'`. Plugin workers inherit it, so plugin code cannot evaluate a string as code or load a script from anywhere. `connect-src` stays open so the `fetch` capability can reach origins unknown when the bundle is built; plugin code cannot use it because the lockdown removes every network facility from the worker. Whether a policy can close the network to plugin code while the `fetch` capability stays open remains an open question in the Plugin System spec.
- [x] Which browsers are tested? The prototype ran only in Chromium with WebGPU; the spec also names WebGL 2.
  - **Decision (2026-12-13)**: Headless Chromium, pinned through `mise`, runs every browser test twice: once with WebGPU, and once with WebGPU removed from the page before it loads, which forces WebGL 2. Each run checks from the renderer's own log that the backend it meant to test is the one drawing.
- [x] Is there a bundle size budget? The prototype measured about 17.5 MB raw and 3.4 MB compressed without size optimisation.
  - **Decision (2026-12-13)**: The bundle is built for size, and validation fails only when its compressed size grows more than 10% over the baseline recorded in `web/size.json`, a ratchet that is re-recorded when the bundle deliberately grows or shrinks. The first baseline is 4,707,787 bytes compressed, 11,633,903 bytes raw.
- [x] Which formatter and linter cover the page shell's HTML? If none meets [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments), the page is produced by the build and classified as generated.
  - **Decision (2026-12-13)**: No HTML linter is used. The build writes `index.html` from code in the `tx-bundle` crate, so the page exists only in the built bundle and the repository holds no HTML file. The page's stylesheet and script are formatted, linted and checked for comments with the TypeScript sources.

## References

- Spec: [Architecture](../specs/architecture/)
- Related changes: [0049-render-the-ui-tree](./0049-render-the-ui-tree.md)
