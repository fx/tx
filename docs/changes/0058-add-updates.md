# 0058: Add Updates

## Summary

Implement `tx update`: the update command, marketplace updates with version labels, pins and compatible-version selection, reporting of capability changes, and replacing the executable. Implements the [Updates](../specs/updates/) spec.

**Spec:** [Updates](../specs/updates/)
**Status:** complete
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
- This change downloads an executable, verifies a checksum, and replaces the running program. It MUST use a maintained hashing implementation rather than its own, and it MUST be reviewed for security before it merges.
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
- **Decision**: A release build is marked at compile time. The `tx-cli` build script turns `TX_RELEASE=1` into a constant; every other build, whatever launches it, is a development build and is never replaced.
  - **Why**: The mark travels inside the executable, so it cannot depend on how the executable was launched, and only the release process sets it. Setting `TX_RELEASE=1` in the release workflow belongs to [0059](./0059-release-3-0-0.md), which builds the release executable.
  - **Alternatives considered**: Reading the executable's location or an environment variable at run time, both of which depend on how it was launched.
- **Decision**: A pin is kept in the checkout's own Git configuration, as `tx.pin`, and the remote's default branch is fetched to `refs/tx/tip`.
  - **Why**: Both live with the checkout they describe, so removing a marketplace removes them, and neither touches the persisted marketplace list.
  - **Alternatives considered**: A pin field in the persisted list, which `marketplace install` would then also have to honour separately from the `@ref` suffix it already carries.
- **Decision**: `marketplace add ./tools@2` classifies the directory as a live local reference and parses no ref, but derives no name from it: `@` is outside the marketplace name grammar [Plugin System: Marketplace Management](../specs/plugin-system/index.md#marketplace-management) and 0051 enforce, so the addition asks for `--name`, as for any name that cannot be derived safely. The scenario [Updates: A directory beats a version suffix](../specs/updates/index.md#scenario-a-directory-beats-a-version-suffix) is amended to say so.
  - **Why**: The scenario as first written named the reference `tools@2`, which contradicted the name grammar; this change keeps the grammar and owns the Updates spec, so the scenario now states the behaviour built.
  - **Alternatives considered**: Admitting `@` in marketplace names, which changes a rule this change does not own.
- **Decision**: A development build reads the release lookup address from `TX_UPDATE_RELEASES`; a release build ignores it. Only that override may use plain HTTP, and only to a loopback address; the token is sent only to the built-in GitHub API endpoint, never to an override.
  - **Why**: Tests reach a local stand-in for the release host without a release build ever being redirected, downgraded to plain HTTP, or sending its token elsewhere.
  - **Alternatives considered**: A command-line flag, which would be visible to users of release builds.
- **Decision**: The authenticated release lookup follows no redirect; a redirect answer fails the lookup. Unauthenticated requests follow at most ten redirects, each to an address the transport permits.
  - **Why**: Following a redirect without the token would silently change the rate limit the user asked for, and following it with the token could send it elsewhere; failing is the one reading that never leaks it.
  - **Alternatives considered**: Following the redirect without the header.
- **Decision**: A full commit id that resolves to nothing locally is fetched from the remote by that id, then resolved again, for `add <source>@<id>`, `marketplace pin` and pinned updates alike. An abbreviated id is never fetched, since a remote cannot serve one.
  - **Why**: A pin is resolved against what the remote publishes, and a remote may serve a commit by id that no ref reaches.
  - **Alternatives considered**: Rejecting any commit no fetched ref reaches.

### Non-Goals

- Automatic checks of any kind.
- An update screen in the application.
- Rollback.
- Updating a web deployment.

## Tasks

- [x] Update command and driver
  - [x] Gather, report, and apply in order with `--dry-run`, item names, the three outcomes, and exit statuses
  - [x] The proof that nothing else checks for updates
- [x] Versions, pins, and `@ref`
  - [x] Version labels, `<source>@<ref>` on `add`, `pin` and `unpin`, offline `list`
- [x] Marketplace updates
  - [x] Fetch without modifying, select the target, blocking conditions, forward-only moves
  - [x] Revalidate after moving and restore on failure
  - [x] Compatible-version selection and held reporting
- [x] Capability changes
  - [x] Report plugins withheld by an update, in dry runs and real runs
- [x] Executable update
  - [x] Release lookup, gating on release build and platform, token rules
  - [x] Delegation to an owning manager
  - [x] Download, checksum, staged verification, atomic replacement, and the failure paths

## Open Questions

- [x] How is a release build told from a development build?
  - Resolved: by a compile-time flag only the release CI sets — `TX_RELEASE=1`, turned into a constant by the `tx-cli` build script. Every other build is a development build and never self-updates.

## References

- Spec: [Updates](../specs/updates/)
- Related changes: [0051-add-marketplaces](./0051-add-marketplaces.md), [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md)
