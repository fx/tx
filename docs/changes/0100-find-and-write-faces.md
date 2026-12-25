# 0100: Find and Write Faces

## Summary

Give the launcher a face and the page of every face a palette, so users find what is installed; and give authors a complete example, the declarations to check a face against, and a manual that covers running the server for others. Implements [Web Faces: The Launcher](../specs/web-faces/index.md#the-launcher), [The Palette](../specs/web-faces/index.md#the-palette), [Declarations for Authors](../specs/web-faces/index.md#declarations-for-authors) and [The Example](../specs/web-faces/index.md#the-example).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0095, 0096, 0098, 0099

## Motivation

- A page shows one plugin and has no bar, so going to another means typing its address or going back to a plain list.
- An author outside this repository has no declarations for a face: those of React and `tx:web` are files inside an installed marketplace.
- No plugin in the repository shows a list, a form and a live value together, which is what most faces are.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, the server's and the page's as [0097](./0097-serve-web-faces.md) runs them. Coverage does not count TypeScript, so this list names what MUST be tested.
- The launcher's face: which plugins it lists and in what order, narrowing, opening, nothing to list, and a plugin installed while it is open. That `/` leads to it. An update that brings a launcher whose face imports a name the running `tx:web` lacks, without a restart.
- The palette: opened by each key and not when the face prevented it; plugins and commands narrowed together; a command run, and gone with its component; focus back where it was once closed.
- `notes`: the face with its server running, stopped and started again, and two pages of which one adds a note; a page of another origin that writes to its server directly, and a request with another `Host`, each refused, and a `GET` to every address, which adds nothing.
- `tx web types` MUST be tested by type-checking the face of `notes` in a directory that has only the face, the printed declarations and a `tsconfig.json`; in a case of its own, by checking a face that imports `tx:<plugin>`, mapped to that plugin's declarations; and with each error.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The launcher, the palette, the declarations and `notes` MUST behave as [Web Faces](../specs/web-faces/) states.
- `notes` MUST declare `listen` for `127.0.0.1:7359` and `fetch` for `http://127.0.0.1:7359`, and nothing else.

## Design

**Launcher.** `plugins/launcher` gets a `web` module beside its `entry`. Both import one file that narrows a list; the face takes its list from `usePlugins`.

**Palette.** It is part of the shell, in a `<dialog>`, which gives it focus and Escape. The shell looks at the key press after the face has had it. The plugins come from the catalog of [0099](./0099-keep-open-pages-current.md), and so does `usePlugins`.

**A server that is behind.** A running server keeps the `tx:web` it started with, and the launcher's face can be newer. `/-/check/` therefore also tells whether the commit of `web` installed is still the one the server started from.

**Declarations.** The output is `plugins/web/types/face.d.ts` and `react.d.ts`, one after the other. An author keeps it as a file of the project, and maps `tx:<plugin>` to the output of `tx web types <plugin>` with `paths` in `tsconfig.json`. The manual tells the author of a provider to keep the `types` file free of relative imports.

**Example.** The server has an address to list notes, one to add a note with a `POST`, and a stream that says something changed. The face reaches them through the relay, so it works from another machine's browser too. It is written with plain elements and a style sheet of its own that uses the `--tx-` colours.

### Decisions

- **A palette, not a bar.** A face has [the whole page](../specs/web-faces/index.md#the-page), and a key takes none of it.
- **Printed, not published as a package.** What is printed always fits the `web` that is installed, and needs no package manager.
- **The launcher's face lists faces only.** A plugin with only a screen cannot be opened in a browser.
- **Say to restart, not load the new shell.** Rejected: loading a new shell into a running server, since its pages must fit the server that answers them.
- **An example with a server of its own.** One that needed a public service would fail with it, and could not be tested offline.

### Non-Goals

- A component library, or a style for faces beyond the colours.
- Choosing the key that opens the palette.
- Keeping the notes once `tx notes serve` ends.
- The web target: `tx.listen` is refused there, so the split below is not by platform.

## Tasks

- [x] Finding, one pull request: `usePlugins`, `useCommands` and the palette with their declarations; the launcher's face; the notice that `tx web` has to be started again; page tests; the manual's account of both
- [x] Example, one pull request: `plugins/notes` with its tests, entered in the root manifest; the manual's walk through it
- [x] Authors, one pull request: `tx web types` with its tests; the manual on type-checking a face and sharing code with a screen; the manual's section on running `tx web` for others — one process with its own data directory, marketplaces added and approved there, `--listen` and `--host`, a proxy with TLS and a sign-in that passes on `Host` and lets `/-/hook/` through, `tx web` reachable by that proxy only, on loopback or a network nothing else is on, credentials, and the hook — and a reading of the whole chapter

## References

- Spec: [Web Faces](../specs/web-faces/), [Plugin System: Browser Modules](../specs/plugin-system/index.md#browser-modules), [Plugin System: Home Screen](../specs/plugin-system/index.md#home-screen)
- Related changes: [0095-ship-a-standard-marketplace](./0095-ship-a-standard-marketplace.md), [0096-vendor-react](./0096-vendor-react.md), [0098-relay-requests-of-web-faces](./0098-relay-requests-of-web-faces.md), [0099-keep-open-pages-current](./0099-keep-open-pages-current.md)
- [TypeScript: paths](https://www.typescriptlang.org/tsconfig/#paths)
