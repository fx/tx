# 0098: Relay Requests of Web Faces

## Summary

Give `fetch` and `storage` to web faces. A face's request goes through `tx web`, which holds it to the origins the plugin and its providers declare and can add a credential the browser never sees. Values a face stores stay in the browser. Implements [Web Faces: Requests to Other Origins](../specs/web-faces/index.md#requests-to-other-origins) and [Web Faces: Credentials](../specs/web-faces/index.md#credentials).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0094, 0097

## Motivation

- A face can show nothing that comes from a service: its page may connect only to its own server.
- Opening the page to other origins would help little. A service has to allow each page that asks, most do not, and a token for one would have to be kept in every browser.
- Code shared by a screen and a face stops at the first `tx.fetch` or `tx.storage`.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, the server's and the page's as [0097](./0097-serve-web-faces.md) runs them, with a local HTTP server as the origin. Coverage does not count TypeScript, so this list names what MUST be tested.
- The relay: an origin of the plugin, of a provider used in turn, of neither, and `true`; a redirect inside and outside that reach; a request without the relay's header, and a preflight; a face that stops being served while its page is open; an origin that answers with an error, cannot be reached, or goes silent while the page closes, at once and after a redirect; a `host` header from the face; the face's own `origins`, inside the reach, outside it, empty, and with a reach of `true`; a body at and over its bound, and bodies together over theirs; headers over the bound each way, and a `tx-request` over it sent without the shell.
- Credentials: set, replaced, listed and removed while the server runs; two set at once for different origins, one for an origin longer than a key may be, and one set, used and removed under different spellings of its origin, an IPv6 address among them; one a face's own header would override; one in `authorization` and one in another header, each across a redirect to another origin, one with a credential of its own included, the second also with `origins` that leave its origin out; that no value is in any output or answer of `web`; an origin's `set-cookie`, once and repeated, missing from the answer; malformed input, and each header `--header` refuses, in any case.
- `tx.fetch` in a page: streamed and not, text and bytes, non-ASCII header values, a refusal, and `close()`. `tx.storage` in a page: each function, each kind of value refused, and two plugins with one key.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The relay, credentials and the two members of `tx` MUST behave as [Web Faces](../specs/web-faces/) states.
- `web` MUST declare `fetch` as `true`, since the origins are those of whatever is installed, and `storage`. Both widen what was approved, so the update that brings them withholds `web` until the user approves it again.

## Design

**On the wire.** The shell sends every request as `POST /-/fetch/<plugin>`. The header `tx-request` holds `{url, method, headers, origins}` as JSON with every character outside ASCII escaped, and the body is the request's. When the origin answered, the relay answers with status 200, the origin's status and headers, `set-cookie` left out, in `tx-response` in the same form, and its body as it arrives, as `application/octet-stream`. Each of the two headers is at most 32 KiB: the shell rejects a longer request, the relay refuses one with 431 before it parses it, and it answers 502 for an origin's headers that would pass it. Without `tx-response` the answer is the relay's own refusal, with the reason as text, so the two are never confused.

**Reach.** The relay computes the origins from the current listing and passes them as the `origins` of [0094](./0094-narrow-a-request-to-given-origins.md), so the host checks the address and every redirect. When the face gave `origins` too, it passes those in both. When one of the plugins declares `true`, it passes the face's list alone, or none. Origins compare as they do in the host: a declared one as it is written, apart from case, a default port and the form of an IPv6 address, and one the face gave or an address as a URL parser reads it. An address whose origin the relay cannot read is refused with 400, since a credential for it would be missed: the page sends it as a browser writes it.

**Credentials.** Each is one value in the storage of `web`, `{origin, header, value}`, read for each request. Its key is `credential/` and the SHA-256 of the origin in hexadecimal, the origin written in the one form the host compares: lower case, no default port and an IPv6 address in its shortest form. It is a digest since a key has at most 80 bytes; with a key for each, two commands at once lose nothing. The host drops `authorization`, `cookie` and `proxy-authorization` when a redirect changes origin. For a credential in any other header the relay passes that one origin as `origins`, if the list it would pass otherwise allows it, so such a redirect fails.

**Bodies.** The request's is held whole, since `tx.fetch` takes no stream. One over 8 MiB is refused with 413, and one that would take those held together past 64 MiB, a quarter of the memory of `web`, with 503. The answer's is the `body` of a streamed `tx.fetch`, which the host closes when the page goes away.

### Decisions

- **A header no other site can send.** A page elsewhere can make a browser post to this server, but not with a header of its own unless the server allows it, and it allows none. Checking `Origin` as well would refuse nothing more, and would fail behind a proxy that changes `Host`.
- **Any origin for `web`, narrowed for each request.** Rejected: a list in the manifest of `web`, which cannot know what else is installed.
- **Credentials belong to the server.** Whoever runs it stores a token once, and it stays out of every browser and every face's code. Rejected: one for each plugin, since [any face can ask in any plugin's name](../specs/web-faces/index.md#trust).
- **`set-cookie` is left out.** An origin may answer a request that carries a credential with a session cookie, which would do in its place, and the face could read it from the headers.
- **Read from standard input.** An argument would be left in the shell's history and shown in the list of processes.
- **Storage in the browser.** Rejected: the plugin's storage on the server. `tx.storage` reaches only the values of the plugin that calls it, and everyone who opens the page would share one set.

### Non-Goals

- Cookies, WebSockets and streamed request bodies.
- Relaying for anything but the server's own pages.
- Encrypting a stored credential, or one that differs between users.
- The web target: `tx.listen` is refused there, so the split below is not by platform.

## Tasks

A `tx` release that has 0094 MUST exist first. The pull request that adds the relay raises the marketplace's range to it, raises its `version` and adds to `versions`, as [Web Faces: The Standard Marketplace](../specs/web-faces/index.md#the-standard-marketplace) requires.

- [x] Relay, one pull request: `/-/fetch/`, the reach, `tx web credential`, the two capabilities, the range; server tests; the manual's account of credentials and of who can use them
- [x] Storage, one pull request: `tx.storage` in the page with its declarations; page tests; the manual's account of it
- [x] Requests, one pull request: `tx.fetch` in the page with its declarations; page tests; the manual's account of it

## References

- Spec: [Web Faces](../specs/web-faces/), [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses), [Config: Reading and Writing](../specs/config/index.md#reading-and-writing)
- Related changes: [0084-slow-a-stream-to-its-reader](./0084-slow-a-stream-to-its-reader.md), [0094-narrow-a-request-to-given-origins](./0094-narrow-a-request-to-given-origins.md), [0097-serve-web-faces](./0097-serve-web-faces.md)
- [Fetch: CORS protocol](https://fetch.spec.whatwg.org/#http-cors-protocol)
