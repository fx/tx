# 0080: Pass Bytes to the Host as Bytes

## Summary

Hand the bytes a plugin gives `tx.fetch`, `tx.exec`, `tx.spawn` and `tx.audio` to the desktop host as bytes, rather than as an array of numbers built inside the isolate, so that data as large as the bounds those capabilities set no longer exhausts the plugin's memory on the way out. Implements the bullet on bytes in [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0076, 0077, 0078

## Motivation

- The plugin runtime turns every `Uint8Array` it hands the host into an array of numbers first, because that is the only shape the desktop host takes. In the isolate an array of numbers costs about sixteen bytes for each byte, so a few MiB of data passes the 64 MiB memory bound and fails the plugin, although the data itself is well within it.
- `tx.audio` takes up to 32 MiB of data in one `play`, and `tx.exec` sets no bound on `stdin` of its own: neither can be given data near those sizes today.
- `tx.audio` and `tx.exec` copy the plugin's array inside the isolate before handing it over, so that a subclass that overrides its iterator cannot change the bytes that are sent; the copy costs the plugin the size of the data once more.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; the behavior this change sets MUST be the same on the desktop and the web, tested natively on the desktop and, for the web worker's conversion of the bytes into its message, in the worker harness (`crates/tx-plugin/tests/worker.rs`).
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Data as large as the bound on one playback MUST be tested reaching the host through `tx.audio` and through `tx.exec` at the default memory bound; the bytes taken MUST be tested for a view onto part of a buffer, a subclass that overrides its iterator, its length and its tag, an array changed after the request is handed to the host, a detached array, an object that only claims to be a `Uint8Array` — made from `Uint8Array.prototype`, with or without an iterator of its own — and a `Uint8Array` whose prototype was replaced, on the desktop and the web.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The bytes a capability takes from a `Uint8Array` MUST be the elements of the view when the request is handed to the host — its own offset and length into its buffer, whatever a subclass defines for iterating, its length or its tag — and none from a detached array. Changing the array after the request is handed to the host MUST NOT change what reaches it. The capability checks and serialises the rest of the request first, so plugin code that runs during that check, such as a `toJSON` or a getter, can still change the array; that changes only what the plugin itself sends.
- On the desktop, the bytes MUST cross to the host without being expanded inside the isolate, and MUST cost the plugin's memory nothing beyond the plugin's own array.
- Whether a value is a `Uint8Array` MUST be decided by the value, not by its prototype, at every capability that takes bytes: a value given where bytes are taken that is neither a `Uint8Array` nor one of that field's other accepted forms — a string where the capability accepts text, or the field left out where it is optional — MUST make the call reject with a `TypeError` and send nothing, as MUST a value that only claims to be one, such as an object made from `Uint8Array.prototype` with an iterator of its own, and a `Uint8Array` whose prototype was replaced MUST be taken as one. Because the decision never consults the prototype, a `Proxy` whose `getPrototypeOf` trap throws, given where bytes are taken, MUST reject with that capability's `TypeError` rather than with the trap's own error, as it did before. Because the host now takes the view's elements itself, rather than the isolate copying or expanding them first, a detached `Uint8Array` MUST reach the host as empty bytes, with no error, where it used to make the call reject during that copy or expansion. These are the only two outcomes that change: every other check and error of `tx.fetch`, `tx.exec`, `tx.spawn` and `tx.audio` MUST stay as it is.
- On the web, the message the worker sends the page MUST stay as it is, and MUST carry the same bytes the desktop host is given.

## Design

The runtime decides whether a value is a `Uint8Array` with one predicate, shared by every capability that takes bytes: the tag `%TypedArray%.prototype` reports for the value, read through the getter it captured before any plugin code ran, which answers from the value itself — a subclass and a replaced prototype cannot change it — and which a value that is not a typed array answers with `undefined`; should it throw, the value is not one either. A value the predicate accepts is passed to the host as it is; any other value takes the path it takes today for a value that is not a `Uint8Array`: a string where the capability accepts text, or the field left out where it is optional, is accepted as before, and every other value makes the call reject with the same `TypeError`. The predicate never reads the value's prototype, so a `Proxy` whose `getPrototypeOf` trap throws no longer rejects with the trap's error, as it did when `instanceof` decided, but with the capability's `TypeError`. And since nothing copies or expands the view inside the isolate any more, a detached `Uint8Array`, which used to make the call reject during that copy or expansion, now reaches the host as empty bytes with no error. These are the only two outcomes that change; every other check and error stays as it is. Nothing is copied into a new `Uint8Array`, which would build one from whatever a forged object's iterator yields. The copies `tx.audio` and `tx.exec` made before handing the array over are dropped, since the host now takes the elements of the view itself, when the request is handed to it.

On the desktop the host takes the array as a typed array and copies the elements of its view into memory of its own before any JavaScript runs again, so the copy is the host's and a later change to the array cannot reach it. A detached array has no elements and gives no bytes.

On the web the worker still sends the page an array of numbers in its JSON message, which it now builds from the view by index up to the view's length, read through the captured `%TypedArray%.prototype` getter, so a subclass that overrides `length` cannot change how many bytes are sent.

### Decisions

- **One exception to the rule against `unsafe` code.** The engine binding offers the bytes of a typed array only through an `unsafe` call, because the slice it returns is valid only until JavaScript runs again. The desktop host reads them in one function that does nothing but copy the slice into a vector, and that function carries `#[expect(unsafe_code, reason = "…")]`, the one exception form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows. No JavaScript runs while the slice is alive.
- **The tag, not `instanceof`, decides what is a `Uint8Array`.** `instanceof` is answered by the prototype chain a plugin controls, so it accepts an object made from `Uint8Array.prototype` and refuses a `Uint8Array` whose prototype was replaced; the tag getter answers from the value itself, and so never runs a `getPrototypeOf` trap, whose error a plugin's `Proxy` no longer gets back in place of the capability's `TypeError`.

### Non-Goals

- A binary channel between the web worker and the page: the web keeps its JSON message and its array of numbers, and the size of data the web can pass is not changed.
- Any change to the bytes the host hands a plugin, which already cross as a `Uint8Array`.
- New bounds on `stdin` or a `fetch` body, or any change to the bounds that hold today.
- Any new member of `tx.fetch`, `tx.exec`, `tx.spawn` or `tx.audio`.

## Tasks

- [x] Decide what is a `Uint8Array` by its tag in one predicate every capability that takes bytes uses, pass the plugin's `Uint8Array` to the host as it is when the request is handed to it, drop the copies in `tx.audio` and `tx.exec`, take the bytes on the desktop as a typed array copied out when the request is handed to it, and build the web's array of numbers from the view; tests for data as large as the bound on one playback through `tx.audio` and `tx.exec`, and for a view onto part of a buffer, a lying subclass, a later change, a detached array, a forged object with and without its own iterator, and a `Uint8Array` with a replaced prototype, on the desktop and the web
- [x] State in the Plugin System spec how bytes are taken from a `Uint8Array`

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities)
- Related changes: [0076-pass-bytes-to-exec-stdin](./0076-pass-bytes-to-exec-stdin.md), [0077-spawn-running-programs](./0077-spawn-running-programs.md), [0078-play-audio](./0078-play-audio.md)
- [ECMAScript: `get %TypedArray%.prototype[%Symbol.toStringTag%]`](https://tc39.es/ecma262/#sec-get-%typedarray%.prototype-%symbol.tostringtag%)
