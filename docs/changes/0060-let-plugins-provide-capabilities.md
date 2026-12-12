# 0060: Let Plugins Provide Capabilities

## Summary

Let plugins build on each other: a plugin provides named functions, other plugins declare in the manifest that they use it, and the host carries calls between their isolates. Covers `provides` and `uses`, resolution from manifests, calls as plain data, caller identity, approval that shows what a provider can reach, and withholding a plugin when something it uses is missing. Implements [Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** draft
**Depends On:** 0052, 0053

## Motivation

- Plugins must be able to depend on each other: a client for a service, a session, or a data source is written once and used by many.
- Isolates share nothing, so the host has to carry the calls, decide who may make them, and show the user what a call can cause.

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

[Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities), and the parts of [Approval](../specs/plugin-system/index.md#approval) and [Plugin Model](../specs/plugin-system/index.md#plugin-model) that concern `uses` and `tx.provide`, own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- Which plugin provides what, whether every `uses` is satisfied, and whether the declarations form a cycle MUST be computed in `tx-market` from manifests, beside name ownership, with no plugin loaded.
- The runtime interface from [0048](./0048-run-plugins-in-an-isolate.md) MUST gain call delivery, so the desktop engine and the web worker implement it once and nothing above them differs.
- Every call MUST pass through the host. Two isolates MUST NOT be connected directly, on any target, because the host is where caller identity is attached and where `uses`, bounds and approval are enforced.
- The approval text function from [0053](./0053-grant-declared-capabilities.md) MUST be extended to show each used plugin with its marketplace and its reach through the plugins it uses in turn; it MUST NOT be duplicated.
- The approval store MUST gain, per used name, the providing marketplace and the reach that was shown, and the comparison that withholds a using plugin when the marketplace changes or the reach widens.
- The bound on the size of a call's arguments and result MUST be chosen here and recorded in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits).
- Every refusal and withholding path in the spec MUST have a test: an undeclared `use`, a missing provider, a version outside the range, a cycle, a withheld provider, a provider whose marketplace changed, arguments that are not plain data, and a function the provider does not offer.
- A test MUST show that a caller cannot set or alter the identity a provider is told.
- This change lets one plugin cause another to act with capabilities the first does not hold. It MUST be reviewed for security before it merges.
- The demonstration plugin MUST gain a provider and a plugin that uses it.

## Design

### Approach

`tx-market` gains the `provides` and `uses` members, a dependency graph over installed manifests, and the withholding diagnostics. `tx-plugin` gains `tx.provide` and `tx.use` and a call router owned by the host: a call leaves the caller's isolate as plain data, the host checks it against the caller's declared `uses`, attaches the caller's identity, starts the provider if it is not running, and delivers the call; the result returns the same way as a copy. There is one running instance per plugin per process, so a provider that also has a screen is the same instance. The shell restarts used providers on reload.

### Decisions

- **Decision**: Route every call through the host.
  - **Why**: It is the only place caller identity can be attached unforgeably and declared `uses` enforced.
  - **Alternatives considered**: A direct channel between two workers on the web, which is faster and cannot be policed.
- **Decision**: Name a provider by its plugin name.
  - **Why**: There is then one namespace, which is already owned, listed, and approved.
  - **Alternatives considered**: Separate capability names with several possible providers each, which needs a selection policy and a second namespace.
- **Decision**: Withhold a plugin whose `uses` cannot be satisfied.
  - **Why**: The problem is reported before anything runs, with the name and range that are needed.
  - **Alternatives considered**: Failing at the first call, which surfaces the problem late and in the plugin's own error handling.

### Non-Goals

- Optional `uses`.
- Subscriptions, notifications, or streamed results from a provider.
- Letting a provider restrict who may use it.
- Installing a marketplace to satisfy a `uses`.
- Sharing or checking a provider's type declarations.

## Tasks

- [ ] Manifest and resolution
  - [ ] Parse and validate `provides` and `uses`
  - [ ] Resolve providers from manifests with version ranges and cycle detection
  - [ ] Withhold a plugin whose `uses` cannot be satisfied, with the diagnostic the spec requires
  - [ ] `marketplace remove` reports plugins that use what is being removed; `marketplace export` warns about a used plugin left out
- [ ] Calls between isolates
  - [ ] `tx.provide` and `tx.use`, with declaring-without-offering and offering-without-declaring as failures
  - [ ] The host call router: lazy single instance, ordering, plain-data copies, the size bound
  - [ ] Caller identity attached by the host
  - [ ] Provider failure rejects waiting calls and the next call starts it afresh; reload restarts used providers
- [ ] Approval
  - [ ] Show each used plugin, its marketplace, and its reach in the approval text
  - [ ] Record the providing marketplace and the reach shown; withhold when the marketplace changes or the reach widens
  - [ ] List the plugins that use a provider when its declaration widens
- [ ] Web and headless
  - [ ] Call delivery in the web worker runtime, with browser tests
  - [ ] Providers a headless command uses run in the same process
- [ ] Demonstration
  - [ ] Add a provider and a plugin that uses it to the demonstration marketplace

## Open Questions

- [ ] Does the time bound on a provider's synchronous run need to differ from a screen's, given that several callers may be waiting on it?

## References

- Spec: [Plugin System](../specs/plugin-system/)
- Related changes: [0052-add-the-launch-surface](./0052-add-the-launch-surface.md), [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md)
