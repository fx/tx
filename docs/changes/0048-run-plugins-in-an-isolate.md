# 0048: Run Plugins in an Isolate

## Summary

Load a plugin from TypeScript source and run it in its own bounded isolate on the desktop: type stripping, module loading confined to the marketplace, the `tx` object, registration of a screen or command, time and memory bounds, and structured failures. Implements [Plugin System: Plugin Model](../specs/plugin-system/index.md#plugin-model), [Plugin API](../specs/plugin-system/index.md#plugin-api) and [Isolation](../specs/plugin-system/index.md#isolation).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0047

## Motivation

- Everything else depends on a plugin being unable to reach anything the host did not hand it. That starts with how a plugin is loaded and run.
- The prototype proved type stripping, a bounded isolate, and failure containment for a single-file plugin. It did not load more than one file, did not test the memory bound, and exposed its API under a different name.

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

[Plugin System: Plugin Model](../specs/plugin-system/index.md#plugin-model), [Plugin API](../specs/plugin-system/index.md#plugin-api) and [Isolation](../specs/plugin-system/index.md#isolation) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The plugin runtime MUST sit behind one interface that the desktop engine implements here and the web worker implements in [0050](./0050-add-the-web-target.md), so every later change is written once.
- Module loading across files was not prototyped and MUST be built and tested here, including refusal of bare names, absolute paths, URLs, and paths that leave the marketplace through a symbolic link.
- Every capability member of `tx` MUST exist and refuse in this change; [0053](./0053-grant-declared-capabilities.md) makes them work, and [0060](./0060-let-plugins-provide-capabilities.md) adds `tx.provide` and `tx.use`.
- The published declarations MUST live in the repository as one file, be type-checked by the validation task together with a fixture plugin, and be checked against the running host: a member declared and missing at run time, or present and undeclared, MUST fail a test.
- A failure MUST carry positions in the plugin's original source, not in the stripped output.
- The memory bound MUST have a test; the prototype set it and never exercised it.
- The formatter, the linter and the comment check MUST cover TypeScript and JavaScript before this change adds a file in either, as [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) requires. The declarations file, the fixture plugin and every plugin added later carry no comments, documentation comments included.
- Every form TypeScript offers for an exception inside a file is a comment, so none is available: an exception MUST be an entry in the linter's configuration that names one rule and one file, with its reason.
- A test that a misuse of the plugin API fails to type-check MUST be a rejected fixture, as [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) defines one: the validation task compiles it apart from the source and fails unless the named diagnostic is reported. It MUST NOT be a `@ts-expect-error` comment.

#### Scenario: Declarations and host agree

- **GIVEN** the declarations file and the `tx` object the host builds
- **WHEN** the parity test runs
- **THEN** every declared member exists on the object with the declared kind, and the object has no member the declarations omit

## Design

### Approach

`tx-plugin` owns: stripping types from each module, resolving and loading modules from inside the marketplace root, creating one isolate per plugin, installing the `tx` object, recording what the entry registered, and running calls into the plugin under the time bound. The prototype's approach carries over: a small prelude installed before plugin code holds plugin state in a closure rather than on globals, and the host talks to the plugin through values, never through shared objects.

### Decisions

- **Decision**: Use an embedded JavaScript engine with no platform APIs on the desktop, and strip types with a Rust-native TypeScript transformer.
  - **Why**: The prototype used this pair; the engine starts with nothing to remove, and the transformer needs no Node.js.
  - **Alternatives considered**: Embedding a full browser engine, which is far larger and brings ambient APIs that must then be removed.
- **Decision**: Enable enum evaluation in the transformer explicitly.
  - **Why**: The prototype crashed on `enum` without it.
  - **Alternatives considered**: Forbidding enums, which breaks ordinary TypeScript.
- **Decision**: One isolate per plugin, never shared.
  - **Why**: It is what makes one plugin unable to read another.
  - **Alternatives considered**: One engine with several contexts, which is cheaper and shares a heap limit and an interrupt.
- **Decision**: Arm one time bound for each operation the host performs in a plugin — starting it, or one call — and keep it armed until the host has finished reading what the plugin returned or threw.
  - **Why**: Reading a thrown value or a result can run plugin code, through a getter, a proxy or `toJSON`, and that code must be stopped like any other.
  - **Alternatives considered**: A bound per evaluation step, which leaves the host unbounded while it describes an exception and lets one operation take several bounds.
- **Decision**: Load only regular files, opened without blocking, and bound a module's source to a sixteenth of the memory bound (4 MiB at the initial 64 MiB) and a plugin's sources together to the memory bound.
  - **Why**: The host reads and strips a module before the engine's memory limit applies, so an unbounded read, or a read from a pipe that never ends, would let a plugin exhaust or block the host.
  - **Alternatives considered**: A fixed size limit, which would not follow a host's choice of memory bound.
- **Decision**: Accept, for this change, that deeply nested plugin source can overflow the native stack inside the TypeScript transformer while types are stripped, and so abort the host process. A panic in the transformer is contained and reported as a load failure of the module, but a stack overflow cannot be caught. Measured on oxc 0.162: on a 2 MiB thread in a debug build, 1 000 nested parentheses, array brackets or `Array<…>` type arguments, or 10 000 nested blocks, overflow; on a dedicated 256 MiB stack in a release build, 100 000 nested parentheses pass and 1 000 000 (a 2 MB module, inside the module size bound) overflow. The maintainer accepted this risk for this change on 2026-12-12.
  - **Why**: The transformer has no recursion limit, nesting without brackets (long operator, conditional, arrow and assignment chains) recurses as deeply, and every remedy changes how the host is built.
  - **Alternatives considered**, left for a later change: stripping on a dedicated thread with a large stack, which only raises the threshold; stripping in a child process, so that an overflow ends only that process; and a depth-limited pre-parser of our own in front of the transformer.
- **Decision**: Format and lint TypeScript with Biome, pinned through `mise`, configured from the strictest rule set it publishes with every finding an error, and compile with the strictness options beyond `strict` switched on.
  - **Why**: It is one binary that needs no Node.js toolchain, formats and lints in one pass, and is licensed MIT or Apache-2.0. Its suppression comments are rejected by the text check from [0047](./0047-bootstrap-the-v3-host.md).
  - **Alternatives considered**: typescript-eslint's strict type-checked set, which has more rules that use type information and needs a Node.js toolchain; it is the fallback if reviews keep finding what Biome cannot express.

### Non-Goals

- Drawing anything ([0049](./0049-render-the-ui-tree.md)).
- The web runtime ([0050](./0050-add-the-web-target.md)).
- Working capabilities and approval ([0053](./0053-grant-declared-capabilities.md)).
- Headless commands beyond recording that one was registered ([0052](./0052-add-the-launch-surface.md)).

## Tasks

- [x] Type stripping and module loading
  - [x] Strip types per module, keeping constructs with runtime meaning
  - [x] Resolve relative imports inside the marketplace root after symbolic links are resolved; refuse everything else by specifier
  - [x] Report syntax errors with file and position
- [x] Isolate, `tx` object, and registration
  - [x] Create one isolate per plugin and install the `tx` object with `version`, `mount`, `command`, and refusing capability members
  - [x] Fail a plugin that registers nothing, or registers a screen or a command twice
- [x] Bounds and failures
  - [x] Interrupt a synchronous run that exceeds the time bound
  - [x] Enforce and test the memory bound
  - [x] Report failures with message, original file, and position
- [x] Declarations
  - [x] Add the declarations file and a fixture plugin, type-checked in strict mode by the validation task
  - [x] Add the declarations-to-host parity test
- [x] TypeScript lint and comment gates, before the first TypeScript file
  - [x] Extend the comment rules and fixtures under `lint/` to TypeScript and JavaScript
  - [x] Add the formatter and linter with every finding an error, and the compiler strictness options beyond `strict`
  - [x] Add the text check's fixtures for the linter's and the compiler's suppression directives
  - [x] Add the negative type fixtures, classified as rejected fixtures and compiled apart from the source

## Open Questions

- [x] How are positions mapped back to the original source: source maps from the transformer, or stripping that preserves positions?
  - Resolved 2026-12-12: source maps from the transformer. The code generator emits a source map for each stripped module, and a failure's position is looked up through it into the plugin's original source.
- [x] Is a dynamic `import()` resolved by the same rules as a static one, or refused outright? The spec requires only that it cannot leave the marketplace.
  - Resolved 2026-12-12: by the same rules. A dynamic `import()` goes through the same resolver and loader as a static import, so it reaches only files of the plugin's own marketplace by a relative path, and anything else is refused by its specifier.

## References

- Spec: [Plugin System](../specs/plugin-system/)
- Related changes: [0047-bootstrap-the-v3-host](./0047-bootstrap-the-v3-host.md)
