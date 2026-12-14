# 0072: Show Remote Images

## Summary

Let an image's `src` name an `https` address, shown for a plugin approved for a new `images` capability on that address's origin. `images` is declared as an origin list, or, under [0073](./0073-let-a-plugin-allow-any-origin.md), as `true` for any `https` origin, and the approval names each origin or says plainly that the plugin can load pictures from any `https` address. The host requests the picture with no cookie, credential or referrer, follows redirects as `fetch` does on each target, recognises PNG, JPEG, WebP and GIF from the bytes, bounds it before decoding, decodes and shrinks it itself, and keeps it in memory for the plugin's run, so the picture's bytes never reach the plugin and are not fetched again on every redraw. On the web the page requests it, under the browser's cross-origin rules. Every refusal and failure shows the placeholder and is never a plugin failure. Implements [UI: Remote Images](../specs/ui/index.md#remote-images), the decoded bound and the `src` rule of [UI: Images](../specs/ui/index.md#images), the `images` capability and its origins in [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities) and [Approval](../specs/plugin-system/index.md#approval), its rows of [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), and the capability and remote-contact text of [Architecture: Components](../specs/architecture/index.md#components) and [State Ownership](../specs/architecture/index.md#state-ownership).

**Spec:** [UI](../specs/ui/)
**Status:** draft
**Depends On:** 0069, 0071, 0073

## Motivation

- A plugin that shows content from a service — a chat with avatars and shared pictures, a feed, an issue with screenshots — cannot show its pictures. Fetching them with `tx.fetch` and passing the bytes back would put every picture's bytes into the plugin's memory and into a description, re-sent and re-decoded on every redraw, and the host has no node that takes bytes.
- Showing a picture is less than reading a response. A plugin that shows a service's avatars should not have to be trusted with `fetch` to read that service's responses, and the user should be asked about pictures in words that say so.
- On the web a picture from another origin can be decoded and drawn by the page only with that server's permission, so what the user sees when a server does not grant it has to be specified and testable.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- The capability MUST be tested refusing an origin that was not declared, one declared but not approved, an address that is not `https` or carries credentials, a picture too large to receive or to decode, and a picture that cannot be decoded, as well as showing what was approved; on both targets.
- A test MUST NOT send a request off the machine: every picture a test requests is served on the loopback interface by the test's own server, over `https` with a certificate made for the test run.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[UI: Remote Images](../specs/ui/index.md#remote-images) and its scenarios, the `src`, format, decoded-bound and placeholder rules of [UI: Images](../specs/ui/index.md#images), the `images` bullet, the origin-list rules and the `images` scenarios of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), what [Plugin System: Approval](../specs/plugin-system/index.md#approval) shows and its scenarios, the bounds in [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), and the remote-contact rule of [Architecture: State Ownership](../specs/architecture/index.md#state-ownership) own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- `tx-market` MUST read `images` in a manifest entry's `capabilities` as a non-empty array of `https` origins with nothing after the host and port, or as `true` through the origin type [0073](./0073-let-a-plugin-allow-any-origin.md) adds, refusing any other shape and any `http` origin; MUST record it in approvals; and MUST show it on every approval request as `images: load and show pictures from these origins` followed by each origin, or, when declared as `true`, as `images: load and show pictures from any https address, including ones on your own machine and network`, marked new when a declaration widens, as `fetch` is.
- `tx-plugin`'s grant MUST carry the `images` origins, and one function in `tx-plugin` MUST decide whether a `src` is a remote image a grant allows: the URL check, the length bound, the absence of credentials, and the origin. It MUST use the same WHATWG URL implementation [0069](./0069-open-links-on-nodes.md) pins for links, so that both targets accept, refuse and serialise alike. One table of addresses MUST test it.
- `tx-ui` MUST judge each image's `src` with that function against the grant of the plugin whose screen it is, before the shell is asked to load it, so that a refused remote image becomes a placeholder without a request and every refusal is covered by tests with no window. A local path keeps the rules it has.
- The transfer MUST be made in `tx-plugin`, on the desktop through the HTTP client and redirect handling `fetch` already uses — each hop checked against the `images` origins, no cookie store, no proxy, nothing but `GET` and the headers the client adds itself — and on the web through the page's own request with credentials omitted, no referrer, redirects not followed, and the cache mode `no-store`, as `fetch` makes its requests there. No second HTTP path MAY be written for pictures. The transfer MUST stop receiving once the body exceeds the bound, and MUST NOT block the window.
- The format MUST be recognised from the received bytes by their signatures, and the stated dimensions MUST be read and checked against the decoded bound before the picture is decoded, on both targets.
- A decoded remote picture MUST be shrunk to the size in device pixels of the area it is drawn in before it is kept for drawing, and decoded again from the kept bytes when that size changes, so the host holds at most the received bytes and the pixels on screen for each picture.
- The received bytes MUST be kept in one cache per running plugin, bounded by their total size and dropping the least recently shown picture first, shared by every image naming the same address, and emptied when the plugin is reloaded, fails or exits. Requests for one address MUST be shared while one is in flight. The cache is in memory on both targets, and it is the only one: the desktop client keeps no HTTP cache, and on the web the page's request bypasses the browser's.
- Tests serve pictures over `https` on the loopback interface with a certificate made for the run. On the desktop, the HTTP client used by tests MUST be made to trust that certificate through a constructor no plugin can reach; on the web, the browser harness MUST start Chromium trusting that certificate alone. The test server MUST count requests per path and record their headers, and MUST be able to answer with a redirect, an error status, a body past the bound, a picture stating dimensions past the bound, a document that is not a picture, an SVG, and with or without cross-origin permission.
- `plugins/api/tx.d.ts` MUST say that `src` may be an `https` address for a plugin approved for `images`, in the same pull request as the host; the type stays `string`.
- The demonstration marketplace MUST declare `images` for one plugin and show a remote image of its declared origin, an image of an origin it does not declare, and an `http` address, each beside its label. Which origin it declares is the open question below; until the maintainer settles it, the declared origin is under `example.com` and its image shows the placeholder, and a working remote picture is shown by the tests alone.
- `docs/manual/plugins.md` MUST describe `images` in the capabilities table and the approval lines, both declared forms with the origin list first, that the host requests and keeps the picture and the plugin never sees it, what is sent and what is not, the redirect rule on each target, the server's cross-origin permission on the web, the formats, the bounds, that remote SVG is not shown, the cache and when it is emptied, and that every refusal and failure shows the placeholder.

## Design

### Approach

An image's `src` is judged in `tx-ui` when the description is laid out: a local path is resolved as before, and an `https` address is checked against the screen's plugin's `images` grant. An allowed address becomes a request the shell loads like any other picture, through a transfer in `tx-plugin` that reuses `fetch`'s client on the desktop and the page's request on the web. The bytes land in the plugin's remote-picture cache; the picture is recognised, bounded, decoded and shrunk to the area it is drawn in, and its arrival carries its size to the proportions [0071](./0071-size-images-by-their-proportions.md) keeps. Nothing of it is sent to the plugin, whose engine and worker take no part.

### Decisions

- **Decision**: Remote pictures have a capability of their own, `images`, with its own origin list, rather than riding on `fetch`.
  - **Why**: The maintainer asked for a separate permission with its own origins. Showing a picture and reading a response are different powers, and a plugin that needs only the first should be grantable it alone, in words the user understands. `fetch` keeps its meaning.
  - **Alternatives considered**: Letting any `fetch` origin serve pictures, which grants reading to plugins that need only showing and leaves the approval saying "send requests" for pictures; one capability with a flag per origin, which complicates the one manifest shape every origin list shares.
- **Decision**: Only `https` addresses without credentials, within 2,048 characters of their serialisation, are requested; an `images` origin must itself be `https`.
  - **Why**: A picture fetched in the clear can be swapped on the way and tells the network what the user looks at, and there is no reason to accept one now that serving pictures over `https` is the norm. Credentials in an address hide its real host, as for links and `fetch`. The bound is the one links use, so every address the host handles for a node has one limit.
  - **Alternatives considered**: Allowing `http` origins as `fetch` does, which `fetch` needs for local services but pictures do not; no bound, which lets a description carry megabytes in an address.
- **Decision**: Every refusal and failure — an origin not declared or not approved, an address that is not `https` or carries credentials, a redirect not followed, a blocked request, an error status, a picture too large or that cannot be decoded — shows the placeholder, and is never a plugin failure.
  - **Why**: It is how a refused or broken asset is already treated, and it is the maintainer-accepted recommendation. Whether a picture can be shown is often known only after it was requested, so a failure cannot be reported with the description, and one broken picture should not take the rest of the screen down.
  - **Alternatives considered**: Failing the description for a remote `src` the grant refuses, as an invalid `href` does, which treats a refusal known at once differently from one known later and fails a whole screen for one picture; telling the plugin through an event, which [0071](./0071-size-images-by-their-proportions.md) declines for the same reasons it declines to report a size.
- **Decision**: Redirects follow `fetch`'s rule on each target: on the desktop, each hop must stay within the `images` origins, up to the ten redirects `fetch` follows, now stated in Initial Limits; on the web, none is followed.
  - **Why**: One plugin's two network paths should never differ in what they follow, and the reasons are the same: the desktop checks each hop before following it, and a page cannot inspect a redirect before the browser follows it.
  - **Alternatives considered**: Following every redirect, which lets an approved origin hand the request to any other; following none on the desktop too, which turns away pictures behind the redirects many image hosts use, where the host can check them.
- **Decision**: A picture is bounded at 8 MiB received, and its stated dimensions at 8,192 pixels a side and 256 MiB decoded, checked before decoding; up to 64 MiB of received pictures are kept for one plugin.
  - **Why**: The received bound is the one assets have, so a picture shown from the network may be as large as one that ships with a plugin. The decoded bounds are those the host already applies to assets, now stated in the spec and applied before any pixel is decoded, so a small file that claims an enormous picture is refused without allocating it. 64 MiB keeps eight pictures at the received bound, or hundreds of typical thumbnails and avatars, which covers a screen that windows a long list, and is the only memory the cache can take.
  - **Alternatives considered**: Bounds lower than for assets, which would refuse ordinary photographs a plugin may ship; a decoded bound only, which still receives an unbounded body; a larger cache, which buys little for screens that show a handful of pictures at once.
- **Decision**: The approval line is `images: load and show pictures from these origins`, followed by each origin.
  - **Why**: It names the capability and then what it lets the plugin do, as every other line does. "Load" says that the host contacts those servers for the plugin, which is what a user deciding on it needs to know; "show" says that the plugin gets a picture on screen and nothing more.
  - **Alternatives considered**: `images: show pictures from these origins`, which hides that a server is contacted on the plugin's behalf; `images: send requests to these origins`, which reads as `fetch` and overstates what the plugin gets back.
- **Decision**: The format is recognised from the bytes; PNG, JPEG, WebP and GIF are shown, an animated picture as its first frame, and SVG is not.
  - **Why**: Addresses of pictures often name no format, and a server's content type is often wrong, while every accepted format starts with a signature. SVG is a document that can reference other resources and whose rendering cost its size does not bound, which the maintainer put out of scope for remote pictures. The first frame is what the decoder already gives for an asset.
  - **Alternatives considered**: Trusting the response's content type, which a misconfigured server gets wrong in both directions; the address's extension, which most image services do not use; remote SVG rasterised without references, which the maintainer put out of scope.
- **Decision**: No cookie, no stored credential and no referrer are sent; on the desktop nothing but `GET` and the headers the client adds itself, and on the web the page's request with credentials omitted and the referrer policy `no-referrer`.
  - **Why**: It is `fetch`'s rule, and the reason is the same: the host must not send what identifies the user to a server the plugin chose. A referrer would also tell every picture's server the deployment's address.
  - **Alternatives considered**: The browser's default referrer policy on the web, which sends the deployment's origin with every picture.
- **Decision**: The received bytes are kept in memory for the plugin's run, and dropped on a reload, a failure or an exit; nothing is written to disk.
  - **Why**: Keeping the bytes means a picture that leaves the screen and returns is decoded again without being fetched again, and is what keeps redraws free of requests. Tying the cache to the run gives the user the server's current picture on a reload. A disk cache on the desktop is out of scope unless shown to be needed, and nothing so far shows it: pictures are fetched once a run.
  - **Alternatives considered**: One cache shared by every plugin, which would let a plugin learn from timing what another showed and would outlive the approval that fetched the picture; a disk cache on the desktop.
- **Decision**: On the web the page requests a picture with the cache mode `no-store`, so the browser's HTTP cache neither answers nor keeps it, and the host's cache is the only one on both targets.
  - **Why**: The maintainer's request suggested the browser's HTTP cache on the web, but with it a picture's freshness after a reload would depend on the headers each server sends, and would differ from the desktop, which has no HTTP cache. With the host's cache alone, a reload reaches the server on both targets, the scenarios assert the same request counts on both, and the test server's headers do not matter. `fetch` already makes its web requests with `no-store`, so both network paths of a plugin behave alike. What is lost is a second chance for a picture the host's cache has dropped, which costs one request.
  - **Alternatives considered**: The browser's cache in its default mode, leaving freshness to each server's headers, which makes a reload's result depend on them, differ between targets, and needs every test fixture to pin its headers; the cache mode `reload` for the first request after a reload and the default after, which keeps two rules for one cache; an HTTP cache on the desktop, to match the browser's, which brings a second freshness model into the host.
- **Decision**: On the web the page requests the picture in cross-origin mode, and a server that does not allow the deployment's origin gives a failed picture.
  - **Why**: The host decodes the bytes itself and draws them on a GPU surface; a browser hands a page the bytes of another origin's response only when that server allows it, and an image element drawn without that permission cannot be read into the renderer. It is the same permission a `fetch` request on the web needs, so a plugin author meets one rule.
  - **Alternatives considered**: Drawing through an image element over the canvas, which escapes the cell layers, the hover and selection highlights and the dialog cut-outs [UI: Drawing](../specs/ui/index.md#drawing) defines; a proxy, which the host has no server for.
- **Decision**: A remote image in nodes another plugin returned is judged against the approval of the plugin whose screen holds it.
  - **Why**: Returned nodes are plain data with no record of who made them, and the screen's plugin is the one that put the node on screen. Judging by the screen's plugin means a provider cannot have its pictures shown in a screen whose user never approved `images` for that plugin, and the user approves pictures where they appear.
  - **Alternatives considered**: Judging by the provider's approval, which would need every node to carry where it came from and would let a used plugin reach the network through another's screen.
- **Decision**: A request has no time bound of its own.
  - **Why**: `fetch` has none, and a picture that never arrives costs only its empty space: the screen stays usable, and the request is dropped with the plugin's run. A bound would need a value, and every value is too short on some network.
  - **Alternatives considered**: A bound such as 30 seconds, after which the placeholder shows.
- **Decision**: Tests serve pictures over `https` on loopback with a certificate made for the run, trusted by the test's own HTTP client on the desktop and by the harness's Chromium on the web.
  - **Why**: The rule under test refuses everything but `https`, so a test that used `http` would test something else. A certificate trusted only by the test client and the harness's browser keeps the production client and every user's browser unchanged.
  - **Alternatives considered**: An exception for `http` on loopback, which would be a rule the product carries only so tests can pass; testing against a public server, which sends requests off the machine.

### Verification Gates

- Headless Chromium under the browser harness is expected to accept a loopback `https` server whose certificate it is started to trust, to refuse the page a cross-origin response without permission, and to report a redirect to a request made with redirects not followed as a redirect rather than following it. The implementer MUST confirm each under WebGPU and WebGL 2, with the page's own request for a picture, before relying on it. If the browser cannot be made to trust the test certificate without trusting every certificate, stop and report to the maintainer rather than weakening the browser's checks.

### Non-Goals

- Pictures whose bytes the plugin supplies.
- Animated pictures beyond their first frame.
- Remote SVG.
- A disk cache on the desktop.
- Telling the plugin whether a picture loaded, or why not.
- `http` pictures, and pictures from an address with credentials.

## Tasks

- [ ] The capability in `tx-market`
  - [ ] Read `images` as a non-empty array of `https` origins or `true`, refusing an `http` origin and every other shape; record it; show its approval lines, marked new when it widens; manifest, approval and record tests, including a provider's reach shown with its `images`, and each capability's own line when one of `fetch` and `images` is a list and the other `true`
- [ ] The check and the transfer in `tx-plugin`
  - [ ] Carry `images` in the grant; one function deciding whether a `src` is a remote image the grant allows, with the URL implementation [0069](./0069-open-links-on-nodes.md) pins; a table of addresses: `https` on an approved origin, another origin, `http`, credentials, exactly the length bound and one past it, upper-case scheme and host, a relative path, and an origin declared as `true`
  - [ ] The desktop transfer through `fetch`'s client and redirect handling, each hop checked against the `images` origins; the web transfer through the page's request with credentials omitted, no referrer, redirects not followed and the cache mode `no-store`; stopping past the received bound
  - [ ] Recognise the format from the bytes; read and check the stated dimensions before decoding; decode and shrink to the drawn size; tests for each format, an animated GIF, SVG, a document that is not a picture, and dimensions past each bound
  - [ ] The per-plugin cache of received bytes within its bound, least recently shown dropped first, shared requests for one address, emptied on reload, failure and exit
  - [ ] A test server on loopback over `https` with a certificate made for the run, counting requests and recording headers, with the answers the functional requirements list; the desktop client trusting it through a constructor no plugin reaches
- [ ] Remote images in `tx-ui` and the shell
  - [ ] `tx-ui`: judge each `src` against the screen's plugin's grant before loading, a refusal becoming the placeholder with no request; judge returned nodes by the screen's plugin; session tests for every UI: Remote Images scenario that needs no network
  - [ ] `tx-render`: load an allowed remote image through `tx-plugin`'s transfer on both targets, report its size with its arrival, and draw it as any picture
  - [ ] Desktop session tests against the loopback server: a picture fetched once across redraws, nothing sent but `GET` with no cookie, credential or referrer, each refusal and failure, the redirect rule, the cache across removal and return, and a request again after a reload
  - [ ] Browser scenarios under WebGPU and WebGL 2 against the loopback server: a picture drawn and fetched once, an undeclared origin, an `http` address, a picture past the received bound and one past the decoded bound, an HTML page, an SVG and a 404, a redirect not followed, a server without cross-origin permission, the cache across removal and return, a request again after a reload with the test server sending headers that would let a browser cache the picture, and a remote image in nodes returned through `provides`; every point of the verification gate
- [ ] Declarations, demonstration and manual
  - [ ] `plugins/api/tx.d.ts`: say that `src` may be an `https` address for a plugin approved for `images`
  - [ ] Declare `images` for a demonstration plugin and show a remote image of its declared origin, an undeclared origin and an `http` address, each with its label, the declared origin settled by the open question below or, until it is, under `example.com`
  - [ ] Describe `images` and remote images in `docs/manual/plugins.md`
  - [ ] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

- Which origin should the demonstration plugin show a working remote picture from? The fixtures and examples of this repository use only reserved example domains, which serve no pictures. By default, unless the maintainer decides otherwise before the implementing pull request, the demonstration declares an origin under `example.com`, its remote image shows the placeholder, and a working remote picture is shown by the tests alone; nothing else in this change waits on the answer. The maintainer may instead name a public origin for the demonstration to use, or decide that the demonstration's run task serves a picture on loopback for the web target, reusing the browser harness's trust.

## Shared Sections

This change adds [UI: Remote Images](../specs/ui/index.md#remote-images), changes the `src`, format, decoded-bound and placeholder bullets of [UI: Images](../specs/ui/index.md#images), adds the `images` bullet, its member and origin validation to [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), changes what [Plugin System: Approval](../specs/plugin-system/index.md#approval) shows, adds rows to [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits), changes the Capabilities component and State Ownership of [Architecture](../specs/architecture/), and adds rows to the changelogs of all three. [0071](./0071-size-images-by-their-proportions.md) rewrites the sizing bullets of the same Images section and [0073](./0073-let-a-plugin-allow-any-origin.md) the origin-list rules of the same Capabilities section; this change depends on both, and lands after them.

## References

- Spec: [UI: Remote Images](../specs/ui/index.md#remote-images), [UI: Images](../specs/ui/index.md#images), [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0069-open-links-on-nodes](./0069-open-links-on-nodes.md), [0071-size-images-by-their-proportions](./0071-size-images-by-their-proportions.md), [0073-let-a-plugin-allow-any-origin](./0073-let-a-plugin-allow-any-origin.md)
- [WHATWG Fetch: CORS protocol](https://fetch.spec.whatwg.org/#http-cors-protocol)
- [WHATWG URL Standard](https://url.spec.whatwg.org/)
