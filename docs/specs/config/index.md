# Config

## Overview

`tx` persists a small amount of state per user: the host's own settings, and the values plugins choose to keep between runs. On the desktop all of it lives in one JSON document at a fixed, documented location, so a user MAY read, hand-edit, or pre-seed it without running any `tx` command. On the web the same values live in the browser that created them.

This spec owns that document and the `storage` capability, `tx.storage`, through which a plugin reads and writes its own values and nothing else. [Plugin System: Capabilities](../plugin-system/index.md#capabilities) names the capability and gates it: a plugin MUST declare `storage` in its manifest, and the user MUST have approved it, before any call succeeds.

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. [Change 0054](../../changes/0054-add-plugin-storage.md) plans the work.

## Background

Plugins are isolated and have no file access, per [Plugin System: Isolation](../plugin-system/index.md#isolation). Persisting a value is therefore something only the host can do on a plugin's behalf, and the host decides what each plugin can see. A plugin sees its own values. It cannot see another plugin's, and it cannot see the host's.

The host has settings of its own to keep as well — in `tx` 3.0.0, the list of marketplaces a user wants installed. Keeping them in the same document as plugin values gives a user one file to read, edit, back up, or seed on a new machine.

Related specs: [Architecture: State Ownership](../architecture/index.md#state-ownership) owns who may hold state and where. [Plugin System](../plugin-system/) owns capabilities, approval, and the configured-marketplace list.

## Requirements

### Storage and Persistence

- On the desktop, everything this spec persists MUST live in one document per user, independent of the current working directory, so the same value is read wherever `tx` is run from.
- The document MUST be named `config.json` inside a `tx` subdirectory of the platform's per-user data directory: `$XDG_DATA_HOME/tx` when that variable is set to an absolute path, otherwise `~/.local/share/tx`, on Linux and other non-Windows, non-macOS platforms; `~/Library/Application Support/tx` on macOS; and `%LOCALAPPDATA%\tx`, falling back to `%APPDATA%\tx`, falling back to `~/AppData/Local/tx` when neither is set, on Windows. macOS and Windows are not supported targets of `tx` 3.0.0, per [Architecture: Platforms and Distribution](../architecture/index.md#platforms-and-distribution); their locations are reserved for when they are. This is the same directory installed marketplaces live under.
- This location MUST be fixed and documented, not an implementation detail, so a user or an external script can locate and hand-edit the file without running any `tx` command.
- The document's top level MUST be a JSON object. Its properties are the host properties [Host Properties](#host-properties) defines and the `plugins` property [Plugin Storage](#plugin-storage) defines.
- A top-level property that neither section defines MUST be preserved exactly as it is by every write, and MUST NOT be exposed to any plugin.
- A write MUST be atomic: an interruption during a write MUST leave the previously persisted document intact rather than a partially written one.
- The document MUST tolerate being absent. A first write MUST create it and every intermediate directory it needs; reading MUST NOT create anything.
- A read or write MUST reject when the document exists but either cannot be parsed as JSON or parses to a value whose top level is not an object, rather than silently treating it as empty, coercing it, or discarding its content. The document MUST be left exactly as it was.
- Writes made within one running `tx` — by one plugin, by several, or by the host — MUST be applied in the order they were made, each preserving every property it does not own. A write that fails MUST NOT prevent later writes from proceeding.
- Two `tx` processes writing at the same time MAY race. The document MUST NOT be corrupted when they do, but `tx` MUST NOT provide mutual exclusion across processes. Whichever write finishes last is what a later read observes.
- A value written and later read back MUST be encoded and decoded as JSON.

#### Scenario: First write creates the document

- **GIVEN** no document exists yet for the current user
- **WHEN** a plugin approved for `storage` writes a value
- **THEN** the document and the directories it needs are created, and a later read of that key resolves with that value

#### Scenario: Corrupt document reported rather than discarded

- **GIVEN** the document exists but is not valid JSON
- **WHEN** a plugin reads or writes a value, or a host command reads a host property
- **THEN** the operation fails and the document is left exactly as it was

#### Scenario: Non-object document root rejected

- **GIVEN** the document exists, parses as valid JSON, and its top level is an array, string, number, boolean, or `null`
- **WHEN** it is read or written
- **THEN** the operation fails and the document is left exactly as it was

#### Scenario: Writes in one run do not lose each other

- **GIVEN** two plugins that each write a value during the same application session, and a host property already in the document
- **WHEN** both writes complete
- **THEN** the document holds both values and the host property is unchanged

### Host Properties

- The host MUST reserve top-level properties of the document for its own use. In `tx` 3.0.0 there is exactly one: `marketplace`, the configured-marketplace list, whose shape and use [Plugin System: Configured Marketplaces](../plugin-system/index.md#configured-marketplaces) owns.
- `marketplace` MUST be a top-level property of the document, beside `plugins` and never under it, so a user can find and seed it without knowing how plugin values are laid out.
- A plugin MUST NOT be able to read, write, list, or remove a host property by any means. No key a plugin can pass to `tx.storage` names one.
- A later release MAY reserve further top-level properties. Reserving one is not a breaking change, because no plugin can reach the top level.

#### Scenario: The configured list is a top-level property

- **GIVEN** a document whose top-level `marketplace` property lists two marketplaces
- **WHEN** the user runs `tx marketplace install`
- **THEN** both entries are read as the configured list

#### Scenario: A plugin cannot reach a host property

- **GIVEN** a plugin approved for `storage`
- **WHEN** it reads, writes, and removes the key `marketplace`, and every other key it can construct
- **THEN** it reads and changes only values of its own, and the document's `marketplace` property is unchanged

### Plugin Storage

```ts
type Storage = {
  /** The value stored under this key, or undefined when there is none. */
  read(key: string): Promise<unknown>;
  /** Store a value under this key, replacing any value already there. */
  write(key: string, value: unknown): Promise<void>;
  /** Remove this key and its value. */
  remove(key: string): Promise<void>;
};
```

- `tx.storage` MUST be gated as [Plugin System: Capabilities](../plugin-system/index.md#capabilities) requires of every capability: a call by a plugin that has not declared `storage`, or whose declaration the user has not approved, MUST be refused and MUST NOT read or change anything.
- Each plugin MUST have its own storage, identified by the local name of its marketplace and its own name. Every key a plugin passes MUST refer to that plugin's storage and no other.
- A plugin MUST NOT be able to name, read, list, write, or remove another plugin's values, whether that plugin belongs to another marketplace or to its own.
- A plugin's values MUST be the same whether it runs as a screen or as a headless command, and MUST persist between runs.
- In the document, plugin values MUST live under a top-level `plugins` property: a JSON object keyed by `<marketplace>/<plugin>`, each of whose values is a JSON object keyed by the plugin's own keys.
- Hand-editing remains supported: a value a user writes into the document under a plugin's entry MUST be what that plugin next reads, and an entry a user seeds before a marketplace is installed MUST be read by its plugin once it is.
- A `plugins` property, or a plugin's entry under it, that exists and is not a JSON object MUST make that plugin's reads and writes reject, and MUST be left exactly as it is.
- The amount one plugin may store MUST be bounded, by the value [The Size Bound](#the-size-bound) sets. A write that would exceed the bound MUST be rejected without changing the document.
- Removing a marketplace MUST delete every entry under `plugins` keyed by that marketplace's name, whatever the entry holds, and MUST do so before the marketplace itself is removed. Without this, a different marketplace later installed under the same name would read what the earlier one stored.
- When those entries cannot be deleted — the document cannot be read, parsed, or written — `marketplace remove` MUST fail, MUST leave the marketplace installed, and MUST name the document. A marketplace MUST NOT be left removed while values stored under its name remain.
- Values belonging to a plugin that its marketplace has stopped declaring MUST be kept until the marketplace is removed, so a plugin that is renamed back, or restored by moving to another version, finds them.
- Withdrawing or lacking approval MUST NOT delete anything. A plugin that is withheld keeps its values and reads them again once approved.

#### Scenario: Two plugins, one key

- **GIVEN** two plugins approved for `storage`, each writing a different value under the key `settings`
- **WHEN** each reads `settings`
- **THEN** each reads the value it wrote

#### Scenario: Stored values go with the marketplace

- **GIVEN** a marketplace `tools` whose plugin `notes` has stored values
- **WHEN** the user removes `tools`, adds a different marketplace under the name `tools` that also declares a plugin `notes`, and that plugin reads its keys
- **THEN** every read resolves with `undefined`

#### Scenario: An unapproved plugin stores nothing

- **GIVEN** a plugin that calls `tx.storage.write` without declaring `storage`
- **WHEN** the call is made
- **THEN** it is refused with an error naming the capability, and the document is unchanged or still absent

### Reading and Writing

- `read` MUST resolve with the stored value when one exists under that key, and MUST resolve with `undefined`, not reject, when none does.
- `write` MUST store the value so that a later `read` of that key, in the same run or a later one, resolves with a value equivalent to what was written.
- A value MUST be plain data that JSON represents exactly: `null`, booleans, finite numbers, strings, and arrays and plain objects of these. Anything else — `undefined`, a function, a symbol, a non-finite number, a structure that refers to itself — MUST make `write` reject without touching the document, rather than being stored as something else.
- `remove` MUST delete the key and its value, and MUST resolve whether or not the key existed. A `read` after it resolves with `undefined`.
- A key MUST be an opaque string compared by exact equality. The host MUST NOT normalize, parse, trim, or otherwise interpret it.
- The host MUST NOT validate what a plugin stores beyond the rules above, and MUST NOT validate what a plugin reads. A plugin is responsible for checking that a value it reads has the shape it expects, since the document can be hand-edited and an older version of the plugin may have written it.
- A failure to read or write the document MUST reject the call that needed it, with a message a plugin can show, and MUST NOT be a plugin failure by itself.

#### Scenario: Read before any write

- **GIVEN** a key under which nothing was ever written
- **WHEN** a plugin reads it
- **THEN** the read resolves with `undefined`

#### Scenario: Write then read in a later run

- **GIVEN** a plugin that writes an object under a key and exits
- **WHEN** the plugin runs again and reads that key
- **THEN** the read resolves with an equivalent object

#### Scenario: A value JSON cannot represent is rejected

- **GIVEN** a key holding a stored value
- **WHEN** a plugin writes a function, or an object that contains itself, under that key
- **THEN** the write rejects and the previously stored value is unchanged

#### Scenario: Remove

- **GIVEN** a key holding a stored value
- **WHEN** a plugin removes it and then reads it
- **THEN** the read resolves with `undefined`, and removing it a second time also resolves

### Web Storage

- On the web, `tx.storage` MUST behave as [Plugin Storage](#plugin-storage) and [Reading and Writing](#reading-and-writing) require, with the same API and the same isolation between plugins.
- Values MUST be kept in browser storage, apart from every other deployment's, as [Architecture: State Ownership](../architecture/index.md#state-ownership) defines a deployment. There is no file, and nothing stored MUST leave the browser.
- Storage on the web is per browser. It MUST NOT be assumed to be shared with the desktop document or with another browser.
- [Storage and Persistence](#storage-and-persistence) governs the desktop document only. Its guarantee that a stored value survives an interrupted write MUST hold on the web as well.

#### Scenario: The same plugin on the web

- **GIVEN** a plugin approved for `storage` in a web deployment
- **WHEN** it writes a value, the page is reloaded, and it reads the key
- **THEN** it reads the value it wrote, and nothing was sent to any server to store it

## Design

### Ownership

The host owns the document and is the only thing that opens it. Host commands read and write host properties directly. A plugin's calls arrive from its isolate as a key and a plain value, and the host maps them onto that plugin's entry; a plugin never holds a path, a handle, or the document.

### Document Shape

```json
{
  "marketplace": [
    { "source": "https://github.com/example/tools.git", "name": "tools" }
  ],
  "plugins": {
    "tools/notes": {
      "settings": { "pageSize": 40 },
      "lastOpened": "inbox"
    }
  }
}
```

One document means there is one place to look, and it can be read and edited by hand. Nesting plugin values under `plugins`, by marketplace and plugin, means a user editing one plugin's values does not have to understand another's, and the host can find and delete a marketplace's values without knowing what they mean.

### Why Plugins Are Keyed by Marketplace and Plugin

A plugin's name alone is not an identity: [Plugin System: Plugin Names](../plugin-system/index.md#plugin-names) lets two marketplaces declare the same name and decides between them. The pair is what the user installed and approved, so it is what stored values belong to. It is also why removal has to delete them — the pair is a name, and a name can be reused by something else.

### Why a Plugin Validates What It Reads

The host cannot check that a stored value has the shape a plugin expects. A checking function cannot be handed across the boundary between a plugin's isolate and the host, and running plugin code inside the host to validate a value would undo the isolation. A plugin therefore validates what it reads, in its own code, where it already knows the shape it wants. The host checks only what it can check without the plugin: that a value is plain data, and that it fits.

### The Size Bound

One plugin may store at most 1 MiB (1,048,576 bytes), measured as the length in UTF-8 bytes of the plugin's whole entry written as compact JSON. [Change 0054](../../changes/0054-add-plugin-storage.md) set it, and it holds on the web as on the desktop. A write that would take the entry past it is rejected; a removal is never refused, so a plugin over the bound — for instance after a hand edit — can always shrink back under it. The bound exists so that one plugin cannot make the document, which every `tx` command that touches state reads whole, slow or unwieldy for the rest. It is a design value, not contract, and may be tuned.

## Constraints

- Storage is not a secret store. Values are plain JSON in a file readable by anything running as the user, and in browser storage on the web. A plugin MUST NOT keep credentials in it; see [Plugin System: Constraints](../plugin-system/index.md#constraints).
- The document holds what the user configured and what plugins chose to store, locally only. The host adds nothing that identifies the user, and transmits none of it, per [Architecture: State Ownership](../architecture/index.md#state-ownership).
- Encryption, schemas, a validation language, and migration or versioning of a stored shape are out of scope. A plugin that changes its own shape is responsible for tolerating or rejecting what an older version wrote.
- Cross-process locking and transactions spanning more than one call are out of scope.
- Listing a plugin's keys and subscribing to changes are out of scope.
- A `tx config` inspection or editing command is out of scope. A user reaches the document by editing the file.
- Sharing values between plugins is out of scope: there is no key two plugins can both read.
- A browser shares storage among all pages of an origin. `tx` keeps deployments on one origin apart, but a page on that origin that is not `tx` can read what `tx` stored. A deployment's origin should serve nothing its publisher does not trust.

## Open Questions

- Should there be a `tx config` command that lists or edits what is persisted, for users who would rather not edit the file?
- Should a plugin be able to list its own keys?
- Should there be a capability for secrets, backed by the operating system's own store, so plugins have somewhere safe to keep a credential? [Plugin System: Open Questions](../plugin-system/index.md#open-questions) tracks it with the other capabilities.
- Should stored values sync between the desktop and the web, or between browsers? Today they are separate by construction.

## References

- [Architecture](../architecture/)
- [Architecture: State Ownership](../architecture/index.md#state-ownership)
- [Plugin System](../plugin-system/)
- [Plugin System: Capabilities](../plugin-system/index.md#capabilities)
- [Plugin System: Configured Marketplaces](../plugin-system/index.md#configured-marketplaces)
- [Updates](../updates/)
- [Change 0054: Add Plugin Storage](../../changes/0054-add-plugin-storage.md)
- [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir-spec/latest/)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0054-add-plugin-storage](../../changes/0054-add-plugin-storage.md) |
| 2026-12-13 | Set the per-plugin size bound to 1 MiB | [0054-add-plugin-storage](../../changes/0054-add-plugin-storage.md) |
