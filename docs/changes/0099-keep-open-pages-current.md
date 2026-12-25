# 0099: Keep Open Pages Current

## Summary

Tell a shown page what is installed, so it can offer to load again after an update; give faces `useLive` for values that change elsewhere; and let a push update a marketplace the server has. Implements [Web Faces: Keeping a Page Current](../specs/web-faces/index.md#keeping-a-page-current), [Web Faces: Updating on a Push](../specs/web-faces/index.md#updating-on-a-push) and [Web Faces: Showing What Changes Elsewhere](../specs/web-faces/index.md#showing-what-changes-elsewhere).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0097, 0098

## Motivation

- An open page goes on with the commit it was loaded at and says nothing, so a user reports a mistake that was fixed an hour ago.
- Every face that follows a service would write the same code for loading, reconnecting and closing, and one that leaves a stream open in each tab stops the others from loading.
- A server that others use gets an update only when someone runs `tx update` on its machine.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, the server's and the page's as [0097](./0097-serve-web-faces.md) runs them. Coverage does not count TypeScript, so this list names what MUST be tested.
- Pages: an update of the face, of a provider and of an unrelated marketplace; approval withdrawn from the face and from a provider; a page hidden during an update and shown after it; a page opened in a background tab, where `tx.plugins.list` resolves and no stream stays open; the server stopped and started again; ten tabs of which one is shown.
- `useLive`: `load` alone, with no `watch`; each cause of a load; several causes during one load; a failure followed by a success; `deps` changed while a load runs, while a stream is open and while it is opening; a stream that ends, fails and never opens; hiding and unmounting, each while a stream is silent and while it is being opened; and hiding, unmounting and a change of `deps`, each while a retry is pending; and a change that arrives after the page was hidden and shown again.
- The hook: each proof right, wrong and missing; no secret set; a secret that is too short, too long, holds a space or is not ASCII refused; an unknown marketplace with and without proof; each status; a body at the bound, and over it with a right and a wrong proof; a client that leaves before the update ends; a proof sent again to another marketplace's address; a push after which a plugin is withheld.
- HMAC-SHA256 MUST be tested against published vectors.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The page, `useLive` and the hook MUST behave as [Web Faces](../specs/web-faces/) states.

## Design

**Events.** `/-/events` is a `text/event-stream` that sends the *catalog* when a page connects and whenever it changes. The catalog lists each plugin that owns its name, with its marketplace, its description, and whether it has an `entry`, a served face and `home`; for a served face, also the addresses of its module and style sheets, which hold the commit. The shell compares those with the ones its page was made with. While a stream is open the server takes a listing every 2 seconds, and it sends a comment every 20 seconds, so that a client that is gone is noticed and a proxy does not close a quiet stream. The shell opens a stream when the page loads, shown or not, closes it when the page is hidden and has the first catalog, and opens one when it is shown again; the first event is the whole catalog, so nothing is missed.

**One mechanism for the list.** The catalog has all that `tx.plugins.list` resolves with, so the shell answers it from the catalog, waiting for the first one, and `/-/plugins` goes away.

**Hook.** HMAC-SHA256 is built on the SHA-256 that [0097](./0097-serve-web-faces.md) adds. Hashing takes about 0.6 seconds for each MiB in a plugin and one run may last a second, so the body is hashed as it arrives, in small pieces that each get a run of their own. A run that takes longer ends the server, and a busy machine can stretch a short one many times over, so a piece takes about a third of a millisecond. The host drops what a plugin has not taken of a request's body when the client leaves, so the body is taken without waiting for the hashing, and one that would make too much wait to be hashed is refused. A body whose signature cannot be checked, because it has none or no secret is set, is only counted and dropped.

### Decisions

- **A notice, never a reload.** The page may hold something the user has typed.
- **`watch` gives a stream with `close()`.** Rejected: any async iterable. An async generator that waits for a silent server cannot be ended from outside, so a hidden page would keep its connection.
- **Load again, not apply a change.** Applying one means ordering it against a load that is under way, which each face would get wrong in its own way. A face that needs it has `tx.fetch` streams and React's effects.
- **Loading when `watch` opens.** A change between the first load and the moment the stream opens would be missed otherwise.
- **The user supplies the secret.** A plugin has no secure randomness to make one from.
- **The body is only proof.** All a proof can cause, sent again or to another marketplace's address, is an update to what that marketplace's own origin publishes now, which approves nothing. Rejected: a secret for each marketplace, which is more to set up and protects nothing more.

### Non-Goals

- Updating or approving from a page, and updating by a timer.
- Reloading a face in place, or watching a live marketplace's files.
- One stream shared by several tabs.
- The web target: `tx.listen` is refused there, so the split below is not by platform.

## Tasks

- [x] `useLive`, one pull request: the hook in `tx:web` with its declarations; its browser tests; the manual's account of it
- [x] Pages, one pull request: `/-/events`, the notice, `tx.plugins.list` from the catalog with `/-/plugins` removed; server and browser tests; the manual's account of what an open page does after an update
- [x] Hook, one pull request: `tx web hook`, `/-/hook/`, HMAC-SHA256; server tests and the published vectors; the manual's account of updating on a push

## References

- Spec: [Web Faces](../specs/web-faces/), [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces), [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates)
- Related changes: [0087-read-installed-marketplaces](./0087-read-installed-marketplaces.md), [0097-serve-web-faces](./0097-serve-web-faces.md), [0098-relay-requests-of-web-faces](./0098-relay-requests-of-web-faces.md)
- [Server-sent events](https://html.spec.whatwg.org/multipage/server-sent-events.html), [RFC 2104: HMAC](https://www.rfc-editor.org/rfc/rfc2104)
