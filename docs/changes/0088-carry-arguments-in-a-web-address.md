# 0088: Carry Arguments in a Web Address

## Summary

Let a web address give arguments to the plugin it names, as repeated `arg` parameters: `?plugin=notes&arg=open&arg=42` opens `notes` on the web as `tx notes open 42` opens its screen on the desktop. Implements the address rules in [Architecture: Web Target](../specs/architecture/index.md#web-target).

**Spec:** [Architecture](../specs/architecture/)
**Status:** complete
**Depends On:** 0050

## Motivation

- On the desktop `tx <plugin> [arguments]` opens a screen on a particular note, file or query. On the web the same plugin can only be opened at its start, so nothing inside it can be bookmarked or shared.
- The rule against it guarded against a link steering a plugin the user has approved. A link can already open any plugin of a deployment, and what a plugin may do is what was approved for it, whoever wrote the link.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, in the deployment tests (`crates/tx-web/tests/address.rs`) and the browser harness (`crates/tx-browser/src/scenarios.rs`).
- Addresses MUST be tested with no argument, one, several in order, an empty one, an `arg` with no `=`, percent-escapes, `+`, text outside ASCII, an argument that looks like an option, `arg` before `plugin`, and `arg` with no `plugin`.
- A withheld plugin MUST be tested showing its approval first and then opening with the arguments, and a reload with F8, of the plugin and of the approval request, MUST be tested keeping them. Going back to a screen that was opened from an address MUST be tested showing it as it was left, with no second call of `open`, and a plugin first opened from a launcher MUST be tested getting no arguments.
- A plugin opened with arguments MUST be tested still refused a clipboard write and `tx.browse` in `open`.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The web target MUST read arguments from an address and hand them over as [Architecture: Web Target](../specs/architecture/index.md#web-target) states.

## Design

`crates/tx-web/src/address.rs` reads one parameter today and gains the list of the others by the same decoding. A launch already carries arguments (`crates/tx-ui/src/session.rs:60`) and gives them to `open` each time the plugin starts, a reload included (`crates/tx-ui/src/session.rs:628`), so for a plugin that may run the web fills in a field it leaves empty now.

A withheld plugin has no launch yet: the address gives an approval request (`crates/tx-web/src/deployment.rs:261`), and approving it opens the plugin again by name alone (`crates/tx-ui/src/sessions.rs:284`). The request therefore carries the arguments it was asked for with, the launch approval makes takes them from it, and reloading the request, which asks for the plugin by name too (`crates/tx-ui/src/sessions.rs:293`), keeps them. They belong to that one opening: `tx.plugins.open` and a request it leads to carry none.

A reload can itself find the plugin withheld, when its declaration has widened meanwhile. The reload has then stopped the plugin's session, but approving showed that session instead of starting the plugin, so it neither ran the new code nor called `open`. A session a reload stopped is therefore remembered as stopped, and the plugin's next opening starts it afresh, with the arguments of that opening. The reload's stop has already ended the providers the plugin uses, so this opening ends none: one that another plugin has called since goes on running, with its calls, and one that does not run is started, at its first call, from the manifest read for this opening. For the home plugin that next opening asks for its approval again rather than using the launch made when `tx` started. A kept session no reload stopped is still shown as it was left, with the reach it was loaded with.

### Decisions

- **Reverse the earlier rule.** [Architecture: Why an Address May Carry Arguments](../specs/architecture/index.md#why-an-address-may-carry-arguments) gives the reason.
- **One `arg` for each argument.** A command line is a list of strings, and this is the form of one that needs no quoting rules. A single parameter split at spaces would need them, and free parameter names would make `tx` parse what belongs to the plugin.
- **The query, not the fragment.** The plugin's name is already there, and one address should have one place that says what opens.
- **No confirmation.** The host could show the arguments and not what they mean, so the user would be asked a question they cannot answer.

### Non-Goals

- A plugin reading or changing the page's address while it runs.
- Arguments for the home screen or through `tx.plugins.open`.

## Tasks

- [x] Web: read `arg` from the address and open with the arguments, through an approval request too, with deployment and browser tests; the manual's account of web addresses, saying that whoever wrote a link chose its arguments, so a plugin should show what they name rather than act on them

## References

- Spec: [Architecture: Web Target](../specs/architecture/index.md#web-target), [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture), [UI: Screens](../specs/ui/index.md#screens)
- Related changes: [0050-add-the-web-target](./0050-add-the-web-target.md)
