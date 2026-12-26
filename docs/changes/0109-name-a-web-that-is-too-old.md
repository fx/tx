# 0109: Name a `web` That Is Too Old

## Summary

When a face imports a name that the running `web` does not offer, its page says that a newer `web` may offer it and how to get one. The standard marketplace's `version` becomes 1.5.0, and a test holds it to the declarations `tx web types` prints. Implements the amended [Web Faces: When a Face Fails](../specs/web-faces/index.md#when-a-face-fails) and [Web Faces: The Standard Marketplace](../specs/web-faces/index.md#the-standard-marketplace).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0095, 0097, 0100

## Motivation

- A face and `web` are updated on their own schedules, so a face may import something from `tx:web` that the running `web` does not offer yet. The page then shows only that it cannot be loaded and the browser's `SyntaxError` about a missing export. The reader cannot tell that `tx update` and starting `tx web` again would fix it.
- The marketplace's `version` stayed 1.4.0 while `tx:web` gained members, so it does not tell anyone what is there.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, run in a browser against `tx web` as those of [0097](./0097-serve-web-faces.md) are. Coverage does not count TypeScript, so this list names what MUST be tested.
- A name missing from `tx:web`, from React, and from `tx:web` in a module loaded lazily while the face is drawn: the advice is absent before the check of what is installed has answered, there after it, and there when the check cannot be asked for.
- The messages of Firefox and WebKit, thrown by a face as they are worded there: advice for a module of the shell and for a module that is not named.
- No advice for a name missing from the face's own file or from a provider, for a `SyntaxError` of the face's own, and for one that only quotes such a message or goes on after it. A test that finds none MUST look after the check has answered.
- Only the sentence that `web` was updated, once it was.
- The `version` in the manifest and the digest of the printed declarations MUST be those a test records, and the test's message MUST say what to do.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- A page that failed MUST show what [Web Faces: When a Face Fails](../specs/web-faces/index.md#when-a-face-fails) states.
- The manifest's `version` MUST be 1.5.0, with `tx` and `versions` unchanged.

## Design

What was thrown reaches the shell as text. The shell compares that text with the messages browsers give for a missing export. Chromium names the module as it was imported, Firefox by its address, and WebKit not at all; this was tried in Chromium 161, Firefox 162 and WebKit 27.2. The advice is shown when the module is `tx:web`, one of React's or at an address of the shell, and when none is named.

The page already asks the server whether `web` was updated. It shows nothing below the browser's message until that is answered or has failed, so the advice never appears only to be replaced.

### Decisions

- **Explain the failure, do not declare a version.** Rejected: a face that says which `web` it needs, for the reasons in [Web Faces: Why a Face Does Not Declare Which `web` It Needs](../specs/web-faces/index.md#why-a-face-does-not-declare-which-web-it-needs).
- **One conditional text.** It is true for a misspelled name, and in WebKit for a name missing from any other module, because its condition is about the import: a module of the face's own may lack a name that React does have. Rejected: saying outright that `web` is too old, which the page cannot know.
- **Compare the message's wording.** The browser gives nothing else to go by. If a browser words it differently, only the advice is lost. Rejected: following the face's imports on the server to find the name, which would need a parser for what each module exports.
- **A recorded pair of version and digest.** Rejected: a rule in writing alone, which had not kept the version right. The digest changes with any edit of the declarations, a comment included, and whoever edits them decides whether the `version` rises.
- **No entry in `versions`.** The range is unchanged, so an entry for the earlier commit would serve no `tx`.

### Non-Goals

- A member that is missing only when it is used, such as one of `import * as web`, or an option an older `web` ignores.
- Advice about a name that a provider's `tx:<plugin>` module lacks.

## Tasks

- [x] The advice with its browser tests; `version` 1.5.0 and the test that holds it; the spec and the manual

## Open Questions

None.

## References

- Spec: [Web Faces: When a Face Fails](../specs/web-faces/index.md#when-a-face-fails), [Web Faces: The Standard Marketplace](../specs/web-faces/index.md#the-standard-marketplace)
- Related changes: [0095-ship-a-standard-marketplace](./0095-ship-a-standard-marketplace.md), [0097-serve-web-faces](./0097-serve-web-faces.md), [0100-find-and-write-faces](./0100-find-and-write-faces.md)
