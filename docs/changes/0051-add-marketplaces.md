# 0051: Add Marketplaces

## Summary

Implement marketplaces in the host: the `.tx/config.json` manifest, name ownership, `marketplace add`, `list`, `remove` and `install`, reduced retrieval, local sources, configured marketplaces, compatibility, and `marketplace export` for web deployments. Implements the marketplace sections of [Plugin System](../specs/plugin-system/).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0047

## Motivation

- Plugins reach users through marketplaces. Nothing can be installed, found, or named until the host can add, validate and list them.
- Which plugin owns a name is decided from manifests, so the manifest and its validation come before anything that runs a plugin.
- The web target needs a way to publish marketplaces beside the application.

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

[Plugin System: Marketplace Manifest](../specs/plugin-system/index.md#marketplace-manifest), [Plugin Names](../specs/plugin-system/index.md#plugin-names), [Marketplace Management](../specs/plugin-system/index.md#marketplace-management), [Minimal Clone Footprint](../specs/plugin-system/index.md#minimal-clone-footprint), [Local Marketplace Sources](../specs/plugin-system/index.md#local-marketplace-sources), [Configured Marketplaces](../specs/plugin-system/index.md#configured-marketplaces), [Marketplace Compatibility](../specs/plugin-system/index.md#marketplace-compatibility) and [Web Deployments](../specs/plugin-system/index.md#web-deployments) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Range matching MUST agree with npm's reference implementation in its default strict mode, including the pre-release rule. Whatever implements it MUST be verified against that implementation's own test cases before it is relied on.
- Publishing a staged checkout under its name MUST be atomic and MUST NOT replace an existing entry, using the file system's own no-replace rename rather than an external program.
- Capability declarations are validated for shape here. Until [0053](./0053-grant-declared-capabilities.md) lands, a plugin that declares any capability is installed and withheld.
- The `<source>@<ref>` suffix, `pin`, `unpin`, and choosing a compatible version at addition are owned by [Updates](../specs/updates/) and implemented in [0058](./0058-add-updates.md); until then `add` installs the default branch tip.
- The `provides` and `uses` members are validated and resolved by [0060](./0060-let-plugins-provide-capabilities.md); until then a plugin that declares either is installed and withheld.
- The `home` member is validated here; which plugin has the home screen is resolved, and reported by `marketplace list`, in [0052](./0052-add-the-launch-surface.md).
- This change runs Git against remotes and handles credentials in URLs. The redaction and non-interactive rules MUST each have tests, and the change MUST be reviewed for security before it merges.

## Design

### Approach

`tx-market` owns manifest parsing and validation, name derivation, discovery and ordering, name ownership, compatibility, Git operations through the user's `git`, staging and publication, local references, the configured list, and export. It reads and writes the persisted document only through the interface [0054](./0054-add-plugin-storage.md) later owns; until then it uses a minimal reader and writer for the one host property it needs.

### Decisions

- **Decision**: Invoke the user's `git` rather than link a Git library.
  - **Why**: Credential helpers, SSH configuration and partial clone then behave exactly as the user's Git does.
  - **Alternatives considered**: A linked Git library, which re-implements credential and SSH handling and adds a large dependency.
- **Decision**: `marketplace export` writes its index as `_index.json` at the top of the destination, beside one directory per marketplace named after it. The index is a JSON object whose `marketplaces` array lists the exported names, and whose `exporter` member is `"tx marketplace export"`; that marker, together with directories that each hold a `.tx/config.json`, is what identifies a directory as a previous export. The index is created with the permissions of an ordinary new file, as the marketplace files are.
  - **Why**: A marketplace name begins with an ASCII letter or digit — the rule [Plugin System: Marketplace Manifest](../specs/plugin-system/index.md#marketplace-manifest) gives plugin names, which `tx` applies to every marketplace name it accepts, derives or discovers — so no marketplace directory can collide with an index whose name begins with `_`. A leading `.` would avoid the collision too, but static servers commonly refuse to serve dotfiles.
  - **Alternatives considered**: `index.json`, which a marketplace may be named; a hidden `.index.json`, which many server configurations do not serve.

### Non-Goals

- Approval and working capabilities ([0053](./0053-grant-declared-capabilities.md)).
- Updates, pins and version selection ([0058](./0058-add-updates.md)).
- Running plugins; this change only finds and validates them.
- Managing marketplaces from inside the application.

## Tasks

- [x] Manifest, names, and compatibility
  - [x] Parse and validate `.tx/config.json` with `description`, `capabilities` shape, reserved names, and the `package` refusal
  - [x] Range parsing and matching verified against the reference test cases
  - [x] Discovery, ordering, and name ownership from manifests alone
- [x] Add, list, remove
  - [x] Source classification, shorthand, name derivation, and `--name`
  - [x] Clone with the SSH retry, non-interactive execution, and credential redaction
  - [x] Staging, validation, atomic no-replace publication, and cleanup on every exit path
  - [x] `list` and `remove`, including broken and unknown-source marketplaces
- [x] Reduced retrieval
  - [x] Partial, sparse retrieval derived from the manifest with the fall-back and re-validation rules
  - [x] `--full`
- [x] Local sources and configured marketplaces
  - [x] Live references recorded by real path, never written into
  - [x] The configured list, write-back from `add` and `remove`, and `marketplace install`
- [x] Web export
  - [x] `marketplace export` writing the index and per-marketplace directories, by default the manifest and entry directories and on request every file but version control metadata
  - [x] The warning before writing and the refusal to write into a foreign non-empty directory

## Open Questions

- [x] Which range implementation is used: an existing crate if it passes the reference cases, or one written for `tx`?
  - Resolved: one written for `tx`, ported from npm's node-semver 7.8.6 and verified against its `range-include`, `range-exclude` and `range-parse` test cases in default strict mode. The `semver` crate fails those cases: it implements Cargo's requirement syntax, which reads a bare version as a caret range and has no `||` or hyphen ranges.

## References

- Spec: [Plugin System](../specs/plugin-system/)
- Related changes: [0047-bootstrap-the-v3-host](./0047-bootstrap-the-v3-host.md)
