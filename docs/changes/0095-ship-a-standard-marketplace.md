# 0095: Ship a Standard Marketplace

## Summary

Make this repository a marketplace that `tx marketplace add fx/tx` installs, with a launcher as its first plugin, and have the notice of a fresh installation name that command. Implements [Web Faces: The Standard Marketplace](../specs/web-faces/index.md#the-standard-marketplace) and [Web Faces: The Launcher](../specs/web-faces/index.md#the-launcher).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0052, 0086

## Motivation

- A fresh installation opens on a notice that no plugin claims the home screen, and says nothing about where one that does could come from.
- The only launcher in the repository belongs to the demonstration marketplace, beside plugins that exist to exercise the host.
- Plugins the project maintains for everyday use have no home, and no rule for which `tx` they may count on.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. The launcher MUST be tested through the driver: the order of its list, a plugin with no `entry` left out, narrowing by name and by description, nothing installed besides it, nothing matching, and Enter opening the chosen plugin.
- The notice MUST be tested through the driver on the desktop, and the web's MUST be tested unchanged in the browser harness.
- A test MUST hold the root manifest valid, its range admitting the workspace's version, and each of its plugins outside `plugins/demo`.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The marketplace and the launcher MUST behave as [Web Faces](../specs/web-faces/) states.
- The desktop's notice MUST read as [Architecture: Application Shell](../specs/architecture/index.md#application-shell) states.

## Design

The root manifest lists `launcher` alone, with `plugins/launcher/index.ts` as its `entry`. The directory gets a `tsconfig.json` like the demonstration's, so `check:types` covers it, and its files are classified in `lint/files.toml`. The notice is a text in `tx-ui` (`crates/tx-ui/src/session.rs:139`), beside the web's (`crates/tx-ui/src/session.rs:149`).

### Decisions

- **The repository is the marketplace.** A second repository would need its own copy of the declarations, the lint rules and the tests that drive a built `tx`, and a change to the plugin API could not be tried against these plugins before it merges.
- **Not installed by default.** Installing it without being asked would make the host contact a remote no one named, and give these plugins a standing no other plugin can have.
- **The range names released versions.** [Web Faces: Why the Range Names Released Versions](../specs/web-faces/index.md#why-the-range-names-released-versions) gives the reason.
- **The demonstration keeps its launcher.** It shows the `plugins` capability on both targets with nothing else installed. Whoever installs both marketplaces has one plugin named `launcher`, decided by [Plugin System: Plugin Names](../specs/plugin-system/index.md#plugin-names).
- **The web's notice stays as it is.** Whoever opens a deployment cannot add a marketplace to it, so a command there would be advice they cannot follow.
- **Typing narrows as in every select.** The filter's terms are separated by spaces, and a plugin stays when each is found in its name or its description, in any order and ignoring case. The launcher uses the host's select for this, so the same keys and the same matching work everywhere, from one implementation.
- **The launcher leaves itself out of its list.** Listing it would offer the screen already shown, and there would never be nothing to list.

### Non-Goals

- Choosing between several plugins that claim the home screen.
- Installing, updating or approving a marketplace from the launcher.
- Pinning or remembering plugins in the launcher.

## Tasks

- [x] Standard marketplace, one pull request: the root manifest and the test that holds it; `plugins/launcher` with its driven tests; the desktop notice; the manual's account of the marketplace, the launcher and the notice, and the README's first steps

## References

- Spec: [Web Faces](../specs/web-faces/), [Architecture: Application Shell](../specs/architecture/index.md#application-shell), [Plugin System: Home Screen](../specs/plugin-system/index.md#home-screen), [Plugin System: Marketplace Compatibility](../specs/plugin-system/index.md#marketplace-compatibility)
- Related changes: [0052-add-the-launch-surface](./0052-add-the-launch-surface.md), [0086-let-a-plugin-declare-a-browser-module](./0086-let-a-plugin-declare-a-browser-module.md)
