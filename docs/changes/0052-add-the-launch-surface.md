# 0052: Add the Launch Surface

## Summary

Give `tx` its two ways in: the command line that resolves a name to a host command or a plugin and runs plugin commands headless, and the application shell, which opens on the plugin that claims the home screen and switches between plugins. Implements [Architecture: Command Line](../specs/architecture/index.md#command-line), [Application Shell](../specs/architecture/index.md#application-shell) and [Plugin System: Plugin Commands](../specs/plugin-system/index.md#plugin-commands).

**Spec:** [Architecture](../specs/architecture/)
**Status:** complete
**Depends On:** 0049, 0050, 0051

## Motivation

- `tx` has a command line: host commands, and plugin commands that scripts and other programs run. Neither exists in the prototype, which opened one plugin given as a path.
- The application has no screen of its own to open on. It needs the rule that gives the home screen to a plugin, and something to show when no plugin claims it.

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

[Architecture: Command Line](../specs/architecture/index.md#command-line), [Application Shell](../specs/architecture/index.md#application-shell) and [Plugin System: Plugin Commands](../specs/plugin-system/index.md#plugin-commands) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The headless path MUST NOT link against or initialise anything that needs a display. CI MUST run the headless tests in an environment with no display server.
- A plugin command MUST run in the same runtime and isolate as a screen, through the interface from [0048](./0048-run-plugins-in-an-isolate.md).
- Standard input MUST be delivered as it arrives, and an interrupt from the terminal MUST end the process leaving the terminal usable.
- Which plugin has the home screen MUST be computed in `tx-market` from manifests, beside name ownership, as [Plugin System: Home Screen](../specs/plugin-system/index.md#home-screen) defines. The host MUST NOT draw a launcher of its own; with no claim it shows the diagnostic the Architecture spec requires. The `plugins` capability a launcher needs arrives with [0053](./0053-grant-declared-capabilities.md).
- The reserved keys MUST be bound as [Architecture: Application Shell](../specs/architecture/index.md#application-shell) records them, in one place both targets share.
- Refused plugins MUST be shown through the failure screen path from [0049](./0049-render-the-ui-tree.md); the approval screen itself arrives with [0053](./0053-grant-declared-capabilities.md).
- On the web, plugin names and the home screen claim MUST be resolved from the deployment's marketplaces, read and validated by the same `tx-market` code the desktop uses, as [Plugin System: Web Deployments](../specs/plugin-system/index.md#web-deployments) requires. This is where the web target first loads a marketplace rather than a single bundled plugin.

#### Scenario: Headless without a display

- **GIVEN** a CI job with no display server and an installed fixture plugin that offers a command
- **WHEN** the job runs `tx <plugin>` and `tx marketplace list`
- **THEN** both succeed and nothing attempted to open a window

## Design

### Approach

`tx-cli` resolves the first argument against the root options, the host commands, and the names [0051](./0051-add-marketplaces.md) derives from manifests, then either runs a host command, runs the named plugin's command headless, or starts the shell on that plugin's screen. The shell keeps one runtime per opened plugin for the session, shows one at a time, and intercepts the reserved keys before anything is delivered.

### Decisions

- **Decision**: Give the home screen to a plugin and draw no launcher in the host.
  - **Why**: A launcher is a feature. The host stays a surface, and the first claim is decidable from manifests with nothing to store.
  - **Alternatives considered**: A host-drawn launcher, which would be the one screen no plugin could replace.
- **Decision**: A marketplace whose manifest cannot be read or is invalid owns no name and makes no home screen claim, on the desktop and on the web alike, and the marketplaces after it are read as usual. When a requested name resolves to no plugin, the diagnostic names every such marketplace and what is wrong with it, since it may be the one offering the name.
  - **Why**: [Plugin System: Marketplace Management](../specs/plugin-system/index.md#marketplace-management) requires a broken marketplace to be reported when one of its plugins is asked for and to affect no other marketplace. Which plugins it offers cannot be read, so an unknown name is the only point at which it can be reported. The web follows the same `tx-market` rule, which reverses the web target of [0050](./0050-add-the-web-target.md), where the first manifest that could not be read refused every plugin after it.
- **Decision**: The headless path never initialises the renderer, and it runs, and is tested in CI, with no display server, as [Architecture: Command Line](../specs/architecture/index.md#scenario-host-commands-need-no-display) requires. The single `tx` executable the [Architecture](../specs/architecture/index.md) requires still links `libxcb`, `libxkbcommon` and `libxkbcommon-x11` dynamically; they load without a display server. `libwayland` is already loaded at run time.
  - **Why**: `xkbcommon` 0.8, a direct dependency of `gpui_platform_linux` under both its `x11` and `wayland` features, links those libraries unconditionally and has no option to load them at run time. Removing them would mean patching or forking gpui's platform crate, so the requirement that the headless path not link against anything that needs a display is met as never initialising it. The linking stays a recorded limitation for the maintainer, and the package must declare these libraries as dependencies ([0059](./0059-release-3-0-0.md)).

### Non-Goals

- Working capabilities and the approval screen ([0053](./0053-grant-declared-capabilities.md)).
- A declarative argument description for commands, which the Plugin System spec leaves open.
- The web address form, done in [0050](./0050-add-the-web-target.md).
- Managing marketplaces inside the application.

## Tasks

- [x] Command-line resolution
  - [x] Root options, host command names, plugin names, and unknown commands
  - [x] Root usage listing host commands and installed plugins with descriptions
  - [x] Exit status mapping
- [x] Headless plugin commands
  - [x] Run a command with arguments, working directory, terminal facts, incremental input, and ordered output
  - [x] Exit status from the returned value; failures on standard error
  - [x] Tests that run with no display server
- [x] Home screen and switching
  - [x] Resolve the home screen claim; show the no-claim diagnostic with the reserved keys
  - [x] Open, return, keep state for the session, and reload
- [x] Opening a screen from the command line
  - [x] `tx <plugin> [arguments]` for a screen-only plugin
  - [x] A command handing over to its screen
- [x] Marketplaces on the web
  - [x] Read the deployment's marketplace index and manifests and validate them with `tx-market`
  - [x] Resolve names and the home screen claim from them and open a plugin by address, with a browser test

## Open Questions

- [x] Does a plugin left for the home screen keep running for the whole session? The spec says its state is kept; whether it may be suspended is open in the Architecture spec.
  - **Decision (2026-12-13)**: A plugin left for the home screen keeps its isolate running for the whole session. It is not suspended; it is only no longer asked for views. Keeping it running is what keeps its state exactly as it was left, with nothing to save or restore, and a plugin that is not shown costs only its memory, since it is asked for nothing until it is shown again.

## References

- Spec: [Architecture](../specs/architecture/)
- Related changes: [0049-render-the-ui-tree](./0049-render-the-ui-tree.md), [0050-add-the-web-target](./0050-add-the-web-target.md), [0051-add-marketplaces](./0051-add-marketplaces.md)
