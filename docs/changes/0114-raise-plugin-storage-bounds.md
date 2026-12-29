# 0114: Raise Plugin Storage Bounds

## Summary

`tx.storage` accepts up to 128 MiB of JSON under one key and up to 512 MiB of keys and values per plugin on the desktop and on the web. Implements the amended [Config: The Bounds](../specs/config/index.md#the-bounds) and [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits).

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

- Both targets MUST allow a value of up to 128 MiB as compact JSON within the 512 MiB total. A write that exceeds either bound MUST reject without changing the stored value.
- A replacement MUST count the new value in place of the old. The 80-byte key and 10,000-key bounds, storage format and approvals MUST stay as they are.

## Design

The targets share the checks in `tx-plugin`. The host checks the length of the key in UTF-8 and the length of the compact JSON before asking the store to measure the keys and values that would remain after replacement. Existing files and IndexedDB entries need no conversion.

The shared JSON scanner finds quotes in whole strings and counts preceding backslashes to distinguish escaped quotes. It copies whole spans between runs of whitespace outside strings. On the web the worker sends the storage request as JSON after a short header, avoiding a second round of escaping. The page parses the request once, using it both to count writes and removals a stop must wait for and to perform the operation.

### Decisions

- **A fixed total of 512 MiB.** Three maximum-sized values fit with their keys and leave space for smaller records. Four such values with distinct keys would exceed the total.
- **Memory stays separate.** A plugin needs room for a value, its JSON and temporary copies. The desktop memory declaration already lets it ask for more. The plugin guide describes the cost of large values and when to save them.

### Non-Goals

- A new manifest setting, a change to the default memory or time bounds, or a guarantee of disk or browser space.
- Changes to the storage of a browser module served by `tx web`.

## Tasks

- [x] Raise the shared bounds in `tx-plugin`, test the limits and existing data, and update both specs and the plugin guide.
  - [x] Scan large JSON strings in spans and preserve escaped quotes.
  - [x] Send the JSON once, reuse the parsed request on the web, and test a value larger than 4 MiB through a reload.

## Open Questions

None.

## References

- [Config: The Bounds](../specs/config/index.md#the-bounds)
- [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits)
- [0064-move-plugin-storage-out-of-the-document](./0064-move-plugin-storage-out-of-the-document.md)
