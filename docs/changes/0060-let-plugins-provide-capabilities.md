# 0060: Let Plugins Provide Capabilities

## Summary

Let plugins build on each other: a plugin provides named functions, other plugins declare in the manifest that they use it, and the host carries calls between their isolates. Covers `provides` and `uses`, resolution from manifests, calls as plain data, caller identity, approval that shows what a provider can reach, and withholding a plugin when something it uses is missing. Implements [Plugin System: Provided Capabilities](../specs/plugin-system/index.md#provided-capabilities).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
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
- **Decision**: A provider's synchronous run keeps the same 1 second time bound as a screen's.
  - **Why**: It is the simplest compliant choice; the spec sets no other bound.
  - **Alternatives considered**: A shorter bound because several callers may be waiting, which the spec does not ask for.
- **Decision**: Bound the arguments of one call, and its result, to 1 MiB each, measured as the JSON text that crosses the host. A call over the bound rejects in the caller, naming the provider and function; a result over it rejects the call the same way.
  - **Why**: It matches the bound on a clipboard write and on a program's collected output, and is far above what a call that carries data rather than files needs.
  - **Alternatives considered**: No bound, which lets one plugin exhaust another's memory through the host.
- **Decision**: Plain data in a call is what JSON carries exactly: the values [Config: Reading and Writing](../specs/config/index.md#reading-and-writing) accepts for storage, less negative zero and any string or key holding an unpaired surrogate, which JSON between the isolates and the host also cannot carry. An argument or a result holding anything else — `undefined` inside it, `NaN`, an infinity, `-0`, or an unpaired surrogate in a string or a key — rejects the call, naming the path and what JSON cannot carry. A function that returns nothing still answers `undefined`, and a rejection's message has any unpaired surrogate replaced so that it always arrives. The host parses floating-point numbers with full precision, so every number that crosses arrives with the same value.
  - **Why**: The host carries calls as JSON, which would turn these values into something else without the caller or the provider noticing; the spec requires a copy or a rejection.
  - **Alternatives considered**: Encoding the values JSON lacks with markers and decoding them on the other side, which needs an escape for objects that already use a marker key and a decoder at every crossing, for values a provider can as easily avoid.
- **Decision**: Bound the nesting of each argument of a call, and of its result, to 64 levels of arrays and objects. A deeper value rejects the call, naming the bound, and the copy stops descending at the bound rather than walking the rest. A request list the desktop host cannot read fails the plugin with a diagnostic instead of being dropped.
  - **Why**: The host parses what crosses as JSON with a nesting limit of 128, and a call's envelope adds up to five levels on the web; 64 leaves room for that and for any later envelope, is far deeper than data a call carries, and keeps the copy well inside the isolate's stack. A list the host cannot read used to be discarded whole, so calls and dialogs waiting in it never settled.
  - **Alternatives considered**: Raising the parser's limit, which moves the cliff without removing it and lets one plugin make the host recurse as deep as the bytes allow.
- **Decision**: A value that throws while it crosses the host — through a getter, a proxy trap, a revoked proxy or a promise whose `constructor` throws — rejects only the call it belongs to. An argument rejects the call in the caller with what the caller's value threw; a result rejects the call naming what was thrown, and the provider keeps running for its other callers.
  - **Why**: Copying runs code the plugin wrote, so it can throw on either side; letting that end the provider would let one caller stop every other caller's calls.
  - **Alternatives considered**: Failing the provider, which hands any caller a way to stop it.
- **Decision**: The host keeps one router per process. It starts a provider on the first call that reaches it, hands a plugin that is already running to anything else that opens it, and delivers calls, answers and settlements in rounds. After 1024 rounds without settling it yields and asks the shell to wake it again.
  - **Why**: One instance per plugin, ordered delivery and a host that keeps responding while two plugins call each other without end.
  - **Alternatives considered**: An instance per caller, which the spec forbids.
- **Decision**: Reloading a plugin fails the running instances of every provider it uses, directly or in turn, and they start afresh on their next call rather than at once.
  - **Why**: It satisfies the spec with the same lazy start every provider already has.
  - **Alternatives considered**: Restarting them eagerly, which loads plugins nothing has called.
- **Decision**: The router reads the requests a plugin made as soon as it has run that plugin — to settle a promise, to answer a call or to resume it — and queues its calls then, so calls reach a provider in the order they were made across every caller, not in the order the router visits the callers.
  - **Why**: The spec orders delivery by when a call was made; visiting the callers in a fixed order let a caller that is visited first overtake an earlier call from another.
  - **Alternatives considered**: Stamping each call with a sequence number, which cannot order calls the router has not yet read.
- **Decision**: The router keeps, for each plugin, the definition it was last started from, and a reload sets it for the reloaded plugin and for every provider that plugin reaches, since the reload starts them afresh. A user that starts and reaches a provider already running sets nothing for that provider. A provider that fails starts afresh from that definition, not from the one its caller was launched with.
  - **Why**: A provider reloaded on its own and then failing would otherwise restart as the edited-away source with the approval it had before the reload, and a provider merely reached by a later user would otherwise restart as that user's copy of it, which nobody loaded.
  - **Alternatives considered**: Refreshing every caller's launched definition on a reload, which rewrites plugins the reload must not disturb.
- **Decision**: A provider that is withheld is named in its user's diagnostic with the remedy "open it to approve it"; a provider that cannot run is named with its own diagnostic, nested.
  - **Why**: Each diagnostic then names what is needed, what was found and the remedy, as the spec requires.
  - **Alternatives considered**: One flat message for every unsatisfied `uses`, which hides which link in a chain is broken.
- **Decision**: Approval records, for each used name, the providing marketplace and the union of what the provider reaches through every provider below it. A `uses` that is unsatisfied when approval is given is not recorded. A user of a widened provider is listed, and updated when the widening is approved, only when its record already names that provider's marketplace for the name; "(new)" marks a used plugin only for a plugin that was approved before.
  - **Why**: A user whose record names another marketplace, or nothing, is withheld by its own comparison and must be approved on its own.
  - **Alternatives considered**: Updating every user of the name, which would approve a marketplace takeover silently.
- **Decision**: An entry of an approval record that this `tx` cannot read — such as one in the shape the record had before `uses` was recorded — approves nothing: its plugin is treated as never approved, so it is withheld and asks again when it declares a capability or a `uses` and runs as before when it declares neither, the other entries are read as usual, and the next write of the record drops it. A record that is not a JSON object with a `plugins` object is still unreadable as a whole and is never overwritten.
  - **Why**: The record gained the `uses` member here, and an entry this `tx` cannot read must not refuse every plugin of the marketplace or keep its approvals from being written. `tx` 3 is unreleased, so no older shape is translated.
  - **Alternatives considered**: Reading the older shape, which is compatibility code for a format no release wrote. Keeping an unreadable entry until its plugin is approved again, which would make the record hold something other than approvals.
- **Decision**: Resolution assesses each plugin once and shares the result, and the launched plugin shares each provider it reaches rather than copying it, so resolving, approving and launching take work proportional to the plugins and their `uses`, however the declarations branch and join.
  - **Why**: Plugins that use the same providers form a graph whose paths multiply with its depth; walking every path lets one crafted marketplace hang adding, listing or launching.
  - **Alternatives considered**: A limit on how many plugins one plugin may reach, which the spec does not set.
- **Decision**: `provides` accepts only `version`, and every key of `uses` must be a plugin name.
  - **Why**: The spec makes any other shape invalid; refusing unknown members keeps a later member from being silently ignored.
  - **Alternatives considered**: Ignoring unknown members.
- **Decision**: What `tx.use` returns answers every string key with a function except `then`, and `then` and every symbol key with nothing, so it is never mistaken for a promise or an iterator: `await tx.use("words")` gives back the same value instead of sending `then` to the provider. `then` is therefore reserved: a provider may offer a function by that name, but no caller can reach it through `tx.use`. `provides` declares only a version, not function names, so this is documented rather than checked against the manifest.
  - **Why**: The spec gives it a function for every name called on it, and a value with a callable `then` is a thenable to `await`, which called it with two functions; those are not plain data, so the call was refused and the plugin failed.
  - **Alternatives considered**: A fixed list of functions read from the provider, which would need the provider loaded. Refusing `then` in `tx.provide`, which would fail a provider for a name nothing could call anyway.
- **Decision**: The members of `tx` that show something are refused only while a provider's function runs synchronously for a call; the provider's screen, when it has one, is unaffected.
  - **Why**: A provider that also has a screen is the same instance, and its screen must keep working.
  - **Alternatives considered**: Refusing them for a plugin that provides anything, which breaks a provider with a screen.
- **Decision**: A call through `tx.use` made while the caller's entry module evaluates is delivered once evaluation has finished, as before. When evaluation is stuck awaiting it — pending, with no host capability outstanding — every call not yet delivered rejects with "tx.use is answered only after the plugin's entry module has evaluated; await a provider from a command, a key or a view", is taken out of the plugin's requests so it can never be delivered, and evaluation continues; a module that catches the rejection still mounts. If it is stuck again before a host capability completes, it fails to load as an entry module that never finishes, so a module cannot spin on refusals. The host capabilities keep working during evaluation, on both targets alike.
  - **Why**: The router delivers calls only to and from plugins that have started, and a plugin has not started until its entry module has evaluated, so awaiting a provider there was never answered and the plugin failed to load with an error that named nothing it did. A call made at load and not awaited, such as the demo `wordcount`'s greeting, was answered after start and keeps working.
  - **Alternatives considered**: Routing calls made during start-up, which would have the engine hand the router an isolate whose evaluation is still pending, pump the router while it evaluates within the same time bound, and change the worker's start-up protocol on the web; it touches every engine and both targets for a pattern a command, a key or a view already serves, and remains open as a later change. Refusing every call made during evaluation, which would break a call made at load and not awaited, such as `wordcount`'s greeting.

### Non-Goals

- Optional `uses`.
- Subscriptions, notifications, or streamed results from a provider.
- Letting a provider restrict who may use it.
- Installing a marketplace to satisfy a `uses`.
- Sharing or checking a provider's type declarations.

## Tasks

- [x] Manifest and resolution
  - [x] Parse and validate `provides` and `uses`
  - [x] Resolve providers from manifests with version ranges and cycle detection
  - [x] Withhold a plugin whose `uses` cannot be satisfied, with the diagnostic the spec requires
  - [x] `marketplace remove` reports plugins that use what is being removed; `marketplace export` warns about a used plugin left out
- [x] Calls between isolates
  - [x] `tx.provide` and `tx.use`, with declaring-without-offering and offering-without-declaring as failures
  - [x] The host call router: lazy single instance, ordering, plain-data copies, the size bound
  - [x] Caller identity attached by the host
  - [x] Provider failure rejects waiting calls and the next call starts it afresh; reload restarts used providers
- [x] Approval
  - [x] Show each used plugin, its marketplace, and its reach in the approval text
  - [x] Record the providing marketplace and the reach shown; withhold when the marketplace changes or the reach widens
  - [x] List the plugins that use a provider when its declaration widens
- [x] Web and headless
  - [x] Call delivery in the web worker runtime, with browser tests
  - [x] Providers a headless command uses run in the same process
- [x] Demonstration
  - [x] Add a provider and a plugin that uses it to the demonstration marketplace

## Open Questions

- [x] Does the time bound on a provider's synchronous run need to differ from a screen's, given that several callers may be waiting on it? Resolved: no; it keeps the same 1 second bound (see Decisions).

## References

- Spec: [Plugin System](../specs/plugin-system/)
- Related changes: [0052-add-the-launch-surface](./0052-add-the-launch-surface.md), [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md)
