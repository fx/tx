# 0069: Open Links on Nodes

## Summary

Let a node be a link. `href` beside `click` and `hover` names an address the host opens in the user's browser, or mail client for `mailto`, when the user clicks the node or presses Enter while it is focused, without running the plugin and with no capability. Only `http`, `https` and `mailto` addresses without credentials and within 2,048 characters are accepted; any other `href` makes the description invalid. The host shows the address before it is followed, on the bottom row of the screen, or the top row while the pointer is on the bottom row, and opens exactly the address it shows. On the web the page opens the address itself, with no opener and no referrer, within the user's own click or key press, and opens nothing when it holds no user activation. Implements [UI: Links](../specs/ui/index.md#links), the `href` and `focus` members and their validation in [UI: Description](../specs/ui/index.md#description), the focused link in [UI: Keys](../specs/ui/index.md#keys), links as click targets in [UI: Pointer Input](../specs/ui/index.md#pointer-input), the address line's layer in [UI: Drawing](../specs/ui/index.md#drawing), its appearance in [Theming: Theme Variables](../specs/theming/index.md#theme-variables), the address row of [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), and the renderer and remote-contact text of [Architecture: Components](../specs/architecture/index.md#components) and [State Ownership](../specs/architecture/index.md#state-ownership).

**Spec:** [UI](../specs/ui/)
**Status:** draft
**Depends On:** 0062

## Motivation

- A plugin that shows a reference to a web page — documentation, an issue, a message holding an address — cannot let the user open it. The only route today is `tx.exec` of a browser, which needs `exec` approved, runs a program of the plugin's choosing, and does not exist on the web.
- A screen another plugin draws through `provides` and `uses` hands its nodes to the plugin whose screen it is as plain data. Addresses in it can only be opened if the address travels on the node, where it passes through untouched, rather than in code the receiving plugin would have to know to call.
- On the web a browser opens a new browsing context only within a user activation. An open that had to go from the page to the plugin's worker and back would depend on the browser still counting the click when the plugin's answer arrived, and would run plugin code for something the user decided.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- A test MUST NOT launch a browser or mail client on the desktop, and MUST NOT send a request off the machine: an open is observed at the seam the functional requirements below name.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[UI: Links](../specs/ui/index.md#links) and its scenarios, the `href` and `focus` members and their validation in [UI: Description](../specs/ui/index.md#description), the focused link in [UI: Keys](../specs/ui/index.md#keys), links as click targets in [UI: Pointer Input](../specs/ui/index.md#pointer-input), the address line's layer in [UI: Drawing](../specs/ui/index.md#drawing), `chrome` in [Theming: Theme Variables](../specs/theming/index.md#theme-variables), and the address bound in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The address check MUST be one function in `tx-plugin`, which `tx-ui` already depends on, returning the serialisation of an accepted address or the reason it is refused. It MUST parse with one implementation of the WHATWG URL Standard compiled into both targets, so that the desktop and the web accept, refuse and serialise exactly alike. [0070](./0070-let-plugins-open-addresses.md) applies the same function to `tx.browse`. One table of addresses, each with its serialisation or its reason, MUST test it.
- Validating `href` and `focus`, finding the topmost link under a cell, opening only on the first click of a run, re-checking a click's link when it is answered, routing Enter to a focused link, deciding what the address line shows and on which row, cutting a long address, and holding all of it while pointer events are held MUST be done in `tx-ui`, with no dependency on the UI framework, so they meet the coverage bar and behave the same on both targets.
- `tx-ui` MUST decide every open — a click on a link and Enter on a focused link — and hand `tx-render` the serialised address to open; `tx-render` MUST open what it is handed and decide nothing. No crate other than `tx-render` MAY call anything that opens an address; only it depends on the UI framework, which `mise run check:crates` already enforces.
- On the desktop, `tx-render` MUST open an address through the UI framework's open-URL, which hands it to the platform.
- On the web, `tx-render`'s web target MUST open an address with `window.open(address, "_blank", "noopener,noreferrer")` itself, on the page's main thread, and MUST first check the page's user activation and open nothing when it holds none. It MUST NOT use the UI framework's open-URL on the web, which in the pinned release opens the address with no window features.
- Tests observe an open without launching anything. On the desktop, the addresses `tx-ui` hands out are recorded where the session harness reads them, and every UI: Links scenario is asserted against that record; the one call into the framework's open-URL is in `tx-render`, which the coverage configuration already excludes. On the web, the browser harness installs a prepared script that records each `window.open` call with its arguments and passes it on, and watches through the DevTools protocol for the page the browser opens; every address a browser scenario opens is one the harness's own server serves. The no-activation path is driven by a prepared script that makes the page's user activation report none, and asserted by no recorded call and no new page.
- The address line MUST be drawn by `tx-render` from what `tx-ui` reports — the address, the row, and where it is cut — in the theme's `chrome` appearance on the theme's background, as the last layer. `tx-render` MUST NOT name its colours. On the web, the page's pointer probe MUST report the address line, so the browser harness reads what is shown.
- `plugins/api/tx.d.ts` MUST gain `href?: string` and `focus?: boolean` on `Style`, in the same pull request as the host.
- The demonstration marketplace MUST exercise links: a text link, a link that also sets `click` and counts its clicks, a link nested inside a click target, and several links with a key that moves focus between them and Enter opening the focused one, all to addresses under `example.com` and `example.org`.
- `docs/manual/plugins.md` MUST describe `href`: the schemes, credentials and bound the check applies, that an invalid `href` fails the description, that the address shown and opened is the serialisation, the address line, that only the first click of a run opens, how `href` combines with `click` and with nesting, `focus` and Enter, that opening runs no plugin code and needs no capability, that a link in nodes another plugin returned opens like any other, and that on the web nothing opens without a user activation.

## Design

### Approach

`tx-ui` validates the two members, records each link beside the click targets it already records — its visible area and its serialised address, in paint order — and treats a link as a click target for the cursor, the highlight and the topmost rule it already applies. A click resolved against a link yields an open, and also the `click` event when the node sets one; Enter offered to a focused link is consumed and yields an open. Opens leave `tx-ui` with the next update, as a clipboard write does today, and the shell opens them. The pointer state that already decides the highlight also decides the address line. On the web, everything up to the open runs in the page's main thread, where the shell, the session and the pointer state already live; the plugin's worker is not involved.

### Decisions

- **Decision**: `href` is a member of the node style, beside `click` and `hover`, and needs no capability.
  - **Why**: This is the maintainer-accepted recommendation. The user sees the address and chooses it at the click, so an approval would ask them to agree in advance to a choice they make themselves; a plugin that wanted to send data somewhere can already do so through `fetch`, under [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture). On the node, the address travels as data, through a screen another plugin draws as well as through one the plugin draws itself.
  - **Alternatives considered**: A capability for links, which approves what the user is about to choose anyway; a click event the plugin answers by calling `tx.browse`, which runs plugin code for every link, needs a capability, and on the web asks the page to open the address from the worker rather than within the click.
- **Decision**: The host accepts `http`, `https` and `mailto` only, refuses an address carrying a username or password, and shows and opens the address's serialisation.
  - **Why**: These are the schemes a link in a tool needs. `javascript:` would run script in the page, `file:` would open the user's files, `data:` would show content of the plugin's making as if from elsewhere, and a custom scheme hands the address to whatever program registered it. Credentials in an address are how `https://example.com@example.net/` hides its real host. Opening the serialisation means the address line can never show one address while another opens. The fetch capability already refuses credentials in a request.
  - **Alternatives considered**: Refusing a list of known-bad schemes, which grows with every scheme a platform adds; opening the string as written, which a plugin could spell so that what is shown differs from what the platform reads; accepting credentials, which the address line would show but few users read.
- **Decision**: The bound is 2,048 characters of the serialisation, recorded in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) as a design value.
  - **Why**: It is the long-standing practical length of an address on the web — the sitemaps protocol's limit, just under the 2,083 characters older browsers accepted — so every address a person reads fits. A longer one is a payload rather than an address, and no one can check it on the address line. The serialisation is ASCII, because the standard encodes everything else, so its characters are its bytes and the count does not depend on how the plugin spelled the address.
  - **Alternatives considered**: The 8,000 octets RFC 9110 asks servers to accept, which admits `mailto` bodies of several kilobytes nobody can check before following; no bound, which lets a description hand the platform megabytes.
- **Decision**: An `href` the check refuses makes the description invalid, reported with the path to the node.
  - **Why**: It is how every other member that is not what the vocabulary allows is treated — a colour that is not `#rrggbb`, an empty `click` — and it is the maintainer-accepted recommendation. The author learns of it the first time the screen is drawn.
  - **Alternatives considered**: Drawing the node as a plain node, as a refused image `src` shows a placeholder, which leaves a link that silently does nothing and an author who never learns why.
- **Decision**: The address line is the screen's bottom row, or its top row while the pointer is on the bottom row, drawn from the first cell in `chrome` on the theme's background, cut at the screen's edge with `…`, and paints no cell.
  - **Why**: Bottom-left is where browsers show the address of the link under the pointer, so it is where the user looks. The host has no row of its own on a plugin's screen, and laying the line over the screen only while it is wanted costs the plugin nothing the rest of the time. Moving to the top row keeps it off the link being pointed at. `chrome` already names what the host draws around content, such as key hints, and the canvas background keeps it legible over whatever the plugin drew. Cutting at the end keeps the scheme and host, which say where the address goes. Painting no cell keeps tests, and what the user copies, independent of where the pointer is.
  - **Alternatives considered**: A tooltip beside the pointer, which covers what is next to the link and has no place to appear for a focused link; a row the host reserves, which shrinks every screen and changes the size `view` is given; painting the line into the cells, which makes a selection copy host text that comes and goes with the pointer.
- **Decision**: A node may set both `href` and `click`. The first click of a run opens the address, and every click is also delivered as a `click` event with its count.
  - **Why**: A plugin that marks a link as visited, or counts what is followed, needs to hear the click, and the address opens whatever the plugin does with it. Only the first click opens, so a double click opens one tab rather than two. A link nested in a click target, or a click target nested in a link, is decided by the topmost rule pointer input already has.
  - **Alternatives considered**: Refusing `href` and `click` on one node, which leaves a plugin no way to know a link was followed; letting `click` take precedence so the link does not open, which makes a link that sometimes is not one; opening on every click.
- **Decision**: A link is reached from the keyboard through the focus a description already gives one node: `focus: true` on a link, with Enter alone opening it, and `focus: true` on a styled node without `href` refused.
  - **Why**: [Architecture: Product Shape](../specs/architecture/index.md#product-shape) requires the interface to be fully operable from the keyboard. The focus model already lets a plugin move focus by describing another node as focused, so a plugin with several links moves between them with whichever keys suit it, and the host answers Enter as it answers a click — no plugin code and no capability. Enter is the key that follows a link in a browser; consuming nothing else keeps the plugin's own keys working. Refusing a focus that marks nothing that answers keys catches the mistake at once, and allowing it later breaks no plugin. The focused link's address is shown on the address line because a keyboard user needs to see it before pressing Enter.
  - **Alternatives considered**: A host-managed order among links moved by Tab, which is a second focus model and takes a key plugins use; leaving the keyboard to `tx.browse` in [0070](./0070-let-plugins-open-addresses.md), which would need a capability to do from a key what a click does without one; Space as well as Enter, which is a button's key and one plugins already use.
- **Decision**: A click on a link and Enter on a focused link are answered in order with all other input, and the link is re-checked when the click is answered.
  - **Why**: It is how a click is already resolved: the target under the cell is checked again when the click is answered, and a click whose target changed delivers nothing. Enter typed after a key that moves focus must act on the link focused once that key is answered, not on the one drawn when Enter was pressed.
  - **Alternatives considered**: Opening at the press, against what was drawn then, which acts on stale focus when keys are typed ahead; opening clicks at once and Enter in order, which gives the two ways of following a link different rules.
- **Decision**: On the web, the page opens the address with `window.open` and the features `noopener,noreferrer`, after checking that it holds a user activation, rather than through the UI framework's open-URL.
  - **Why**: The opened page must get no handle back to `tx`'s page and no referrer naming the deployment. The framework's web backend opens with no window features. Checking the activation first means an open the browser would refuse is never asked for, so the browser shows no blocked pop-up notice for it and the outcome can be tested: with `noopener`, `window.open` returns nothing whether or not it opened anything, so asking and inspecting the result would tell the page nothing.
  - **Alternatives considered**: The framework's open-URL, which leaves `window.opener` and the referrer in place; clicking a generated anchor element, which is subject to the same activation rule with more of the page involved; asking regardless and letting the browser block, whose outcome the page cannot observe.
- **Decision**: `tx-ui` decides every open, and `tx-render` only opens.
  - **Why**: Every rule about when and what to open is then covered by tests that need no window and run the same for both targets, and the seam where an address leaves `tx-ui` is where tests observe it without a browser being launched. It is the split [0062](./0062-deliver-pointer-events.md) made for clicks and the highlight.
  - **Alternatives considered**: Deciding in the shell, which `tx-render`'s coverage exclusion would leave untested.
- **Decision**: The address check uses one Rust implementation of the URL standard on both targets, a pinned dependency of `tx-plugin`.
  - **Why**: Description validation runs in Rust on both targets — natively on the desktop and in the page's WebAssembly on the web — so one implementation makes the two agree by construction. The desktop today parses fetch addresses with the same standard through the HTTP client's dependency, and the web with the browser's own parser.
  - **Alternatives considered**: The browser's parser on the web and the Rust one on the desktop, two implementations of one standard that may disagree at its edges.

### Verification Gates

- The headless Chromium the browser harness drives is expected to give the page a user activation for a mouse click and an Enter key press dispatched through the DevTools protocol, to report it through `navigator.userActivation`, and to open a new page, visible to the DevTools protocol, for `window.open` with `noopener,noreferrer` within it. The implementer MUST confirm each under WebGPU and WebGL 2, with the click and the key reaching the built bundle and the open made where the shell answers them. If the browser opens nothing within an activation, or the framework's web backend answers the click or key so late that the activation has lapsed, stop and report to the maintainer before working around it.

### Non-Goals

- Copying a link's address; [UI: Open Questions](../specs/ui/index.md#open-questions) keeps it open.
- A link inside a run of text; a text node is a link as a whole.
- Opening `file:`, `javascript:`, `data:`, `tel:` or custom-scheme addresses.
- `tx.browse`, which [0070](./0070-let-plugins-open-addresses.md) adds.
- Links on images, interactive nodes or grid nodes, which carry no style.
- Moving focus between links on the host's own initiative, and styling a followed link.
- Middle clicks or modifier clicks opening a link in the background; a click opens a link whatever modifiers are held.

## Tasks

- [ ] The address check in `tx-plugin`
  - [ ] Add a pinned implementation of the URL standard as a dependency on every target; one function that accepts `http`, `https` and `mailto` without credentials within 2,048 characters of the serialisation and returns it, or returns the reason
  - [ ] A table of addresses with their serialisation or reason: each scheme accepted, upper-case schemes and hosts, spaces and non-ASCII in path and host, a relative address, `javascript:`, `file:`, `data:`, a custom scheme, a username, a password, exactly the bound and one character past it
- [ ] Links in `tx-ui`
  - [ ] Validate `href` through the check and `focus` as a boolean, refusing `focus: true` without `href`, with the path to the node; record links with their visible areas and serialised addresses in paint order beside click targets
  - [ ] Treat a link as a click target for the cursor, the highlight and the topmost rule; open on the first click of a run; deliver `click` as well when the node sets it; re-check the link when the click is answered; open nothing while pointer events are held
  - [ ] Offer keys to a focused link, consume Enter with no modifier and open its address, and pass every other key on; count a focused link as the description's focused node
  - [ ] The address line: the link under the pointer, else the focused link; the bottom row, or the top row while the pointer is on the bottom row; cut with `…` at the screen's edge; nothing while held or while a selection is dragged
  - [ ] Hand opens to the renderer with the next update and record them where the session harness reads them; session tests with a fake engine for every UI: Links scenario
- [ ] The shell on both targets
  - [ ] `tx-render`: open each address handed to it — on the desktop through the framework's open-URL, on the web with `window.open` and `noopener,noreferrer` after checking the page's user activation; draw the address line in `chrome` on the theme's background over every other layer
  - [ ] `tx-web`: report the address line in the page's pointer probe
  - [ ] Browser scenarios under WebGPU and WebGL 2, opening only addresses the harness serves: a click opens, a double click opens once, a link with `click`, the topmost rule, the address line on the bottom and the top row and cut, Enter on a focused link, a dialog holding links, a link in nodes returned through `provides` and `uses`, a refused `href` failing the description, and no open without a user activation; every point of the verification gate
- [ ] Declarations, demonstration and manual
  - [ ] `plugins/api/tx.d.ts`: `href` and `focus` on `Style`
  - [ ] A demonstration screen with a text link, a link that counts its clicks, a link nested in a click target, and focusable links with a key that moves focus and Enter opening the focused one
  - [ ] Describe links in `docs/manual/plugins.md`
  - [ ] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None. Copying a link's address is open in [UI: Open Questions](../specs/ui/index.md#open-questions), and this change does not depend on the answer.

## Shared Sections

This change adds members to `Style` and a bullet to [UI: Description](../specs/ui/index.md#description), touches [UI: Keys](../specs/ui/index.md#keys), [UI: Pointer Input](../specs/ui/index.md#pointer-input) and the layers of [UI: Drawing](../specs/ui/index.md#drawing), and adds [UI: Links](../specs/ui/index.md#links); adds a row to [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), as [0065](./0065-stream-fetch-responses.md) does; and adds rows to the changelogs of [UI](../specs/ui/), [Plugin System](../specs/plugin-system/), [Theming](../specs/theming/) and [Architecture](../specs/architecture/). It does not depend on 0065, nor 0065 on it; whichever lands later merges its rows beside the earlier's. [0070](./0070-let-plugins-open-addresses.md) builds on the check, the opening in `tx-render` and the page's activation check this change adds.

## References

- Spec: [UI](../specs/ui/), [Theming](../specs/theming/), [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture)
- Related changes: [0062-deliver-pointer-events](./0062-deliver-pointer-events.md), [0060-let-plugins-provide-capabilities](./0060-let-plugins-provide-capabilities.md), [0070-let-plugins-open-addresses](./0070-let-plugins-open-addresses.md)
- [WHATWG URL Standard](https://url.spec.whatwg.org/)
- [HTML: Tracking user activation](https://html.spec.whatwg.org/multipage/interaction.html#tracking-user-activation)
- [HTML: The `window.open()` method](https://html.spec.whatwg.org/multipage/nav-history-apis.html#dom-open)
