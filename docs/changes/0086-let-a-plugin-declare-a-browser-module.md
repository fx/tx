# 0086: Let a Plugin Declare a Browser Module

## Summary

Let a manifest name a plugin's *browser module* — an ES module for an ordinary web page, loaded by whatever serves that page and never by `tx` — in a new `web` member, beside or in place of `entry`. Implements [Plugin System: Browser Modules](../specs/plugin-system/index.md#browser-modules).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0051, 0052, 0060

## Motivation

- A web page can be built from parts that plugins contribute, by whatever reads the marketplace and serves the page, a plugin that uses `listen` ([0085](./0085-let-plugins-accept-http-requests.md)) for one. A manifest has no place to say which file such a part is: `entry` is the file `tx` runs, in an isolate with no page.
- A plugin made only for a page has nothing to put in `entry`, which is required today (`crates/tx-market/src/manifest.rs:447`), so it would have to ship a screen nobody wants.
- What a marketplace declares is installed, listed, named, updated and checked by the host. A convention outside the manifest would have none of that: a reduced retrieval would not bring the files, and an update could lose them without anything noticing.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and the web MUST be tested on both, the web's in the worker harness (`crates/tx-plugin/tests/worker.rs`), the deployment tests (`crates/tx-web/tests/address.rs`) and the browser harness.
- The manifest MUST be tested accepting `entry`, `web` and both, `web` as a path and as an object with each optional member; and refusing an element with neither, an unknown member of `web`, an empty `styles`, a value of the wrong shape, and each path when it is empty, absolute, escapes the marketplace or names no regular file, with a message naming the field.
- `entry` in `tx.plugins.list` MUST be tested true and false on both targets.
- A plugin with no `entry` MUST be tested listed, approved, owning its name, claiming no home screen with `marketplace list` saying so, the diagnostic for no claim shown at startup and on F9 when no other plugin claims it, and asked for on the command line, in the window, driven and by a web address, with nothing loaded each time.
- A provider with no `entry` MUST be tested satisfying a `uses`, with every call made to it rejecting with that reason, while the caller's entry module evaluates and during a stop too, and the caller running on; not started when the caller is reloaded, with one that gained an `entry` at the same version starting on the next call of any plugin that uses it, one that was not reloaded included; one that was running and lost its `entry` answering calls until the stop has ended, then stopping with the reload and refusing the next call; and still refused when its version is outside the range.
- Reduced retrieval MUST be tested bringing the directories of the module, each style and the declarations, and an update to a commit missing one of those files MUST be tested leaving the marketplace at its earlier commit.
- Export MUST be tested writing only the manifest for a plugin with no `entry`, and the web target MUST be tested accepting that deployment.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The manifest, installation, updates, naming, the home screen, `uses`, approval and export MUST treat `web` and a missing `entry` as [Plugin System: Browser Modules](../specs/plugin-system/index.md#browser-modules) and the sections it names state.
- The demonstration marketplace MUST gain a plugin that declares only `web`.

## Design

`tx-market` makes `entry` optional and adds the browser module to `Plugin`. The directory of an entry (`crates/tx-market/src/manifest.rs:123`) becomes the set of directories of every file a plugin names, which the reduced retrieval (`crates/tx-market/src/retrieve.rs:103`) uses and export does not; the check that entries exist (`crates/tx-market/src/manifest.rs:548`) covers the same files. Everything that starts a plugin takes its entry from one place, which answers with the diagnostic when there is none.

Whether a provider has an entry is part of its definition, which is kept once for all its callers. Loading a plugin replaces the kept definition of each provider it uses, unless that provider has been loaded from the one that is kept; reloading a plugin replaces them all. When a reload changes a provider, the old definition stays in use until the stop has ended, so the running provider still answers calls during the stop. Opening a running provider whose manifest no longer has an entry shows the diagnostic, and calls still reach it until it is reloaded. A web page reads its manifests once, so a reload there finds the definitions the page holds.

A call looks at the definition first, before it is refused for any other reason or starts anything. While the caller's entry module evaluates no call reaches the host, so its isolate is given the providers without an entry when it starts and refuses those calls itself. Afterwards the host decides, because another plugin's reload may have changed the answer: a call the isolate would refuse for its arguments is still sent, without them, and rejects with the isolate's own reason only when the host does not refuse it.

### Decisions

- **One member, a path or an object.** Most modules are one file, so `"web": "ui/panel.tsx"` is enough for them. The object is there for what a page needs before it runs the module.
- **`web` beside `entry`, not a second plugin.** A plugin with a screen and a page component is one thing to install, name and approve, and the two share a provider and a version.
- **Unknown members of `web` are refused**, as they are in `capabilities` and `provides`, so a misspelt `style` is a message rather than an unstyled page.
- **The host does not interpret `styles`, `types` or `sandbox`.** They mean something only to a page. The host defines the names so that whatever serves a page finds them in one place.
- **`web` needs no approval of its own.** [Plugin System: Why a Browser Module Is Not Approved](../specs/plugin-system/index.md#why-a-browser-module-is-not-approved) gives the reason.
- **A provider without an entry satisfies `uses`.** A plugin with a screen and a browser module may need a provider only in the browser module. Refusing to run its screen for that would be wrong, and a call from the screen says exactly what is missing.

### Non-Goals

- Serving, bundling, resolving the imports of, or running a browser module: whatever serves the page does that.
- Enforcing `sandbox`, or keeping modules that share a page apart.
- Loading a browser module in the web target.
- Checking that a module's exports match its `types` or its `version`.
- Checking a running plugin's `uses` again, or changing which providers its stop covers, when another plugin's reload changes a provider it uses: as before this change, that happens when the plugin itself is opened or reloaded.

## Tasks

- [x] Shared crates and desktop: the manifest, retrieval, entry checks, updates, listing, the home screen claim, `uses`, approval, export, the refusal of a call to a provider with no `entry` in the desktop engine and in the web's worker, with worker tests, the diagnostics on the command line and in the window; the declarations, with `entry` in `tx.plugins.list` on both targets, since the web fills in the same list (`crates/tx-web/src/deployment.rs:163`); the demonstration plugin; the manual's marketplace layout, approval, provided capabilities and web deployment sections, and what it, `README.md` and `site/index.md` say a plugin starts without, which holds for the code `tx` runs. The diagnostic comes from the shared crates, so the web target shows it from here on; the next task proves it in a deployment and a browser
- [x] Web: deployment and browser tests of the diagnostic for an address or a launcher that names such a plugin

## References

- Spec: [Plugin System: Browser Modules](../specs/plugin-system/index.md#browser-modules), [Plugin System: Marketplace Manifest](../specs/plugin-system/index.md#marketplace-manifest), [Plugin System: Minimal Clone Footprint](../specs/plugin-system/index.md#minimal-clone-footprint)
- Related changes: [0051-add-marketplaces](./0051-add-marketplaces.md), [0052-add-the-launch-surface](./0052-add-the-launch-surface.md), [0060-let-plugins-provide-capabilities](./0060-let-plugins-provide-capabilities.md)
