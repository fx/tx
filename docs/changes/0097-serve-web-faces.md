# 0097: Serve Web Faces

## Summary

Add the plugin `web` to the standard marketplace. Its command, `tx web`, serves every plugin's browser module as a page of its own, with React, a small module for addresses and pages, a global `tx`, and the place of a mistake when one is made. Implements [Web Faces](../specs/web-faces/) from [The Server](../specs/web-faces/index.md#the-server) to [When a Face Fails](../specs/web-faces/index.md#when-a-face-fails).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0085, 0086, 0087, 0090, 0095, 0096

## Motivation

- A manifest can name a browser module ([0086](./0086-let-a-plugin-declare-a-browser-module.md)), and nothing serves one. Each author would have to write a server first.
- Modules written for different servers could not be used together: each server would decide anew which React they share, how they find their providers, and what an address means.
- Everything such a server needs from the host exists: reading marketplaces ([0087](./0087-read-installed-marketplaces.md)), accepting requests ([0085](./0085-let-plugins-accept-http-requests.md)) and compressing answers ([0090](./0090-compress-answers.md)). It can be a plugin.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests: the server's with a child process and an HTTP client, as `crates/tx-cli/tests/launch/serving.rs` does, and the page's in headless Chromium through `tx-browser` against a running `tx web`, in a task `check:faces` beside `check:web`. Coverage does not count TypeScript, so this list names what MUST be tested.
- The server: each option and its errors; `Host` as each allowed form, with and without a port, and refused; other methods; the headers of every kind of answer; arguments that are empty, encoded, malformed and followed by `/`; the start face with one claim, two and none.
- Files: each kind, compiled and not; an extension and a dotted path refused; a marketplace with no served face; an earlier commit; a live file edited between two requests; a file that is missing and one that does not parse. Each state of a face, `sandbox: false` changing nothing, and a change of approval honoured without a restart.
- The page: providers used in turn, with one React; the order of style sheets and one that is missing; the content policy refusing an inline script and another origin; the colours compared with `Theme::DEFAULT`.
- Faces: `href` and the server's decoding as inverses, for empty, reserved and non-ASCII text; `pages` with each precedence, a conflict, a name used twice and no match; a default export that is a memoized component, and none; links the shell takes and each kind it leaves; back and forward; each member of `tx` granted, undeclared and not provided; each problem `/-/check/` finds, shown with the browser's own message, and a render that throws.
- SHA-256 MUST be tested against published vectors.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The server, its pages and faces MUST behave as [Web Faces](../specs/web-faces/) states.
- `web` MUST declare `listen` as `true`, since the user picks the address, `marketplaces`, and a `memory` of 256, and nothing else.
- `plugins/web/size.json` MUST record the compressed bytes a page loads before the face's own files, held by the rule `web/size.json` has.

## Design

**Server.** `plugins/web/index.ts` answers requests from one listing of the marketplaces, which it reuses for up to 2 seconds, because a listing asks Git and takes about 20 ms for each clone. It reads the shell and React into memory when it starts, from the marketplace that owns the name `web` and at the commit installed then. Text is compressed with the `gzip` of the answer. No plugin's name can begin with `-`, so `/-/` is free for the server.

**Import map.** It is inline, since the browser needs it before the first module, and the content policy allows it by its SHA-256. A plugin has no cryptography, so SHA-256 is written in TypeScript in the plugin. The addresses in the map are those of the files themselves, so relative imports resolve in the browser with nothing rewritten, and a file has one address however it is reached.

**Shell.** One module that loads the style sheets and the face, renders it inside an error boundary, follows links and holds `tx:web` and the global `tx`. A browser may name only the top file when an import fails, so on a failure the shell asks `/-/check/<plugin>`, which follows the `imports` that `tx.marketplaces.module` lists, and shows what it finds beside the browser's message. `clipboard.write` uses `navigator.clipboard` where it exists, which is only in a secure context, and otherwise the browser's copy command.

**Checks.** `lint/tsconfig.faces.json` extends `lint/tsconfig.json` with the DOM library, `jsx: react-jsx` and the vendored types, and the rule in `lint/src/typescript.rs` allows either as a project's base. The published `tx.d.ts` cannot be used beside the DOM library, whose global `Node` differs from its own, so `plugins/web/types/face.d.ts` declares `tx:web` and a face's `tx`; a test holds the members it shares equal to those of `tx.d.ts`.

### Decisions

- **A plugin, not a part of the host.** It needs nothing the host does not already give, and another server can replace it.
- **One document for each plugin**, [arguments in the path](../specs/web-faces/index.md#why-arguments-are-the-path) and [a check of the host name](../specs/web-faces/index.md#why-the-host-name-is-checked). The spec gives the reasons, for the first under [Why One Document for Each Plugin](../specs/web-faces/index.md#why-one-document-for-each-plugin).
- **Faces are React components.** Rejected: a function given an element, which any framework could fill. A face could then not share context, or even one React, with a provider's components.
- **`pages` and plain links, not a router library.** Arguments are already a list, so matching them takes a few lines, and a component library's own link works because it renders an `<a>`.
- **Inline styles are allowed.** Many component libraries insert style elements, and whoever can insert one in this page can already run script in it.
- **A face that declares `sandbox: true` is refused.** A page shared with other plugins' modules is the one thing its author asked not to have.
- **The files of `web` are fixed when it starts.** Its pages then always fit the server that answers them, however many updates follow.

### Non-Goals

- Requests to other origins, storage in a face, and telling an open page of an update.
- A frame that keeps a module apart.
- Signing in, TLS and limits on requests.
- A web face for the launcher, and printing the declarations for authors outside this repository.
- Rendering on the server, bundling and source maps.
- The web target: `tx.listen` is refused there, so the split below is not by platform.

## Tasks

`web` enters the root manifest with the last pull request, whose `tx` range starts at a release that has 0085 and 0090. Until then the tests install it from a manifest of their own.

- [x] Server, one pull request: the second TypeScript base; the command, its options and the check of `Host`; addresses, files, the states of a face, the start face and the list of faces; SHA-256; server tests
- [x] Page, first of two pull requests: the page with its import map, style sheets and colours; the shell, which shows a failure with the browser's own message; `tx:web` with its declarations; `check:faces`
- [x] Page, second: `/-/check/` and the problem it finds, shown with the browser's message; the sentence that `web` was updated; `size.json`
- [x] Faces, one pull request: the global `tx`, `/-/plugins` and the declarations; `web` in the root manifest; the manual's chapter on web faces, with the command, writing a face, and who can reach it

## References

- Spec: [Web Faces](../specs/web-faces/), [Plugin System: Browser Modules](../specs/plugin-system/index.md#browser-modules), [Theming: Default Theme Colours](../specs/theming/index.md#default-theme-colours)
- Related changes: [0085-let-plugins-accept-http-requests](./0085-let-plugins-accept-http-requests.md), [0086-let-a-plugin-declare-a-browser-module](./0086-let-a-plugin-declare-a-browser-module.md), [0087-read-installed-marketplaces](./0087-read-installed-marketplaces.md), [0090-compress-answers](./0090-compress-answers.md), [0095-ship-a-standard-marketplace](./0095-ship-a-standard-marketplace.md), [0096-vendor-react](./0096-vendor-react.md)
- [Import maps](https://html.spec.whatwg.org/multipage/webappapis.html#import-maps), [Content Security Policy](https://www.w3.org/TR/CSP3/)
