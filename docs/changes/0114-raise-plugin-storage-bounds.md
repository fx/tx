# 0114: Configure Plugin Storage Bounds

## Summary

Plugins can declare their own `tx.storage` bounds on the desktop and web, up to 128 MiB under one key and 512 MiB for keys and values together. The existing 4 MiB and 64 MiB defaults still apply where a plugin omits a bound. Implements the amended [Config: The Bounds](../specs/config/index.md#the-bounds) and [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits).

**Spec:** [Config](../specs/config/)
**Status:** complete
**Depends On:** 0064

## Motivation

A plugin that saves a document under one key has to split it when its JSON grows past 4 MiB. The pieces take separate writes, so an interrupted save can leave parts of two revisions. Even in pieces, a document over 64 MiB cannot fit.

## Requirements

### Testing Requirements

Follow [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration).

- Automated tests MUST cover a value and a total at their bounds and one byte over, counting the key in the total, and a plugin reading and growing a value stored at the former bound.
- Check large writes and reads on the desktop and through the built bundle in a browser, including what happens to a write at [stopping](../specs/plugin-system/index.md#stopping).

### Functional requirements

- Both targets MUST enforce each plugin’s declared bounds or the defaults. A write that exceeds either bound MUST reject with the bound in force and leave the existing value intact.
- The storage object grants storage and accepts optional whole MiB bounds. Existing boolean declarations and their approvals retain the defaults. Increases above a default require approval as described by [Plugin System: Approval](../specs/plugin-system/index.md#approval).
- A replacement MUST count the new value in place of the old. The 80-byte key and 10,000-key bounds, and storage format MUST stay as they are. Reading, listing and removing existing data remain available after lowering a bound.

## Design

The targets share the checks in `tx-plugin`. The host checks the length of the key in UTF-8 and the length of the compact JSON before asking the store to measure the keys and values that would remain after replacement. Existing files and IndexedDB entries need no conversion.

The shared JSON scanner finds quotes in whole strings and counts preceding backslashes to distinguish escaped quotes. It copies whole spans between runs of whitespace outside strings. On the web the worker sends the storage request as JSON after a short header, avoiding a second round of escaping. The page parses the request once, using it both to count writes and removals a stop must wait for and to perform the operation. For a read the page sends the stored JSON back as UTF-8 bytes. The worker decodes and parses it directly. Quoting that JSON twice could expand a value full of backslashes past the browser’s string length limit.

### Decisions

- **Independent declarations within ceilings.** Defaults preserve existing behavior and the 512 MiB ceiling leaves room for several 128 MiB values. The effective value bound must be strictly less than the effective total because keys count. An empty object uses the defaults.
- **Approval follows existing bounds.** A raised storage bound is shown and recorded for the plugin that asks for it. It does not contribute to a provider’s reach.
- **Memory stays separate.** A plugin needs room for a value, its JSON and temporary copies. The desktop memory declaration already lets it ask for more. The plugin guide describes the cost of large values and when to save them.

### Non-Goals

- A user or deployment setting, a change to the default memory or time bounds, or a guarantee of disk or browser space.
- Changes to the storage of a browser module served by `tx web`.

## Tasks

- [x] Parse, approve and enforce per-plugin storage bounds, verify the defaults and existing data, and update both specs and the plugin guide.
  - [x] Scan large JSON strings in spans and preserve escaped quotes.
  - [x] Send the JSON once, reuse the parsed request on the web, and test a value larger than 4 MiB through a reload.
  - [x] Return stored JSON as UTF-8 bytes on the web. On both targets, read back a 128 MiB value after rejecting a replacement one byte larger.

## Open Questions

None.

## References

- [Config: The Bounds](../specs/config/index.md#the-bounds)
- [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits)
- [0064-move-plugin-storage-out-of-the-document](./0064-move-plugin-storage-out-of-the-document.md)
