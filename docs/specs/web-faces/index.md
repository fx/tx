# Web Faces

## Overview

This repository is itself a marketplace, the *standard marketplace*: a few ordinary plugins that make a new installation useful, among them a launcher. This spec owns what that marketplace holds, how it is published, and the copy of React it carries for web pages.

**Status.** Nothing described here is implemented yet. [Change 0095](../../changes/0095-ship-a-standard-marketplace.md) plans the marketplace and its launcher, and [Change 0096](../../changes/0096-vendor-react.md) React.

## Background

The host has no screens beyond approval and diagnostics, so a fresh installation opens on a notice that nothing claims the home screen.

Related specs: [Plugin System](../plugin-system/) owns the manifest, capabilities and approval. [Updates](../updates/) owns which commit of a marketplace is installed.

## Requirements

### The Standard Marketplace

- The repository `fx/tx` MUST be a marketplace: its manifest is `.tx/config.json` at the repository's root, and each plugin's files are under `plugins/<name>/`. `tx marketplace add fx/tx` installs it.
- Its plugins MUST be ordinary ones. They are installed, approved, withheld and removed like any other, use only the published plugin API, and get nothing from the host that another marketplace's plugin could not declare. `tx` MUST NOT install the marketplace by itself.
- The manifest MUST declare a `version` and a `tx` range. The lowest version the range admits MUST be a released one, and every plugin MUST work on it. The range MUST admit the version the repository's own build reports.
- A host change a plugin needs MUST therefore be released before the plugin uses it. The pull request that begins to use it MUST raise the range and the `version`, and MUST add to `versions` the last commit of the default branch that supports the earlier range, so an earlier `tx` is still offered that commit under [Updates: Compatible Marketplace Versions](../updates/index.md#compatible-marketplace-versions).
- An unpinned installation follows the default branch, so every merge publishes. A plugin MUST enter the manifest only once it is usable, and every later merge MUST leave it so.
- The demonstration marketplace, `plugins/demo`, is a marketplace of its own and MUST NOT be listed in this manifest.

#### Scenario: An earlier tx stays served

- **GIVEN** a running `tx` that the range on the default branch no longer admits, and that an entry of `versions` does
- **WHEN** the user adds the marketplace
- **THEN** the commit that entry names is installed, and its plugins run

### The Launcher

- The plugin `launcher` MUST claim the home screen and declare `plugins` and no other capability.
- It MUST list every plugin `tx.plugins.list` reports with an `entry`, in the order given, with its description. Typing MUST narrow the list to the plugins whose name or description contains what was typed, and Enter MUST open the chosen one.
- It MUST say so when there is nothing to list and when nothing matches.

### React

[Browser modules](../plugin-system/index.md#browser-modules) written in JSX import `react/jsx-runtime`, which a browser cannot find by itself. The marketplace carries React so that a page can offer it.

- The marketplace MUST carry React as ES modules a browser loads with no build step: `react`, `react/jsx-runtime`, `react-dom` and `react-dom/client`. They MUST share one instance of React.
- They MUST be React's production builds. The code inside each MUST be the file npm publishes, byte for byte. What is added around it MUST only turn it into an ES module: imports before it, exports after it.
- The marketplace MUST record, for each file, the package, its version, the integrity npm states for the package, the digest of the file and the names it exports. The record and the files MUST agree, and validation MUST check that without a network.
- The marketplace MUST carry the type declarations of the same modules, under the same record and with their licences kept.

## Design

### Why the Range Names Released Versions

A build made between two releases reports the version released last, so a range cannot tell it from that release. If the default branch used something not yet released, its range would either admit a `tx` that lacks it or admit no `tx` at all. Stamping the range when a release is made does not help: until then the default branch would promise what no release has.

### Why React Is Vendored

A marketplace has no package manager and no build step, under [Plugin System: Why There Are No Package Dependencies](../plugin-system/index.md#why-there-are-no-package-dependencies). A content delivery network would need the internet for a page served on the same machine, and would put a third party in it. A bundler would put a build between the source and what runs, and its output could not be compared with what npm publishes.

## Constraints

- The standard marketplace is not a catalog. It lists no other marketplace and recommends none, under [Architecture: Trust Posture](../architecture/index.md#trust-posture).

## References

- [Architecture](../architecture/)
- [Plugin System](../plugin-system/)
- [Updates](../updates/)
- [Change 0095: Ship a Standard Marketplace](../../changes/0095-ship-a-standard-marketplace.md)
- [Change 0096: Vendor React](../../changes/0096-vendor-react.md)
- [React](https://react.dev/)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-25 | Initial spec: the standard marketplace and its launcher | [0095-ship-a-standard-marketplace](../../changes/0095-ship-a-standard-marketplace.md) |
| 2026-12-25 | The marketplace carries React as ES modules, with their record and declarations | [0096-vendor-react](../../changes/0096-vendor-react.md) |
