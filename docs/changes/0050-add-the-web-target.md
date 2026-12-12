# 0050: Add the Web Target

## Summary

Build `tx` for the browser: the same shell and renderer compiled to WebAssembly, plugins isolated in dedicated workers, a static bundle servable from any path, and automated tests that run it in a real browser engine. Implements [Architecture: Web Target](../specs/architecture/index.md#web-target) and the web side of [Plugin System: Isolation](../specs/plugin-system/index.md#isolation).

**Spec:** [Architecture](../specs/architecture/)
**Status:** draft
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
- **Decision**: Drive browser tests with a permissively licensed browser automation tool pinned through `mise`.
  - **Why**: The prototype was verified by hand the same way.
  - **Alternatives considered**: Hand verification only, which is how the known gaps stayed open.

### Non-Goals

- Marketplace export ([0051](./0051-add-marketplaces.md)).
- Capabilities on the web ([0053](./0053-grant-declared-capabilities.md)).
- Publishing the bundle as a release asset ([0059](./0059-release-3-0-0.md)).
- Touch input.

## Tasks

- [ ] Worker runtime and isolation
  - [ ] Implement the runtime interface over a dedicated worker with the lockdown script
  - [ ] Stop a worker that exceeds the time bound and report it as a plugin failure
  - [ ] Close dynamic `import()`, script loading, nested workers, storage, and timers
- [ ] Page shell and bundle
  - [ ] Extend formatting, linting and the comment rules to HTML, CSS and the page's JavaScript
  - [ ] Page shell, worker bootstrap, and address handling that names a plugin
  - [ ] Production bundle build that works from a sub-path
  - [ ] Report raw and compressed bundle size in CI
- [ ] Browser tests
  - [ ] Harness that serves the built bundle and drives a browser engine
  - [ ] Rendering, keys, reload, failure screen, time bound, isolation probes
  - [ ] Layout and key parity with the desktop
- [ ] Reserved keys on the web
  - [ ] Browser test that each reserved key reaches the application; rebind in the Architecture spec if a browser withholds one

## Open Questions

- [ ] Can a content security policy restrict plugin workers without also blocking the `fetch` capability, which must reach origins unknown when the bundle is built? Tracked in [Plugin System: Open Questions](../specs/plugin-system/index.md#open-questions).
- [ ] Which browsers are tested? The prototype ran only in Chromium with WebGPU; the spec also names WebGL 2.
- [ ] Is there a bundle size budget? The prototype measured about 17.5 MB raw and 3.4 MB compressed without size optimisation.
- [ ] Which formatter and linter cover the page shell's HTML? If none meets [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments), the page is produced by the build and classified as generated.

## References

- Spec: [Architecture](../specs/architecture/)
- Related changes: [0049-render-the-ui-tree](./0049-render-the-ui-tree.md)
