# 0096: Vendor React

## Summary

Carry React in the standard marketplace as ES modules a browser loads directly, each holding npm's file unchanged, and its type declarations in one file generated from npm's, with a record that an offline check compares them to. Implements [Web Faces: React](../specs/web-faces/index.md#react).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0095

## Motivation

- `tx.marketplaces.module` compiles JSX to calls into `react/jsx-runtime` ([0087](./0087-read-installed-marketplaces.md)), and nothing in the repository provides that module.
- npm publishes React as CommonJS, which a browser cannot import.
- Two modules in one page that each bring a React of their own cannot share hooks or context, so a page needs one copy for all of them.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. A browser test through `tx-browser` MUST import the four modules, compare the names each exports with the record, and render a component that uses a hook.
- The offline check MUST be tested with a changed byte inside a file, a changed prelude or epilogue, a missing file, a file the record does not name, and a changed declaration, each failing with the file's name.
- The declarations MUST pass the TypeScript compiler with `skipLibCheck` off.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The modules, their record and the declarations MUST be as [Web Faces: React](../specs/web-faces/index.md#react) states.
- [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions) has a known critical advisory fail validation. `cargo deny` does not read this record, so `check:dependencies` MUST ask npm's advisory service about the versions recorded.

## Design

`plugins/web/react/` holds one file each for `react`, `react/jsx-runtime`, `react-dom`, `react-dom/client` and `scheduler`, which the last of them needs. A file begins with a short prelude: `import` lines for the other vendored files it asks for, and the `module`, `exports` and `require` that CommonJS code expects, `require` answering only those names. npm's production file follows, untouched. An epilogue exports its names and a default. `vendor.json` beside them is the record. The names it gives a module are the ones npm's file exports, and every module has a default export besides.

`plugins/web/types/react.d.ts` holds `@types/react`, `@types/react-dom` and `csstype`, each inside a `declare module` for the name it is imported by. They cannot be wrapped unchanged. The generator drops `export as namespace`, which an ambient module may not have, `declare` inside the wrapper and reference paths, whose file it carries at the top level instead, and a re-export by relative path names the module instead. The record therefore holds the integrity of each package and the digest of the generated file.

A `mise` task downloads the packages the record names, checks their integrity and writes the files. To update React, edit the versions and integrities in the record and run `mise run vendor:react`, which fills in the rest, the modules each file needs included, and says which files changed. The offline check derives prelude and epilogue from the record, compares them, and compares the digest of what lies between; for the declarations it compares the digest of the whole file. That the declarations still follow from npm's is checked by the task, which generates them again and compares. That each vendored file exists, and that no other file lies beside the declarations, is held by `check:files`, because `lint/files.toml` lists each by name. Both are Rust, in one of the existing tool crates. The advisory lookup is a third command there. Any advisory fails it unless `accepted` in the record names the advisory's address with a reason, and so does a lookup that gets no usable answer, since that is not an answer of none; it says which of the two happened. The generated files are listed by name in `lint/files.toml` as excluded, with the reason.

### Decisions

- **Vendored, not bundled or fetched.** [Web Faces: Why React Is Vendored](../specs/web-faces/index.md#why-react-is-vendored) gives the reason.
- **npm's file between a prelude and an epilogue.** Converting the source to ES modules would read better, and nobody could then tell by comparison that it is still React.
- **Not minified.** The files are 662 kB, 121 kB with gzip. Minifying would save about 45 kB, once for each React version a browser caches. npm publishes no minified React since version 19, so it would take a minifier the repository does not have, and its output could not be compared with npm's.
- **Production builds only.** A development build beside them would double what is carried, and two builds in one page are two Reacts.
- **Declarations in one ambient file.** A project outside this repository can use it by adding one file, with no package manager.

### Non-Goals

- Serving these files, or naming them to a browser. That belongs to the plugin that serves pages.
- Any other library, and any other entry point of React, such as server rendering.
- Letting a plugin choose its React version.

## Tasks

- [x] React, one pull request: the task that writes the files, the record and the offline check with its tests; the five modules and the declarations; the advisory lookup; the browser test beside `check:web`. The plugin `web` does not enter the manifest yet

## References

- Spec: [Web Faces: React](../specs/web-faces/index.md#react), [Plugin System: Browser Modules](../specs/plugin-system/index.md#browser-modules)
- Related changes: [0087-read-installed-marketplaces](./0087-read-installed-marketplaces.md), [0095-ship-a-standard-marketplace](./0095-ship-a-standard-marketplace.md)
- [React](https://react.dev/)
