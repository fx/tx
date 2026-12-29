# Documentation

## Specs

| Spec | Description | Status |
|------|-------------|--------|
| [Architecture](specs/architecture/) | Product shape, command line, application shell, driving without a window and tracing the window, platforms and distribution, state ownership, trust posture, and development and release conventions of tx. | active |
| [Config](specs/config/) | The per-user settings document, plugin storage kept one file per key, and the storage capability scoped to one plugin, on the desktop and in the browser. | active |
| [Dialogs](specs/dialogs/) | Host-owned select and input dialogs as promise forms and description nodes, covering type-to-filter, a bounded viewport, sub-dialog columns, per-column multi-select, user-provided options, and the Norton Commander presentation. | active |
| [Grid](specs/grid/) | Aligned cell layout as a description node, a row-selecting node with row actions, and printing from headless commands, in table and flowed presentations. | active |
| [Plugin System](specs/plugin-system/) | Isolated TypeScript plugins, the tx plugin API, waiting, headless commands, declared capabilities and approval, origin lists or any origin, remote pictures, streamed responses, accepting HTTP requests, reading installed marketplaces, browser modules, playing sound, capabilities plugins provide to each other, the home screen claim, and marketplaces with their manifest, management, compatibility, and web deployments. | active |
| [Theming](specs/theming/) | Named appearance variables, the highlights laid over the screen, the default Norton Commander theme, greyscale but for the colours of state, and its canvas colours, and colour enablement for printed output. | active |
| [UI](specs/ui/) | The screen contract and description vocabulary plugins return, drawing, the spinner, cell layout, keys and focus routing, pasting into a screen, pointer input, links, selection and copying, images sized by their proportions and loaded from the network, and the failure screen. | active |
| [Updates](specs/updates/) | User-invoked updating of marketplaces and the executable, with version labels, pins, compatible-version selection, updates an approved plugin asks for, and automatic checking prohibited. | active |
| [Web Faces](specs/web-faces/) | The standard marketplace this repository publishes, its launcher, and its server that shows plugins' browser modules as web pages, with addresses, the page, the modules and the global tx a face is given, requests with the server's credentials, updates, and trust. | active |

## Changes

| # | Change | Spec | Status | Depends On |
|---|--------|------|--------|------------|
| 0047 | [Bootstrap the v3 Host](changes/0047-bootstrap-the-v3-host.md) | [Architecture](specs/architecture/) | complete | — |
| 0048 | [Run Plugins in an Isolate](changes/0048-run-plugins-in-an-isolate.md) | [Plugin System](specs/plugin-system/) | complete | 0047 |
| 0049 | [Render the UI Tree](changes/0049-render-the-ui-tree.md) | [UI](specs/ui/) | complete | 0047, 0048 |
| 0050 | [Add the Web Target](changes/0050-add-the-web-target.md) | [Architecture](specs/architecture/) | complete | 0049 |
| 0051 | [Add Marketplaces](changes/0051-add-marketplaces.md) | [Plugin System](specs/plugin-system/) | complete | 0047 |
| 0052 | [Add the Launch Surface](changes/0052-add-the-launch-surface.md) | [Architecture](specs/architecture/) | complete | 0049, 0050, 0051 |
| 0053 | [Grant Declared Capabilities](changes/0053-grant-declared-capabilities.md) | [Plugin System](specs/plugin-system/) | complete | 0048, 0050, 0051, 0052 |
| 0054 | [Add Plugin Storage](changes/0054-add-plugin-storage.md) | [Config](specs/config/) | complete | 0053 |
| 0055 | [Theme the Application](changes/0055-theme-the-application.md) | [Theming](specs/theming/) | complete | 0049 |
| 0056 | [Add Select and Input Nodes](changes/0056-add-select-and-input-nodes.md) | [Dialogs](specs/dialogs/) | complete | 0049, 0055 |
| 0057 | [Add Grid Nodes and Printing](changes/0057-add-grid-nodes-and-printing.md) | [Grid](specs/grid/) | complete | 0052, 0055, 0056 |
| 0058 | [Add Updates](changes/0058-add-updates.md) | [Updates](specs/updates/) | complete | 0051, 0053 |
| 0059 | [Release 3.0.0](changes/0059-release-3-0-0.md) | [Architecture](specs/architecture/) | draft | 0047, 0048, 0049, 0050, 0051, 0052, 0053, 0054, 0055, 0056, 0057, 0058, 0060, 0061, 0062, 0063, 0064, 0065, 0066, 0067, 0068, 0069, 0070, 0071, 0072, 0073, 0074, 0075 |
| 0060 | [Let Plugins Provide Capabilities](changes/0060-let-plugins-provide-capabilities.md) | [Plugin System](specs/plugin-system/) | complete | 0052, 0053 |
| 0061 | [Draw Shapes and Layers](changes/0061-draw-shapes-and-layers.md) | [UI](specs/ui/) | complete | 0049, 0050, 0055 |
| 0062 | [Deliver Pointer Events](changes/0062-deliver-pointer-events.md) | [UI](specs/ui/) | complete | 0053, 0056, 0061 |
| 0063 | [Select and Copy Text](changes/0063-select-and-copy-text.md) | [UI](specs/ui/) | complete | 0061, 0062 |
| 0064 | [Move Plugin Storage Out of the Document](changes/0064-move-plugin-storage-out-of-the-document.md) | [Config](specs/config/) | complete | 0050, 0054 |
| 0065 | [Stream Fetch Responses](changes/0065-stream-fetch-responses.md) | [Plugin System](specs/plugin-system/) | complete | 0050, 0053, 0066 |
| 0066 | [Let Plugins Sleep](changes/0066-let-plugins-sleep.md) | [Plugin System](specs/plugin-system/) | complete | 0048, 0050 |
| 0067 | [Draw a Spinner](changes/0067-draw-a-spinner.md) | [UI](specs/ui/) | complete | 0049, 0061, 0063 |
| 0068 | [Paste Into Screens](changes/0068-paste-into-screens.md) | [UI](specs/ui/) | complete | 0050, 0056, 0063 |
| 0069 | [Open Links on Nodes](changes/0069-open-links-on-nodes.md) | [UI](specs/ui/) | complete | 0062 |
| 0070 | [Let Plugins Open Addresses](changes/0070-let-plugins-open-addresses.md) | [Plugin System](specs/plugin-system/) | complete | 0069 |
| 0071 | [Size Images by Their Proportions](changes/0071-size-images-by-their-proportions.md) | [UI](specs/ui/) | complete | 0049 |
| 0072 | [Show Remote Images](changes/0072-show-remote-images.md) | [UI](specs/ui/) | complete | 0069, 0071, 0073 |
| 0073 | [Let a Plugin Allow Any Origin](changes/0073-let-a-plugin-allow-any-origin.md) | [Plugin System](specs/plugin-system/) | complete | 0053, 0065 |
| 0074 | [Give Plugins a Stop Notice](changes/0074-give-plugins-a-stop-notice.md) | [Plugin System](specs/plugin-system/) | complete | 0050, 0060, 0064, 0066 |
| 0075 | [Drive tx Without a Window](changes/0075-drive-tx-without-a-window.md) | [Architecture](specs/architecture/) | complete | 0047, 0048, 0049, 0050, 0052, 0053, 0054, 0061, 0062, 0063, 0064, 0065, 0068, 0069, 0070, 0071, 0072, 0073, 0074 |
| 0076 | [Pass Bytes to Exec Stdin](changes/0076-pass-bytes-to-exec-stdin.md) | [Plugin System](specs/plugin-system/) | complete | 0053 |
| 0077 | [Spawn Running Programs](changes/0077-spawn-running-programs.md) | [Plugin System](specs/plugin-system/) | complete | 0053, 0076 |
| 0078 | [Play Audio](changes/0078-play-audio.md) | [Plugin System](specs/plugin-system/) | complete | 0053, 0077 |
| 0079 | [Share the Desktop Audio Output](changes/0079-share-the-desktop-audio-output.md) | [Plugin System](specs/plugin-system/) | complete | 0078 |
| 0080 | [Pass Bytes to the Host as Bytes](changes/0080-pass-bytes-to-the-host-as-bytes.md) | [Plugin System](specs/plugin-system/) | complete | 0076, 0077, 0078 |
| 0081 | [Pass Bytes to the Page as Bytes](changes/0081-pass-bytes-to-the-page-as-bytes.md) | [Plugin System](specs/plugin-system/) | complete | 0080 |
| 0082 | [Configure Plugin Bounds](changes/0082-configure-plugin-bounds.md) | [Plugin System](specs/plugin-system/) | complete | 0048, 0053 |
| 0083 | [Deliver the Mouse Wheel](changes/0083-deliver-the-mouse-wheel.md) | [UI](specs/ui/) | complete | 0062 |
| 0084 | [Slow a Stream to Its Reader](changes/0084-slow-a-stream-to-its-reader.md) | [Plugin System](specs/plugin-system/) | complete | 0065 |
| 0085 | [Let Plugins Accept HTTP Requests](changes/0085-let-plugins-accept-http-requests.md) | [Plugin System](specs/plugin-system/) | complete | 0053, 0074, 0084 |
| 0086 | [Let a Plugin Declare a Browser Module](changes/0086-let-a-plugin-declare-a-browser-module.md) | [Plugin System](specs/plugin-system/) | complete | 0051, 0052, 0060 |
| 0087 | [Read Installed Marketplaces](changes/0087-read-installed-marketplaces.md) | [Plugin System](specs/plugin-system/) | complete | 0058, 0086 |
| 0088 | [Carry Arguments in a Web Address](changes/0088-carry-arguments-in-a-web-address.md) | [Architecture](specs/architecture/) | complete | 0050 |
| 0089 | [Update a Marketplace From a Plugin](changes/0089-update-a-marketplace-from-a-plugin.md) | [Updates](specs/updates/) | complete | 0087 |
| 0090 | [Compress Answers](changes/0090-compress-answers.md) | [Plugin System](specs/plugin-system/) | complete | 0085 |
| 0091 | [Deliver Waiting Results Before Asking Again](changes/0091-deliver-waiting-results-before-asking-again.md) | [UI](specs/ui/) | complete | 0065, 0075 |
| 0092 | [Reuse an Unchanged View](changes/0092-reuse-an-unchanged-view.md) | [UI](specs/ui/) | complete | 0091 |
| 0093 | [Bound the Chunks a Stream Holds](changes/0093-bound-the-chunks-a-stream-holds.md) | [Plugin System](specs/plugin-system/) | complete | 0084, 0085 |
| 0094 | [Narrow a Request to Given Origins](changes/0094-narrow-a-request-to-given-origins.md) | [Plugin System](specs/plugin-system/) | complete | 0065, 0073 |
| 0095 | [Ship a Standard Marketplace](changes/0095-ship-a-standard-marketplace.md) | [Web Faces](specs/web-faces/) | complete | 0052, 0086 |
| 0096 | [Vendor React](changes/0096-vendor-react.md) | [Web Faces](specs/web-faces/) | complete | 0095 |
| 0097 | [Serve Web Faces](changes/0097-serve-web-faces.md) | [Web Faces](specs/web-faces/) | complete | 0085, 0086, 0087, 0090, 0095, 0096 |
| 0098 | [Relay Requests of Web Faces](changes/0098-relay-requests-of-web-faces.md) | [Web Faces](specs/web-faces/) | complete | 0094, 0097 |
| 0099 | [Keep Open Pages Current](changes/0099-keep-open-pages-current.md) | [Web Faces](specs/web-faces/) | complete | 0097, 0098 |
| 0100 | [Find and Write Faces](changes/0100-find-and-write-faces.md) | [Web Faces](specs/web-faces/) | complete | 0095, 0096, 0098, 0099 |
| 0101 | [Select Past Unknown Capabilities](changes/0101-select-past-unknown-capabilities.md) | [Updates](specs/updates/) | complete | 0058 |
| 0102 | [Bound a Run by What It Computes](changes/0102-bound-a-run-by-what-it-computes.md) | [Plugin System](specs/plugin-system/) | complete | 0048 |
| 0103 | [Say Why Live Updates Are Off](changes/0103-say-why-live-updates-are-off.md) | [Web Faces](specs/web-faces/) | complete | 0099 |
| 0104 | [Let a Face Declare Its Own Uses](changes/0104-let-a-face-declare-its-own-uses.md) | [Plugin System](specs/plugin-system/) | complete | 0060, 0086, 0087, 0097 |
| 0105 | [Load Once When a Watch Opens](changes/0105-load-once-when-a-watch-opens.md) | [Web Faces](specs/web-faces/) | complete | 0099, 0103 |
| 0107 | [Draw State in Colour](changes/0107-draw-state-in-colour.md) | [Theming](specs/theming/) | complete | 0055, 0097 |
| 0108 | [Keep State in a Face's Address](changes/0108-keep-state-in-a-faces-address.md) | [Web Faces](specs/web-faces/) | complete | 0097 |
| 0109 | [Name a web That Is Too Old](changes/0109-name-a-web-that-is-too-old.md) | [Web Faces](specs/web-faces/) | complete | 0095, 0097, 0100 |
| 0110 | [Say Why a Face Is Held Back](changes/0110-say-why-a-face-is-held-back.md) | [Web Faces](specs/web-faces/) | complete | 0060, 0087, 0097, 0104 |
| 0111 | [Limit an Update to the Named Items](changes/0111-limit-an-update-to-the-named-items.md) | [Updates](specs/updates/) | complete | 0058 |
| 0112 | [Turn Off the Hover Highlight](changes/0112-turn-off-the-hover-highlight.md) | [UI](specs/ui/) | complete | 0062, 0069 |
| 0113 | [Let a Background Hide Images](changes/0113-let-a-background-hide-images.md) | [UI](specs/ui/) | complete | 0061, 0072 |
| 0114 | [Configure Plugin Storage Bounds](changes/0114-raise-plugin-storage-bounds.md) | [Config](specs/config/) | complete | 0064 |

<details>
<summary>Archived history: 0001–0046 (tx 1 and 2)</summary>

These changes built `tx` 1 and 2. They are complete and kept in [`changes/archive/`](changes/archive/) for the record; the specs above now describe `tx` 3.

| # | Change | Spec | Status | Depends On |
|---|--------|------|--------|------------|
| 0001 | [Bootstrap Core CLI](changes/archive/0001-bootstrap-core-cli.md) | [Architecture](specs/architecture/) | complete | — |
| 0002 | [Add Plugin Marketplaces](changes/archive/0002-add-plugin-marketplaces.md) | [Plugin System](specs/plugin-system/) | complete | 0001 |
| 0003 | [Externalize Marketplace Plugin](changes/archive/0003-externalize-marketplace-plugin.md) | [Plugin System](specs/plugin-system/) | complete | 0002 |
| 0004 | [Automate Versioning and Publishing](changes/archive/0004-automate-versioning-and-publishing.md) | [Architecture](specs/architecture/) | complete | 0003 |
| 0005 | [Install Per-Plugin Dependencies](changes/archive/0005-install-per-plugin-dependencies.md) | [Plugin System](specs/plugin-system/) | complete | 0004 |
| 0006 | [Isolate Plugin Failure Exit Codes](changes/archive/0006-isolate-plugin-failure-exit-codes.md) | [Plugin System](specs/plugin-system/) | complete | 0005 |
| 0007 | [Delegate Dispatch to Plugins](changes/archive/0007-delegate-dispatch-to-plugins.md) | [Plugin System](specs/plugin-system/) | complete | 0006 |
| 0008 | [Link Local Marketplace Sources](changes/archive/0008-link-local-marketplace-sources.md) | [Plugin System](specs/plugin-system/) | complete | 0007 |
| 0009 | [Skip Quality Commands for Documentation](changes/archive/0009-skip-quality-commands-for-documentation.md) | [Architecture](specs/architecture/) | complete | — |
| 0010 | [Retry Marketplace Clones Over SSH](changes/archive/0010-retry-marketplace-clones-over-ssh.md) | [Plugin System](specs/plugin-system/) | complete | 0008 |
| 0011 | [Resolve Plugin Dependencies By Node Rules](changes/archive/0011-resolve-plugin-dependencies-by-node-rules.md) | [Plugin System](specs/plugin-system/) | complete | 0005 |
| 0012 | [Add a Generic Update Lifecycle](changes/archive/0012-add-generic-update-lifecycle.md) | [Updates](specs/updates/) | complete | 0007 |
| 0013 | [Update Installed Marketplaces](changes/archive/0013-update-installed-marketplaces.md) | [Updates](specs/updates/) | complete | 0012 |
| 0014 | [Pin Marketplace Versions](changes/archive/0014-pin-marketplace-versions.md) | [Updates](specs/updates/) | complete | 0013 |
| 0015 | [Update the tx Executable](changes/archive/0015-update-the-tx-executable.md) | [Updates](specs/updates/) | complete | 0012 |
| 0016 | [Add Plugin Capabilities and Dialogs](changes/archive/0016-add-plugin-capabilities-and-dialogs.md) | [Dialogs](specs/dialogs/) | complete | — |
| 0017 | [Add Dialog Text Input and Composition](changes/archive/0017-add-dialog-text-input-and-composition.md) | [Dialogs](specs/dialogs/) | complete | 0016 |
| 0018 | [Add Config Store and Marketplace Installs](changes/archive/0018-add-config-store-and-marketplace-installs.md) | [Config](specs/config/) | complete | 0016 |
| 0019 | [Reduce Marketplace Clone Footprint](changes/archive/0019-reduce-marketplace-clone-footprint.md) | [Plugin System](specs/plugin-system/) | complete | — |
| 0020 | [Add Select Filter and Viewport](changes/archive/0020-add-select-filter-and-viewport.md) | [Dialogs](specs/dialogs/) | complete | 0017 |
| 0021 | [Restyle Dialogs as Norton Commander](changes/archive/0021-restyle-dialogs-as-norton-commander.md) | [Dialogs](specs/dialogs/) | complete | 0020 |
| 0022 | [Exempt and Verify the tx Self-Update](changes/archive/0022-exempt-and-verify-the-tx-self-update.md) | [Updates](specs/updates/) | complete | 0015 |
| 0023 | [Render Sub-Dialogs as Columns](changes/archive/0023-render-sub-dialogs-as-columns.md) | [Dialogs](specs/dialogs/) | complete | 0021 |
| 0024 | [Relocate and Cover the Demo](changes/archive/0024-relocate-and-cover-the-demo.md) | [Architecture](specs/architecture/) | complete | — |
| 0025 | [Guarantee Cell Width by Construction](changes/archive/0025-guarantee-cell-width-by-construction.md) | [Dialogs](specs/dialogs/) | complete | — |
| 0026 | [Add Theme Variables](changes/archive/0026-add-theme-variables.md) | [Theming](specs/theming/) | complete | — |
| 0027 | [Add Multi-Cell Select Rows](changes/archive/0027-add-multi-cell-select-rows.md) | [Dialogs](specs/dialogs/) | complete | 0025, 0026 |
| 0028 | [Add the Grid Plugin](changes/archive/0028-add-the-grid-plugin.md) | [Grid](specs/grid/) | complete | 0026 |
| 0029 | [Add Interactive Grid Row Actions](changes/archive/0029-add-interactive-grid-row-actions.md) | [Grid](specs/grid/) | complete | 0027, 0028 |
| 0030 | [Publish Bundled Capability Contracts](changes/archive/0030-publish-bundled-capability-contracts.md) | [Plugin System](specs/plugin-system/) | complete | 0026, 0028 |
| 0031 | [Publish the Dialogs and Config Contracts](changes/archive/0031-publish-the-dialogs-and-config-contracts.md) | [Dialogs](specs/dialogs/) | complete | 0030 |
| 0032 | [Publish a Linux arm64 Executable](changes/archive/0032-publish-a-linux-arm64-executable.md) | [Architecture](specs/architecture/) | complete | 0004, 0015 |
| 0033 | [Upgrade to Ink 8 and React 19.3](changes/archive/0033-upgrade-to-ink-8-and-react-19-3.md) | [Plugin System](specs/plugin-system/) | complete | 0003, 0017 |
| 0034 | [Add Marketplace tx Compatibility](changes/archive/0034-add-marketplace-tx-compatibility.md) | [Updates](specs/updates/) | complete | 0013, 0014, 0019 |
| 0035 | [Production React and Cached Text Widths](changes/archive/0035-production-react-and-cached-widths.md) | [Architecture](specs/architecture/) | complete | 0033 |
| 0036 | [Add Embeddable Dialog Components](changes/archive/0036-add-embeddable-dialog-components.md) | [Dialogs](specs/dialogs/) | complete | 0017, 0023, 0031, 0033 |
| 0037 | [Add Multi-Select](changes/archive/0037-add-multi-select.md) | [Dialogs](specs/dialogs/) | complete | 0027, 0036 |
| 0038 | [Add Embeddable Grid Components](changes/archive/0038-add-embeddable-grid-components.md) | [Grid](specs/grid/) | complete | 0029, 0030, 0036 |
| 0039 | [Take Every Tick and Paint Dialog Rows](changes/archive/0039-take-every-tick-and-paint-dialog-rows.md) | [Dialogs](specs/dialogs/) | complete | 0036, 0037 |
| 0040 | [Paint Dialog Rows to Their Own Width](changes/archive/0040-paint-dialog-rows-to-their-own-width.md) | [Dialogs](specs/dialogs/) | complete | 0039 |
| 0041 | [Let a Host Hide the Key Hint Line](changes/archive/0041-let-a-host-hide-the-key-hint-line.md) | [Dialogs](specs/dialogs/) | complete | 0040 |
| 0042 | [Harden Quality and Dependencies](changes/archive/0042-harden-quality-and-dependencies.md) | [Architecture](specs/architecture/) | complete | — |
| 0043 | [Fix Config Writes and Text Leaves](changes/archive/0043-fix-config-writes-and-text-leaves.md) | [Config](specs/config/) | complete | 0018, 0023 |
| 0044 | [Consolidate Marketplace and Terminal Helpers](changes/archive/0044-consolidate-marketplace-and-terminal-helpers.md) | [Plugin System](specs/plugin-system/) | complete | 0042, 0043 |
| 0045 | [Organize Change History](changes/archive/0045-organize-change-history.md) | [Architecture](specs/architecture/) | complete | — |
| 0046 | [Adopt Upstream UI Controls](changes/archive/0046-adopt-upstream-ui-controls.md) | [Architecture](specs/architecture/) | complete | 0042 |

</details>
