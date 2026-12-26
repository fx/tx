# 0111: Limit an Update to the Named Items

## Summary

`tx update <name>...` gathers only the items it names. With names given, it looks up the published version of `tx` only when `tx` is one of them and fetches no other marketplace, so an item that was not named cannot decide the exit code. Implements the amended [Updates: The Update Command](../specs/updates/index.md#the-update-command).

**Spec:** [Updates](../specs/updates/)
**Status:** complete
**Depends On:** 0058

## Motivation

- `tx update tools` looked up the published version of `tx` and exited 1 when that failed, although `tools` was updated or had nothing to update. The same happened with `--dry-run`. A script that updates one marketplace where the release host cannot be reached could not use the exit code.
- Marketplaces that were not named were fetched too. A failure of one already did not count, but the run waited for its remote.
- When the lookup failed, `tx update tx` reported the failure and also that no item is named `tx`. When the installed marketplaces could not be read, a named marketplace was reported as missing in the same way.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. Each of the following MUST be tested with and without `--dry-run`.
- A named marketplace MUST be tested with a release lookup that would fail, both with an update available and with nothing to update: the command exits zero and sends no lookup. It MUST be tested beside a marketplace whose remote is gone and one that has moved on, neither of which is fetched.
- A named marketplace that fails, and a name that matches nothing, MUST be tested to exit non-zero.
- Several names at once, `tx` among them, MUST be tested to keep the fixed order and to look up the release once.
- `tx` as a name MUST be tested with a lookup that works and one that fails, with and without a marketplace of that name.
- Installed marketplaces that cannot be read MUST be tested with `tx` and with another name.
- A failed lookup without names MUST be tested to exit non-zero.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `tx update` with names MUST gather, report and apply only the items they select, as [Updates: The Update Command](../specs/updates/index.md#the-update-command) states.
- Without names, what is gathered and reported, its order and the exit codes MUST stay as they were.

## Design

The names reach the gathering of marketplaces, which reads the list of installed ones from disk and, with names given, drops those not named before it fetches anything. The executable is gathered only without names or when `tx` is one of them.

A name is compared with the marketplaces found and with `tx`, the name the executable always has. A failed lookup therefore no longer makes `tx` look like an unknown name. If the marketplaces cannot be read, no name is called unknown, because it may belong to one of them.

### Decisions

- **Unreadable marketplaces fail every run, also `tx update tx`.** A name selects every item that carries it, and nothing rules out a marketplace named `tx` while the list cannot be read. When the executable is in scope, it is still handled as in any other run. Rejected: ignoring the failure when only `tx` is named, which could skip a selected marketplace and exit zero.
- **With names given, items that are not named are not gathered.** Rejected: gathering them and dropping their failures, which still waits for hosts that cannot be reached.
- **A named `tx` whose lookup fails still exits non-zero**, also when a marketplace named `tx` was updated. The executable was asked for too.

### Non-Goals

- An option that excludes an item, such as `tx`, from a run without names.
- Updates a plugin asks for, which already concern one marketplace.

## Tasks

- [x] Gathering by name with its tests; the spec and the manual

## Open Questions

None.

## References

- Spec: [Updates: The Update Command](../specs/updates/index.md#the-update-command)
- Related changes: [0058-add-updates](./0058-add-updates.md)
