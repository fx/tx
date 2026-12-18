# 0081: Pass Bytes to the Page as Bytes

## Summary

Hand the bytes a plugin gives `tx.fetch`, `tx.exec`, `tx.spawn` and `tx.audio` from the web worker to the page as bytes, in a structured-clone message, rather than as an array of numbers in a JSON message, so that data as large as the bounds those capabilities set no longer exhausts the plugin's memory on the web either. Completes on the web what [0080](./0080-pass-bytes-to-the-host-as-bytes.md) did on the desktop, and implements the bullet on bytes in [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0080

## Motivation

- On the web the plugin's worker still turns the bytes of a request into an array of numbers inside its JSON message to the page, as [0080](./0080-pass-bytes-to-the-host-as-bytes.md) left it. An array of numbers costs about sixteen bytes for each byte, and its JSON text several more, so a few MiB of data fails the plugin on the web although the same data reaches the host on the desktop.
- `tx.audio` takes up to 32 MiB of data in one `play`, and `tx.exec` sets no bound on `stdin` of its own: on the web neither can be given data near those sizes today.
- The page already hands bytes to the worker as a `Uint8Array` in a structured-clone message; only the worker's direction still expands them.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, for the web worker's message in the worker harness (`crates/tx-plugin/tests/worker.rs`), whose stand-in for `postMessage` takes what a structured clone takes — of an object its own enumerable string-keyed properties, of an array its elements, its `length` and its own enumerable string-keyed properties — and, as a structured clone does, refuses a detached array and shares a view onto a `SharedArrayBuffer` rather than copying it.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Data as large as the bound on one playback MUST be tested reaching the page whole, its length and its content, through `tx.audio` data, `tx.exec` input and a playback write, with the harness's isolate bounded at the default memory bound, and the plugin's array MUST be tested left whole after the request; the tests 0080 added for the bytes taken on the web — a view onto part of a buffer, a lying subclass, a later change, a detached array, a forged object with and without its own iterator, and a `Uint8Array` with a replaced prototype — MUST keep their outcomes; a view onto the whole of a `SharedArrayBuffer` and onto part of one MUST be tested reaching the page with its elements at the call, unchanged by a later change; and the page MUST be tested refusing a request message of any other shape as not understood, its rule on own keys tested directly as well as through the harness.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- On the web, the bytes of a capability's request MUST cross from the worker to the page as bytes, without being expanded inside the plugin's isolate, and without being copied there unless the view is onto shared memory, so they MUST cost the plugin's memory nothing beyond the plugin's own array, save one copy of a view onto shared memory.
- The bytes the page is given MUST be those [0080](./0080-pass-bytes-to-the-host-as-bytes.md) sets: the elements of the view when the request is handed to the page, whatever a subclass defines, none from a detached array, and unchanged by a later change to the array, a view onto shared memory included.
- The plugin's array MUST be left as it was: handing it to the page MUST NOT detach it. Deciding how to hand it over MUST NOT run plugin code.
- The request's id, kind and JSON MUST reach the page as they do today, and every other message between the worker and the page MUST stay as it is. A request message of any other shape MUST be refused by the page as one it does not understand.

## Design

The worker posts a request as an object, built without a prototype, holding `request`, the JSON text of the request's id, kind and JSON, and, when the request has bytes, `bytes`, a `Uint8Array`. This mirrors the object the page already posts the worker when it settles a request, `{settle, bytes}`. Every other message the worker posts stays JSON text.

The worker posts the plugin's own `Uint8Array` as it is. `postMessage` clones the message when it is called, before any plugin code runs again, and takes a typed array's elements from its internal slots — its buffer, offset and length — so a subclass, a replaced prototype or a later change to the array cannot change what the page receives. When the length the captured `%TypedArray%.prototype` getter reads is 0 — an empty, a detached or an out-of-bounds view — the worker posts a new empty `Uint8Array`, made with the constructor it captured before any plugin code ran, in its place, since a structured clone refuses a detached buffer. A structured clone shares a view onto a `SharedArrayBuffer` rather than copying it, so for such a view the worker posts a new `Uint8Array` of the view's length, made with the captured constructor and filled from the view by the captured `%TypedArray%.prototype.set`, which reads the view's internal slots. The worker reads the view's buffer with the captured `%TypedArray%.prototype` `buffer` getter and tells a shared buffer by applying the captured `SharedArrayBuffer.prototype` `byteLength` getter to it, which throws for any other buffer; none of these runs plugin code. Where the worker has no `SharedArrayBuffer`, no buffer is shared.

The page reads a message that is text as before. A structured clone keeps only an object's own enumerable string-keyed properties, and keeps an array an array with its `length`. An object is a request only when its own keys as it arrives — all of them, enumerable or not, symbols included, so an array's `length` counts — are exactly `request`, which is text, or exactly `request` and `bytes`, which is a `Uint8Array` the page copies out of its view; the first is a request without bytes. Any other value — another key, `bytes` present with any other value, `undefined` included, or `request` not text — is a message the page does not understand. The worker sets `bytes` only when the request has bytes. The page and the worker harness decide the shape with one shared function, so the rule is tested natively. The page no longer reads a request from JSON text.

### Decisions

- **A view onto an `ArrayBuffer` is posted as it is, neither copied nor transferred.** A copy inside the isolate would cost the plugin the size of the data again; transferring the buffer would detach the plugin's array, which the plugin may still use. A structured clone copies the data outside the isolate when the message is posted.
- **A structured clone copies the view's whole buffer.** The page is given the buffer behind a view onto part of one and takes the view's elements from it, so even a small view onto a large buffer costs a clone the size of that whole buffer outside the isolate. This change sets no bound on that copy: the web enforces no memory bound on the plugin's worker, as [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) records, so the buffer is bounded only by what the browser lets the worker allocate.
- **An empty view is replaced, not posted.** A structured clone throws on a view whose buffer is detached; an empty array in its place gives the page the empty bytes 0080 sets for a detached array.
- **A view onto shared memory is copied in the isolate.** `tx` does not make its page cross-origin isolated, and a worker of a page that is not has no `SharedArrayBuffer`, but the worker does not depend on that: a view onto shared memory would be cloned as shared, and a later change to it would reach the page. Such a view costs the plugin its length again, once, for the copy the clone then takes.

### Non-Goals

- Any change to the desktop path, which already passes bytes as bytes under 0080.
- Any change to the page's direction, which already hands bytes to the worker as a `Uint8Array`.
- Any change to a reply or any other message the worker sends the page.
- New bounds on `stdin` or a `fetch` body, or any change to the bounds that hold today.
- Any new member of `tx.fetch`, `tx.exec`, `tx.spawn` or `tx.audio`.

## Tasks

- [x] Post a request's bytes from the web worker to the page as a `Uint8Array` in a structured-clone message, the plugin's view as it is and a new empty array for an empty one, read them on the page, copy a view onto shared memory, and refuse a request message of any other shape; tests for data as large as the bound on one playback reaching the page whole through `tx.audio` data, `tx.exec` input and a playback write at the default memory bound, the plugin's array left whole, and a request message of another shape; state in the Plugin System spec how bytes cross to the page

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities)
- Related changes: [0080-pass-bytes-to-the-host-as-bytes](./0080-pass-bytes-to-the-host-as-bytes.md), whose first Non-Goal, keeping the web's array of numbers, this change supersedes
- [HTML: Structured serialization](https://html.spec.whatwg.org/multipage/structured-data.html#structuredserializeinternal)
