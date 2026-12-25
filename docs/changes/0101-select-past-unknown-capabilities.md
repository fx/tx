# 0101: Select Past Unknown Capabilities

## Summary

Read `version`, `tx` and `versions` of a marketplace's newest manifest before judging the rest of it, so a `tx` that its range leaves out installs the commit the history names for it instead of failing on a capability it does not know. Implements the amended [Updates: Compatible Marketplace Versions](../specs/updates/index.md#compatible-marketplace-versions).

**Spec:** [Updates](../specs/updates/)
**Status:** complete
**Depends On:** 0058

## Motivation

- A marketplace that starts to use a new capability raises its `tx` range and names, in `versions`, the last commit an older `tx` can use. That is what both fields are for.
- `tx marketplace add` and `tx update` validate the whole newest manifest before they look at its range. An older `tx` does not know the new capability, so it reports an invalid manifest and never reaches the commit named for it.
- The publisher followed every step the manual gives, and the user is told that the marketplace is broken rather than which version suits them.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine.
- `marketplace add`, `tx update` and an update a plugin asks for MUST each be tested with a tip outside its range that declares an unknown capability. Adding MUST be tested with the reduced clone and with `--full`; updating with a dry run, a compatible installation that is held, and an installation already at such a tip, with and without a candidate.
- The refusals MUST be tested: an unknown capability in a tip whose range includes the running `tx` and in one that declares no range, a malformed `version`, `tx` or `versions` beside an unknown capability, no matching version, and a candidate that itself fails validation.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- Selection MUST behave as [Updates: Compatible Marketplace Versions](../specs/updates/index.md#compatible-marketplace-versions) states.
- The three fields MUST be read by the same checks, in the same order, whether they are read alone or with the rest of the manifest, so one defect has one message.

## Design

The three fields become a type of their own in `tx-market`, a declaration, which the manifest's parser reads first and selection reads alone. Selection reads the declaration of the tip. When its range leaves the running `tx` out, the candidate comes from its history. In every other case, a malformed declaration included, the tip stays the target, and the validation that already runs before anything is published or moved reports what is wrong with it. The candidate and the installed commit are still read as whole manifests. Reports take the tip's `version` from its declaration.

This is one pull request: marketplaces are cloned and updated on the desktop only.

### Effects

- Any defect in `plugins` of a tip whose range leaves the running `tx` out stops mattering, not only an unknown capability.
- An installation that works moves forward to a candidate that descends from it, and is otherwise held at its commit. Either way `tx update` exits zero, where applying the update used to fail.
- An installation already at such a tip moves back to the candidate. Without a usable candidate it fails with the remedies for an incompatible marketplace.

### Decisions

- **Only a readable range that leaves this `tx` out excuses the rest.** A tip that includes this `tx`, or declares no range, claims to work with it, so an unknown capability there is a mistake the user and the publisher should see.
- **A malformed field still fails.** Ignoring unknown capabilities everywhere, or guessing past a malformed `tx` or `versions`, was rejected: it would hide mistakes and could choose a commit the publisher did not name.
- **The candidate is read in full.** It is what gets installed, and its own manifest has the last word on what it supports.
- **The manifest must still be JSON this `tx` can parse.** A number too large to represent, or nesting deeper than the parser allows, fails the whole file wherever it stands, as it does for every manifest. Reading three fields with a parser of its own, to allow for values no capability has, was rejected.

### Non-Goals

- Loading an installed marketplace, which still reads its whole manifest.
- Pins, sources added with `@<ref>`, and local sources, which are never selected from a history.
- Versions of `tx` already released, which keep validating the whole manifest first.

## Tasks

- [x] Select from the tip's declaration
  - [x] Read `version`, `tx` and `versions` on their own, by the manifest's own checks
  - [x] Select from them for `marketplace add`, `tx update` and an update a plugin asks for, with tests for each case above
  - [x] Amend the Updates spec, and say in `docs/manual/plugins.md` what a publisher may rely on

## Open Questions

None.

## References

- Spec: [Updates: Compatible Marketplace Versions](../specs/updates/index.md#compatible-marketplace-versions), [Plugin System: Marketplace Compatibility](../specs/plugin-system/index.md#marketplace-compatibility)
- Related changes: [0058-add-updates](./0058-add-updates.md), [0089-update-a-marketplace-from-a-plugin](./0089-update-a-marketplace-from-a-plugin.md)
