# 0110: Say Why a Face Is Held Back

## Summary

`tx.marketplaces.list()` tells in a new member, `blocked`, why a plugin that does not wait for its own approval would not run. The page of its face gives that reason, and names `tx marketplace approve` only where an approval helps. Implements the amended [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces) and [Web Faces: Which Faces Are Served](../specs/web-faces/index.md#which-faces-are-served).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0060, 0087, 0097, 0104

## Motivation

- A plugin whose `uses` is not satisfied is in `withheld` beside those that wait for approval. `withheld` holds only names, so `tx web` cannot tell the two apart.
- The page then advises `tx marketplace approve` for a plugin whose provider is missing, outside the range or refused. Approving changes nothing there: a new provider or an update is needed.
- When the provider itself is withheld, the page names the marketplace of the plugin, but the provider's is the one to approve.
- `tx <plugin>` and `tx marketplace list` give the right reason in all these cases.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. Coverage does not count TypeScript, so this list names what MUST be tested.
- `blocked` MUST be tested for a provider that is missing, provides nothing, is outside the range, is refused, is in a cycle or is withheld, and for approvals that cannot be read. A hidden plugin and one that waits for its own approval, with something else missing or not, MUST be tested to be absent.
- The page MUST be tested against `tx web` for a provider that is missing, refused, outside the range and withheld, and for a plugin that only waits for approval; and the face MUST be tested to be served once the provider is installed, admitted by the running `tx`, in the range, and approved. Installing and updating a marketplace have tests of their own.
- The page MUST be tested for a `tx` that does not give `blocked`.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `tx.marketplaces.list()` MUST give `blocked` as [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces) states, with `withheld` unchanged.
- The page of a face that is not served MUST name what [Web Faces: Which Faces Are Served](../specs/web-faces/index.md#which-faces-are-served) states.
- The reason a withheld provider gives MUST name the command that approves it, as [Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities) states.

## Design

The host already decides for each plugin whether it is granted, withheld until approved, or blocked for a reason. `list` puts both of the last two in `withheld`, and now also the blocked ones, with the reason, in `blocked`.

`web` runs on every `tx` its marketplace's range admits, from 3.5.0 on. One that does not give `blocked` cannot tell the two apart, so the page there points to `tx marketplace list` and promises nothing about an approval.

The reason for a withheld provider used to say only that opening it lets the user approve it. A page cannot open a plugin's approval, so the reason now also names the command. `tx <plugin>`, `tx marketplace list` and the application show the same text.

### Decisions

- **A separate member.** Rejected: objects in `withheld`, which would break every plugin that reads names there. Rejected: naming these plugins in `withheldWeb`, whose plugins are by definition not in `withheld`.
- **Approval comes first.** A plugin that waits for its own approval is not in `blocked`, even when a provider is missing too, as `withheldWeb` gives no `problem` then. The request for approval shows what is unsatisfied.
- **The standard marketplace keeps its `tx` range and `version`.** The page uses `blocked` only when it is given, so it needs nothing newer than 3.5.0, and a face gets nothing new.

### Non-Goals

- Approving from a page.

## Tasks

- [x] `blocked` with its tests and declarations; the page and its tests; the command in the reason for a withheld provider; the specs and the manual

## Open Questions

None.

## References

- Spec: [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces), [Web Faces: Which Faces Are Served](../specs/web-faces/index.md#which-faces-are-served)
- Related changes: [0060-let-plugins-provide-capabilities](./0060-let-plugins-provide-capabilities.md), [0087-read-installed-marketplaces](./0087-read-installed-marketplaces.md), [0097-serve-web-faces](./0097-serve-web-faces.md), [0104-let-a-face-declare-its-own-uses](./0104-let-a-face-declare-its-own-uses.md)
