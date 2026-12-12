# 0058: Add Updates

## Summary

Implement `tx update`: the update command, marketplace updates with version labels, pins and compatible-version selection, reporting of capability changes, and replacing the executable. Implements the [Updates](../specs/updates/) spec.

**Spec:** [Updates](../specs/updates/)
**Status:** draft
**Depends On:** 0051, 0053

## Motivation

- Marketplaces and the executable go out of date. The user needs one command that brings them forward, and nothing that does it behind their back.
- An update can change what a plugin is allowed to do, which the user must be told.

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

The [Updates](../specs/updates/) spec owns the behavior this change implements, in full. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- This change completes `marketplace add` from [0051](./0051-add-marketplaces.md) with the `<source>@<ref>` suffix and compatible-version selection, and adds `marketplace pin` and `unpin`.
- The test suite MUST prove that no invocation other than `tx update` contacts a remote for update purposes, including opening the application and running a plugin command.
- Detecting a release build and its platform MUST NOT depend on how the executable was launched, and a development build MUST never be replaced.
- This change downloads an executable, verifies a checksum, and replaces the running program. It MUST use a maintained, permissively licensed hashing implementation rather than its own, and it MUST be reviewed for security before it merges.
- Self-update MUST be tested end to end against a local stand-in for the release host, including checksum mismatch, a staged executable reporting the wrong version, and an unwritable location.

## Design

### Approach

`tx-update` owns the driver — gather, report, apply in order — over two kinds of item: marketplaces, backed by `tx-market`, and the executable. Marketplace updating covers fetching, selecting a target, blocking conditions, moving, revalidating and restoring. The executable item covers lookup, gating, delegation to an owning manager, download, verification, staging and replacement.

### Decisions

- **Decision**: Keep delegation to the manager that owns the executable.
  - **Why**: Replacing a file inside a manager's store corrupts its bookkeeping.
  - **Alternatives considered**: Always replacing in place.
- **Decision**: Report capability changes rather than hold the update.
  - **Why**: One rule decides whether a plugin runs — declared within approved — and the update command never approves.
  - **Alternatives considered**: Holding a marketplace at its old commit until approved, which adds a second gate and a new kind of held state.

### Non-Goals

- Automatic checks of any kind.
- An update screen in the application.
- Rollback.
- Updating a web deployment.

## Tasks

- [ ] Update command and driver
  - [ ] Gather, report, and apply in order with `--dry-run`, item names, the three outcomes, and exit statuses
  - [ ] The proof that nothing else checks for updates
- [ ] Versions, pins, and `@ref`
  - [ ] Version labels, `<source>@<ref>` on `add`, `pin` and `unpin`, offline `list`
- [ ] Marketplace updates
  - [ ] Fetch without modifying, select the target, blocking conditions, forward-only moves
  - [ ] Revalidate after moving and restore on failure
  - [ ] Compatible-version selection and held reporting
- [ ] Capability changes
  - [ ] Report plugins withheld by an update, in dry runs and real runs
- [ ] Executable update
  - [ ] Release lookup, gating on release build and platform, token rules
  - [ ] Delegation to an owning manager
  - [ ] Download, checksum, staged verification, atomic replacement, and the failure paths

## Open Questions

- [ ] How is a release build told from a development build?

## References

- Spec: [Updates](../specs/updates/)
- Related changes: [0051-add-marketplaces](./0051-add-marketplaces.md), [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md)
