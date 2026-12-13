# 0054: Add Plugin Storage

## Summary

Implement the per-user persisted document and the `storage` capability on top of it: values scoped to one plugin, on the desktop in the document and on the web in browser storage. Implements the [Config](../specs/config/) spec.

**Spec:** [Config](../specs/config/)
**Status:** complete
**Depends On:** 0053

## Motivation

- Plugins need values that persist between runs, and one plugin must not be able to read another's.
- The host's configured-marketplace list lives in the same document, so the document needs one owner.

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

The [Config](../specs/config/) spec owns the behavior this change implements, in full. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The minimal document reader and writer [0051](./0051-add-marketplaces.md) introduced MUST be replaced by this implementation, leaving one owner of the document.
- Deleting a marketplace's stored values on removal, ordered before the marketplace is removed and failing the removal when it cannot be done, extends `marketplace remove` from [0051](./0051-add-marketplaces.md).
- The per-plugin size bound MUST be chosen here and recorded in the Config spec.
- On the web, stored values MUST be kept in browser storage, apart per deployment as [Architecture: State Ownership](../specs/architecture/index.md#state-ownership) defines one, and MUST be covered by a browser test.

## Design

### Approach

The document logic lives beside the marketplace code in the host and is the only code that touches the file. The capability is a thin scope over it: the host derives the scope from the plugin's marketplace and name, so a plugin never supplies or sees it. The web target implements the same interface over browser storage.

### Decisions

- **Decision**: Keep one document rather than a file per plugin.
  - **Why**: It stays hand-editable in one place.
  - **Alternatives considered**: One file per plugin, which scales better for large values and fragments what the user edits.
- **Decision**: Derive the scope in the host.
  - **Why**: A scope the plugin names is a scope it can lie about.
  - **Alternatives considered**: Letting plugins choose a namespace.
- **Decision**: Bound what one plugin stores at 1 MiB, measured as its entry written as compact JSON.
  - **Why**: It matches the clipboard and program-output bounds, leaves room for real settings and caches, and keeps the document every state-touching command reads whole small.
  - **Alternatives considered**: A bound per value, which a plugin could defeat with many keys; and a smaller bound, which would push plugins with modest caches to work around it.
- **Decision**: The host never decodes a stored value, and compares keys as UTF-16 code units. Values are kept as the JSON text they arrived as, and names and keys keep the spelling they were written with. The size bound counts the bytes of the entry's compact text: each name as written, each value with only the space between tokens removed. The web keeps exactly that text.
  - **Why**: A JavaScript string may hold an unpaired surrogate. JSON writes one as an escape such as `"\ud800"`, but Rust strings cannot hold it, so decoding would reject the string or alter it. That would break the rules that a key is opaque and that a string is a storable value. Keeping the text also leaves every member the host does not own exactly as the user wrote it.
  - **Alternatives considered**: Decoding into Rust strings, which rejects these strings; and substituting a placeholder for each unpaired surrogate, which writes into the document something a hand editor would not recognise as the string.
- **Decision**: The desktop document indents only its own structure: the top level, `plugins`, and the members of each plugin's entry, one key per line. Each stored value is written compact, as it is measured. Members the host does not own are left exactly as written.
  - **Why**: Indenting a value adds a prefix to every line at every level of nesting, so the written size grows with the square of the depth. Validating the JSON imposes no depth limit, so a plugin's 1 MiB entry, or a hand edit, could grow to hundreds of megabytes on every write. Writing values compact keeps the document within a constant of the measured size, and a hand editor still reads one key per line.
  - **Alternatives considered**: Indenting values in full, which is quadratic in depth; and capping how deep a value may nest, which would reject valid stored data.

### Non-Goals

- A secret store.
- A `tx config` command, listing keys, and subscriptions, which the spec leaves open.
- Sharing stored values between the desktop and the web.

## Tasks

- [x] Persisted document and host properties
  - [x] Location, atomic writes, corrupt-document rejection, ordered writes within one run
  - [x] Host properties unreachable from plugins; replace the interim reader and writer
- [x] Storage capability on the desktop
  - [x] Read, write and remove scoped to one plugin
  - [x] Plain-data validation and the per-plugin size bound
- [x] Storage on the web
  - [x] The same interface over browser storage kept apart per deployment
  - [x] Browser test
- [x] Cleanup on removal
  - [x] Delete a marketplace's stored values when it is removed

## Open Questions

None.

## References

- Spec: [Config](../specs/config/)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md)
