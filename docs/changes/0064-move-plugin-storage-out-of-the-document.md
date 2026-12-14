# 0064: Move Plugin Storage Out of the Document

## Summary

Move plugin values out of `config.json` into storage of their own — on the desktop one file per key under `storage/<marketplace>/<plugin>` in the data directory, on the web IndexedDB per deployment instead of `localStorage` — add `tx.storage.list(prefix?)`, replace the 1 MiB bound on a plugin's whole entry with bounds on a key, a value, the number of keys and the total, and drop the rule that storage is no place for a credential. Implements [Config: Storage and Persistence](../specs/config/index.md#storage-and-persistence), [Plugin Storage](../specs/config/index.md#plugin-storage), [Reading and Writing](../specs/config/index.md#reading-and-writing), [Web Storage](../specs/config/index.md#web-storage) and [The Bounds](../specs/config/index.md#the-bounds) as they now stand, and records [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture).

**Spec:** [Config](../specs/config/)
**Status:** complete
**Depends On:** 0050, 0054

## Motivation

- Every `tx` command that touches state reads `config.json` whole, which is why [0054](./0054-add-plugin-storage.md) bounded a plugin's values to 1 MiB. A chat plugin that keeps its conversations outgrows that in an afternoon, and every value it writes rewrites the host's settings with it.
- A plugin cannot learn which keys it has stored, so a plugin that keeps one value per conversation cannot list its conversations without keeping an index of its own in a single value, which runs into the same bound.
- `localStorage` holds about 5 MiB for a whole origin, shared by every deployment on it, and blocks the page while it writes. IndexedDB holds far more, per origin, without blocking.
- The specs said storage is not a secret store and that a plugin must never keep a credential in it, and left a capability for secrets open. On the web that leaves a plugin that talks to a service nowhere to keep its key but the user's memory, asked for on every run. The maintainer's decision is that there is no secret capability: `tx.storage` is the place, values are unencrypted, and the user is responsible for which plugins they trust, under the trust posture now recorded in [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture).

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Every capability MUST be tested refusing what was not declared, what was declared but not approved, and what the target cannot provide, as well as granting what was approved.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

[Config](../specs/config/) owns the behavior this change implements: the locations, the layout and escaping of key files, hand-editing, `list`, the bounds, the web store, removal with a marketplace, and the sentence on credentials. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- The document reader and writer in `tx-market` MUST stop reading, writing and deleting a `plugins` property. The document becomes the host's alone; a `plugins` property already in a user's document is an undefined top-level property, preserved by every write and read by nothing. No value is migrated: `tx` 3.0.0 is unreleased.
- Escaping and unescaping a key, and recognising a file name as the escaped form of exactly one key, MUST be one pair of functions with no dependency on the file system, so they meet the coverage bar on their own.
- The desktop store MUST write a value atomically — a temporary file in the plugin's directory, flushed and then renamed over the key's file — as approvals are written today, and the temporary file's name MUST NOT be the escaped form of any key.
- The bounds MUST be checked in one place shared by both targets, from the sizes the store reports, so the two targets refuse the same writes.
- The `Shelf` the plugin runtime calls MUST gain listing, and MUST become asynchronous, since IndexedDB answers only asynchronously. The desktop store MAY answer at once.
- `marketplace remove` MUST, where it deletes the marketplace's `plugins` entry today, instead move `storage/<name>` in one rename, when it exists, into a new directory under `removed/` that this removal creates, named after the marketplace with a suffix the host chooses and never an existing directory's name, and skip that step when it does not exist; then delete the approval records and the marketplace; and only then delete what it moved. A failure before the marketplace is gone moves the values back, or names where they are; a failure to delete them afterwards is reported and leaves a directory the next removal deletes. Every step's failure MUST be tested, with every value still readable after each failure that leaves the marketplace installed, and so MUST removing a marketplace that stored nothing, which succeeds, and removing again a marketplace reinstalled under the name of one whose values were left under `removed/`, which moves into a directory of its own, loses nothing, and deletes both.
- On the web no marketplace is removed, so nothing is deleted there; a browser test MUST show a deployment that stops offering a marketplace and offers it again reading its plugins' values back.
- On the web, plugin values MUST be kept in IndexedDB, apart per deployment; approvals stay where they are, in `localStorage`. The existing browser scenario that reads `localStorage` keys MUST be changed to assert that no plugin value is kept there.
- A key, or a `list` prefix, with an unpaired UTF-16 surrogate MUST be refused in the code both targets share, before any store is reached, and MUST be tested refused for all four members on both targets.
- Storage MUST be tested refused to a plugin that did not declare it and to one whose declaration was not approved, for `list` as for the other three members, on both targets. Storage is provided on both targets; a browser without IndexedDB is the one target that cannot provide it, and MUST be tested refusing through a store that reports IndexedDB absent.
- `plugins/api/tx.d.ts` MUST gain `list` on `Storage`, in the same pull request as the host.
- The demonstration marketplace MUST exercise `tx.storage` in full — `read`, `write`, `remove` and `list` with and without a prefix — which it does not today; its `demo` plugin MUST declare `storage`.
- `docs/manual/plugins.md` MUST describe the new locations and layout, escaping, that a key or prefix with an unpaired surrogate is refused, `list`, the bounds, the order in which removing a marketplace moves aside and then deletes its values, that values are unencrypted, and that a plugin may keep a credential there, and MUST drop "Storage is not a secret store: never keep a credential in it".

## Design

### Approach

`tx-market` gains the key escaping and a store for `storage/<marketplace>/<plugin>` beside the approval store: read one file, write one file atomically, remove one file, list a directory's value files, and report the sizes the bounds need. The document module loses its `plugins` entry functions, and `marketplace remove` deletes the marketplace's storage directory where it deleted that entry. `tx-plugin`'s storage request gains a `list` operation with an optional prefix, its `Shelf` becomes asynchronous and gains listing, and the bounds move from the size of one compact entry to the four bounds [Config: The Bounds](../specs/config/index.md#the-bounds) sets. `tx-web` replaces its `localStorage` shelf with one over an IndexedDB database per deployment. The runtime adds `tx.storage.list`.

### Decisions

- **Decision**: One file per key, named by the key escaped with `%XX` for every byte outside `[A-Za-z0-9_-]`, followed by `.json`.
  - **Why**: A write then touches one value and nothing reads a plugin's values whole. An ordinary key reads as its own file name, so hand-editing still works, while `/`, `.`, `..` and the empty key each map to exactly one name that stays inside the plugin's directory. Only the canonical form counts, so two names never mean one key.
  - **Alternatives considered**: One document per plugin, which keeps the whole-read cost and the 1 MiB problem for one plugin; hashing keys to file names, which makes the files unreadable and `list` read every file; SQLite, which the architecture rules out ("the host MUST NOT require a database").
- **Decision**: Removing a marketplace moves its values aside first, when it has any, into a new directory of its own under `removed/`, and deletes them only once the marketplace is gone.
  - **Why**: A rename is atomic, and into a directory no earlier removal used it never lands on or merges into a leftover, so before the marketplace is gone a failure leaves every value either where it was or moved back, and after it a failure leaves only a directory no plugin reads, which the next removal deletes. Deleting first would lose some values when the deletion, or the removal after it, fails part-way. A marketplace that never stored a value has no `storage/<name>`, and its absence is not a failure: only a move that is attempted and fails stops the removal.
  - **Alternatives considered**: Deleting values after the marketplace, in place, which leaves them under `storage/` for a different marketplace installed under the same name to read; having `marketplace add` delete what it finds there, which would break seeding values before a marketplace is installed.
- **Decision**: A key or prefix with an unpaired UTF-16 surrogate is refused on both targets.
  - **Why**: It has no UTF-8 form, so it cannot name a file, be measured against the key bound, or sort alike on both targets; IndexedDB could store it, which would let the web accept keys the desktop cannot.
  - **Alternatives considered**: Replacing the surrogate with U+FFFD, which would let two keys name one value.
- **Decision**: A key is at most 80 bytes of UTF-8.
  - **Why**: Escaped, a byte becomes at most three, so the longest file name is 240 bytes plus `.json`, inside the 255-byte name limit of common Linux file systems whatever the key holds.
  - **Alternatives considered**: Bounding the escaped name instead, which makes the bound depend on which characters a key uses and is hard to explain to an author.
- **Decision**: A value is at most 4 MiB.
  - **Why**: It equals the largest `fetch` response, so a plugin can keep what it fetched, and a value read into the plugin whole stays well inside the 64 MiB of plugin memory even once parsed.
  - **Alternatives considered**: 1 MiB, which a long conversation outgrows; 16 MiB, which leaves a parsed value a quarter of plugin memory.
- **Decision**: A plugin holds at most 10,000 keys.
  - **Why**: A listing of every key then holds at most 800,000 bytes of keys in UTF-8, a fraction of the 4 MiB one value may hold, and a directory of that size is quick to read. A listing, like a read, is a result of the host, which the 1 MiB bound on a call between plugins does not cover; the form it takes to cross into the plugin may be larger than its keys' UTF-8, as a read's may be larger than its value as stored, and is bounded by the count and the key length, not by a byte bound of its own.
  - **Alternatives considered**: No count, which lets a listing exceed any result a plugin is otherwise handed; paging `list`, which no planned use needs.
- **Decision**: A plugin holds at most 64 MiB in all, measured as the sum of its keys and its values as stored.
  - **Why**: Sixty-four times the old bound, room for thousands of values of ordinary size, and still small enough that a runaway plugin cannot fill a disk or a browser's quota for the origin. Measuring values as stored lets the desktop measure by file size, without parsing a file a user edited by hand.
  - **Alternatives considered**: 256 MiB, which several deployments on one origin could not all use within a browser's quota; no total, which leaves a runaway plugin unbounded.
- **Decision**: `list` resolves sorted by code point.
  - **Why**: Directory order and IndexedDB order differ; one order the host imposes is the same on both targets and in tests. Code point order is what Rust sorts strings by.
  - **Alternatives considered**: Unspecified order, which plugins would sort themselves and tests could not assert.
- **Decision**: A value file that does not parse rejects a read of its key and is still listed; a write replaces it.
  - **Why**: Each key is its own file, so replacing one no longer risks discarding anything else, which was why a corrupt document rejected writes. Listing it lets the plugin find and repair or remove it.
  - **Alternatives considered**: Rejecting writes too, which leaves a plugin no way to recover from one bad hand edit.
- **Decision**: No secret capability, no OS keyring, no masked input; values are unencrypted and a plugin may keep a credential among them.
  - **Why**: The maintainer's decision, recorded in [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture). Encryption the host could undo without the user would not protect a value from another program running as the user.
  - **Alternatives considered**: A secret capability backed by the operating system's store, which does not exist on the web and would have asked the user for every secret on every web run.
- **Decision**: Approvals stay in `localStorage` on the web.
  - **Why**: They are a few hundred bytes per marketplace and read synchronously at start; moving them is no part of what plugins asked for.
  - **Alternatives considered**: Moving them into IndexedDB with the values, which turns the approval check asynchronous for no gain.

### Verification Gates

- IndexedDB is expected to be available to the page that hosts the bundle in headless Chromium under both WebGPU and WebGL 2, to keep a 3 MiB value across a reload, and to keep two deployments' databases apart. The implementer MUST confirm each in the browser test harness before relying on it, and MUST stop and report to the maintainer if the harness's browser refuses a value below the bounds.

### Non-Goals

- A capability for secrets, the operating system's keyring, and masked text input.
- Migrating values a development build kept under `plugins` in `config.json`.
- Moving approvals out of `localStorage`.
- Subscribing to changes, transactions over several keys, and locking across processes.
- Escaping capital letters for case-insensitive file systems, left open in [Config: Open Questions](../specs/config/index.md#open-questions).

## Tasks

- [x] The desktop store
  - [x] Key escaping, unescaping and canonical recognition in `tx-market`, with tests for an ordinary key, `/`, `.`, `..`, `%`, the empty key, a multi-byte key, a lowercase escape, a needless escape, and escapes that are not UTF-8
  - [x] The store over `storage/<marketplace>/<plugin>`: read, atomic write, remove and list; a path in the way that is not a directory; a value file that does not parse; files that are not values left alone and uncounted; nothing created by reading or listing; tests in `tx-market`
  - [x] Drop the `plugins` property from the document module, preserving one already present; tests that a document holding one keeps it through a host write
  - [x] `marketplace remove` moves `storage/<name>`, when it exists, into a new directory under `removed/` whose name no directory there has, choosing another when the first is taken; removes the approvals and the marketplace, then deletes what it moved; succeeds without creating anything under `storage` or `removed/` for a marketplace that stored nothing; moves the values back, or names where they are, when a later step fails; reports a leftover it cannot delete, and deletes earlier leftovers; tests in `tx-market` and `tx-cli` for a failure at every step, for a name already taken under `removed/`, and for a leftover from an earlier failed deletion with the same name reinstalled, storing values and removed again, both when that removal succeeds and when it fails after the move — no collision, nothing lost, the leftovers deleted
- [x] The capability on both targets
  - [x] `tx-plugin`: the `list` operation with its optional prefix, a prefix that is not a string, and a key or prefix with an unpaired surrogate refused before any store is reached; an asynchronous `Shelf` with listing; the four bounds checked in one place; the removal never refused; tests in `tx-plugin`, including each bound refused without a change and a write that replaces a value measured as replacing it
  - [x] `tx.storage.list` in the plugin runtime, in the desktop engine and the web worker
  - [x] `tx-cli`: the desktop shelf over the new store; launch tests that a plugin's values survive a run, that two plugins with one key stay apart, that a hand-edited file is read and listed, and that a corrupt `config.json` leaves storage working
  - [x] `tx-web`: the shelf over IndexedDB per deployment; refusal when IndexedDB is absent through a store that reports it so
  - [x] Refusal tests for all four members on both targets: undeclared, unapproved, a key or prefix with an unpaired surrogate, and IndexedDB absent on the web
  - [x] Browser scenarios under WebGPU and WebGL 2: a 3 MiB value and a listing across a reload, two plugins with one key, two deployments on one origin kept apart, a deployment that stops offering a marketplace and offers it again reading its values back, nothing of a plugin's in `localStorage`, and every point of the verification gate
- [x] Declarations, demonstration and manual
  - [x] `plugins/api/tx.d.ts`: `list` on `Storage`
  - [x] The demonstration's `demo` plugin declares `storage` and gains a screen that writes, reads, lists with and without a prefix, and removes values, each from a key
  - [x] `docs/manual/plugins.md`: the data directory and storage sections, the bounds table, the web deployments paragraph and the migration table, as the functional requirements list
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None that block this change. Whether escaping should also cover capital letters, for file systems that do not tell case apart, is open in [Config: Open Questions](../specs/config/index.md#open-questions); `tx` 3.0.0 runs on no such file system.

## Risks

- Two `tx` processes writing one plugin's values at once can together take it past the total or the key count, because each measures before it writes. The bounds guard against a runaway plugin, not an accounting error, as [Config: The Bounds](../specs/config/index.md#the-bounds) records; no lock is added.
- Changing `Shelf` to asynchronous touches every caller in both engines and the router. It is the largest part of the diff and carries no behaviour of its own; review it apart from the store.

## Shared Sections

This change, [0065](./0065-stream-fetch-responses.md) and [0066](./0066-let-plugins-sleep.md) each add rows to [Plugin System: Initial Limits](../specs/plugin-system/index.md#initial-limits) and change the plugin API declarations and the manual's capability sections. This change depends on neither, and neither on it; 0065 depends on 0066. [0068](./0068-paste-into-screens.md) also adds a row to Initial Limits and changes the plugin API declarations and the manual, and depends on none of these, nor they on it. Whichever lands later merges its rows and members beside the earlier's.

## References

- Spec: [Config](../specs/config/), [Plugin System](../specs/plugin-system/), [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture)
- Related changes: [0050-add-the-web-target](./0050-add-the-web-target.md), [0054-add-plugin-storage](./0054-add-plugin-storage.md)
