# Config

## Overview

`tx` persists a small amount of state per user: the host's own settings, and the values plugins choose to keep between runs. On the desktop both live at fixed, documented locations under the user's data directory — the host's settings in one JSON document, and each plugin's values in a directory of their own, one file per key — so a user MAY read, hand-edit, or pre-seed them without running any `tx` command. On the web the same values live in the browser that created them.

This spec owns that document, the plugin storage beside it, and the `storage` capability, `tx.storage`, through which a plugin reads, writes and lists its own values and nothing else. [Plugin System: Capabilities](../plugin-system/index.md#capabilities) names the capability and gates it: a plugin MUST declare `storage` in its manifest, and the user MUST have approved it, before any call succeeds.

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. [Change 0054](../../changes/0054-add-plugin-storage.md) plans the work; [Change 0064](../../changes/0064-move-plugin-storage-out-of-the-document.md) moves plugin values out of the document into storage of their own, adds `list`, raises the bounds, and lets a plugin keep a credential there; [Change 0074](../../changes/0074-give-plugins-a-stop-notice.md) states that a write or removal replaces a value whole.

## Background

Plugins are isolated and have no file access, per [Plugin System: Isolation](../plugin-system/index.md#isolation). Persisting a value is therefore something only the host can do on a plugin's behalf, and the host decides what each plugin can see. A plugin sees its own values. It cannot see another plugin's, and it cannot see the host's.

The host has settings of its own to keep as well — in `tx` 3.0.0, the list of marketplaces a user wants installed. They live in one small document that a user can read, edit, back up, or seed on a new machine, and that any `tx` command can read whole. Plugin values live apart from it, one file per key, so that no command reads a plugin's values to find the host's settings, a plugin can keep far more than a document read whole could hold, and a write touches only the value it changes.

Related specs: [Architecture: State Ownership](../architecture/index.md#state-ownership) owns who may hold state and where, and [Architecture: Trust Posture](../architecture/index.md#trust-posture) who is responsible for what a plugin keeps. [Plugin System](../plugin-system/) owns capabilities, approval, and the configured-marketplace list.

## Requirements

### Storage and Persistence

- On the desktop, everything this spec persists MUST live under one directory per user, independent of the current working directory, so the same value is read wherever `tx` is run from.
- That directory MUST be a `tx` subdirectory of the platform's per-user data directory: `$XDG_DATA_HOME/tx` when that variable is set to an absolute path, otherwise `~/.local/share/tx`, on Linux and other non-Windows, non-macOS platforms; `~/Library/Application Support/tx` on macOS; and `%LOCALAPPDATA%\tx`, falling back to `%APPDATA%\tx`, falling back to `~/AppData/Local/tx` when neither is set, on Windows. macOS and Windows are not supported targets of `tx` 3.0.0, per [Architecture: Platforms and Distribution](../architecture/index.md#platforms-and-distribution); their locations are reserved for when they are. This is the same directory installed marketplaces live under.
- The host's settings MUST live in one document in that directory named `config.json`, and plugin values in its `storage` subdirectory, laid out as [Plugin Storage](#plugin-storage) states.
- These locations MUST be fixed and documented, not an implementation detail, so a user or an external script can locate and hand-edit them without running any `tx` command.
- The document's top level MUST be a JSON object. Its properties are the host properties [Host Properties](#host-properties) defines.
- A top-level property that section does not define MUST be preserved exactly as it is by every write, and MUST NOT be exposed to any plugin.
- A write MUST be atomic, whether of the document or of one stored value: an interruption during a write MUST leave what was previously persisted intact rather than a partially written file.
- The document and the `storage` directory MUST tolerate being absent. A first write MUST create what it needs, every intermediate directory included; reading and listing MUST NOT create anything.
- A read or write of the document MUST reject when it exists but either cannot be parsed as JSON or parses to a value whose top level is not an object, rather than silently treating it as empty, coercing it, or discarding its content. The document MUST be left exactly as it was.
- Writes made within one running `tx` — to the document by the host, or to stored values by one plugin or several — MUST be applied in the order they were made, each preserving everything it does not own. A write that fails MUST NOT prevent later writes from proceeding.
- Two `tx` processes writing at the same time MAY race. Neither the document nor a stored value MUST be corrupted when they do, but `tx` MUST NOT provide mutual exclusion across processes for them. Whichever write finishes last is what a later read observes.
- A value written and later read back MUST be encoded and decoded as JSON.

#### Scenario: First write creates what it needs

- **GIVEN** no data directory exists yet for the current user
- **WHEN** a plugin approved for `storage` writes a value
- **THEN** the plugin's storage directory, the directories above it, and the file for that key are created, no `config.json` is created, and a later read of that key resolves with that value

#### Scenario: Corrupt document reported rather than discarded

- **GIVEN** the document exists but is not valid JSON
- **WHEN** a host command reads a host property, and a plugin reads and writes a value
- **THEN** the host command fails and the document is left exactly as it was, and the plugin's read and write succeed

#### Scenario: Non-object document root rejected

- **GIVEN** the document exists, parses as valid JSON, and its top level is an array, string, number, boolean, or `null`
- **WHEN** it is read or written
- **THEN** the operation fails and the document is left exactly as it was

#### Scenario: Writes in one run do not lose each other

- **GIVEN** two plugins that each write a value during the same application session, and a host property already in the document
- **WHEN** both writes complete
- **THEN** each plugin reads the value it wrote, and the document is unchanged

### Host Properties

- The host MUST reserve top-level properties of the document for its own use. In `tx` 3.0.0 there is exactly one: `marketplace`, the configured-marketplace list, whose shape and use [Plugin System: Configured Marketplaces](../plugin-system/index.md#configured-marketplaces) owns.
- A plugin MUST NOT be able to read, write, list, or remove a host property by any means. No key a plugin can pass to `tx.storage` names one.
- A later release MAY reserve further top-level properties. Reserving one is not a breaking change, because no plugin can reach the document.

#### Scenario: The configured list is a top-level property

- **GIVEN** a document whose top-level `marketplace` property lists two marketplaces
- **WHEN** the user runs `tx marketplace install`
- **THEN** both entries are read as the configured list

#### Scenario: A plugin cannot reach a host property

- **GIVEN** a plugin approved for `storage`
- **WHEN** it reads, writes, and removes the key `marketplace`, and every other key it can construct, and lists its keys
- **THEN** it reads, changes and lists only values of its own, and the document is unchanged

### Plugin Storage

```ts
type Storage = {
  /** The value stored under this key, or undefined when there is none. */
  read(key: string): Promise<unknown>;
  /** Store a value under this key, replacing any value already there. */
  write(key: string, value: unknown): Promise<void>;
  /** Remove this key and its value. */
  remove(key: string): Promise<void>;
  /** The keys this plugin has values under, sorted; only those beginning with prefix when given. */
  list(prefix?: string): Promise<readonly string[]>;
};
```

- `tx.storage` MUST be gated as [Plugin System: Capabilities](../plugin-system/index.md#capabilities) requires of every capability: a call by a plugin that has not declared `storage`, or whose declaration the user has not approved, MUST be refused and MUST NOT read, list or change anything.
- Each plugin MUST have its own storage, identified by the local name of its marketplace and its own name. Every key a plugin passes MUST refer to that plugin's storage and no other.
- A plugin MUST NOT be able to name, read, list, write, or remove another plugin's values, whether that plugin belongs to another marketplace or to its own.
- A plugin's values MUST be the same whether it runs as a screen or as a headless command, and MUST persist between runs.
- On the desktop, a plugin's values MUST live in the directory `storage/<marketplace>/<plugin>` under the directory [Storage and Persistence](#storage-and-persistence) names, one file per key, holding that key's value as JSON text. A key's file MUST be named by the key escaped and followed by `.json`, where escaping writes each byte of the key's UTF-8 encoding that is not an ASCII letter, an ASCII digit, `-` or `_` as `%` and two uppercase hexadecimal digits: the key `chat/2026-12-14` is the file `chat%2F2026-12-14.json`, and the empty key is the file `.json`.
- Hand-editing remains supported: a file a user writes into a plugin's directory under a key's file name MUST be what that plugin next reads for that key and MUST be listed, and a directory a user seeds before a marketplace is installed MUST be read by its plugin once it is.
- A file in a plugin's directory whose name is not exactly the escaped form of some key followed by `.json` — one with a character that should have been escaped, a lowercase hexadecimal digit, an escape that need not be one, or escapes that do not decode to UTF-8 — is not a value. It MUST NOT be read, listed, or counted against the bounds, and MUST be left as it is.
- The `storage` directory, a marketplace's directory under it, or a plugin's directory that exists and is not a directory MUST make that plugin's reads, writes and listings reject, and MUST be left exactly as it is.
- A value file that does not parse as JSON MUST make a read of that key reject, and MUST be left as it is until the plugin writes or removes that key. It is still listed.
- One plugin's storage MUST be bounded by the values [The Bounds](#the-bounds) sets: the length of a key, the size of one value, the number of keys, and the size of all values together. A write that would exceed any of them MUST be rejected without changing anything. A removal MUST NOT be refused.
- Removing a marketplace whose name has an entry under `storage` MUST take that entry, whatever it holds, out of `storage` before the marketplace itself is removed, by moving it in one rename to a new directory under `removed/` in the data directory, and MUST delete what it moved only once the marketplace is gone. That directory MUST be one this removal creates for itself, under a name no directory under `removed/` has — the marketplace's name with a suffix the host chooses — and when the name chosen is already taken the host MUST choose another, never reusing one, so a move never lands on or merges into what an earlier removal left. Without this, a different marketplace later installed under the same name would read what the earlier one stored; with the move first and the deletion last, no failure part-way loses a value. A marketplace whose plugins never stored a value has no such entry: there is nothing to move or delete, and the removal MUST go on without that step.
- When that entry exists and the move is attempted and fails, `marketplace remove` MUST fail, MUST leave the marketplace installed and its values where they were, and MUST name the directory.
- When a move was made and the removal fails at any later step, the values MUST be moved back before the command fails, so the marketplace stays installed with every value it had. When they cannot be moved back, the command MUST name the directory under `removed/` that holds them, so nothing is lost.
- When the marketplace is gone and what was moved cannot be deleted, the removal has succeeded, and the command MUST report the directory left under `removed/`. No plugin reads anything under `removed/`, and a later `marketplace remove` MUST delete whatever an earlier one left there, each leftover being a directory of its own. Only a directory whose removal completed — the marketplace gone — MUST be deleted this way; a directory a failed move back named, or one an interrupted removal left, MUST be kept until the user restores or deletes it, unless it is empty and so holds no value.
- Values belonging to a plugin that its marketplace has stopped declaring MUST be kept until the marketplace is removed, so a plugin that is renamed back, or restored by moving to another version, finds them.
- Withdrawing or lacking approval MUST NOT delete anything. A plugin that is withheld keeps its values and reads them again once approved.
- Stored values are kept unencrypted: on the desktop as plain files that any process running as the user can read, and on the web in the browser's storage for the deployment's origin. A plugin MAY keep a credential, such as an API key, among its values; whether to trust a plugin with one is the decision of the user who installed it, under [Architecture: Trust Posture](../architecture/index.md#trust-posture).

#### Scenario: Two plugins, one key

- **GIVEN** two plugins approved for `storage`, each writing a different value under the key `settings`
- **WHEN** each reads `settings`
- **THEN** each reads the value it wrote

#### Scenario: A key is a file a user can find

- **GIVEN** a plugin `notes` of the marketplace `tools`, approved for `storage`
- **WHEN** it writes `{ "pageSize": 40 }` under the key `chat/1`, and the user then writes `"inbox"` by hand into the file `lastOpened.json` beside it
- **THEN** the first value is in `storage/tools/notes/chat%2F1.json`, a read of `lastOpened` resolves with `"inbox"`, and a listing resolves with `["chat/1", "lastOpened"]`

#### Scenario: Stored values go with the marketplace

- **GIVEN** a marketplace `tools` whose plugin `notes` has stored values
- **WHEN** the user removes `tools`, adds a different marketplace under the name `tools` that also declares a plugin `notes`, and that plugin reads its keys and lists them
- **THEN** every read resolves with `undefined` and the listing is empty

#### Scenario: A marketplace that stored nothing is removed

- **GIVEN** a marketplace `tools` none of whose plugins has stored a value, so `storage/tools` does not exist
- **WHEN** the user runs `tx marketplace remove tools`
- **THEN** the command succeeds, `tools` is no longer installed, and nothing is created under `storage` or `removed/`

#### Scenario: A failed removal loses no value

- **GIVEN** a marketplace `tools` whose plugin `notes` has stored values, and a checkout of `tools` that cannot be deleted
- **WHEN** the user runs `tx marketplace remove tools`
- **THEN** the command fails, `tools` stays installed, and `notes` reads and lists every value it had

#### Scenario: A leftover after removal is harmless

- **GIVEN** a marketplace `tools` whose stored values, once moved under `removed/`, cannot be deleted
- **WHEN** the user removes `tools`, adds a different marketplace under the name `tools` that declares a plugin `notes`, and later removes another marketplace once the leftover can be deleted
- **THEN** the first removal succeeds and names the leftover directory, the new `notes` reads `undefined` for every key and lists nothing, and the later removal deletes the leftover

#### Scenario: A leftover never meets a later removal

- **GIVEN** a directory under `removed/` left by an earlier removal of `tools` that could not delete it, and a marketplace installed again under the name `tools` whose plugin `notes` has stored values
- **WHEN** the user removes `tools` again, once the leftover can be deleted, and, in a second run, the removal fails after the move because the checkout cannot be deleted
- **THEN** in the first run the values are moved into a new directory beside the leftover, not into it, the removal succeeds, and both directories are deleted; in the second run the values are moved back, `notes` reads and lists every value it had, and none of them was merged into the leftover

#### Scenario: An unapproved plugin stores nothing

- **GIVEN** a plugin that calls `tx.storage.write` without declaring `storage`
- **WHEN** the call is made
- **THEN** it is refused with an error naming the capability, and nothing is created or changed

#### Scenario: A plugin keeps a credential

- **GIVEN** a plugin approved for `storage` and for `fetch` to one origin
- **WHEN** it writes an API key under a key, and in a later run reads it and sends it in a request header
- **THEN** the read resolves with the API key, and the request carries it

### Reading and Writing

- `read` MUST resolve with the stored value when one exists under that key, and MUST resolve with `undefined`, not reject, when none does.
- `write` MUST store the value so that a later `read` of that key, in the same run or a later one, resolves with a value equivalent to what was written.
- A value MUST be plain data that JSON represents exactly: `null`, booleans, finite numbers, strings, and arrays and plain objects of these. Anything else — `undefined`, a function, a symbol, a non-finite number, a structure that refers to itself — MUST make `write` reject without touching anything, rather than being stored as something else.
- `remove` MUST delete the key and its value, and MUST resolve whether or not the key existed. A `read` after it resolves with `undefined`.
- A write and a removal MUST each replace the key's value whole: a process that ends while one is being performed MUST leave the key with its previous value or its new one, never part of either, on the desktop and on the web. [Plugin System: Stopping](../plugin-system/index.md#stopping) relies on this for writes performed as `tx` stops.
- `list` MUST resolve with every key the plugin has a value under, each once, sorted by Unicode code point, the same on every target. Given a `prefix`, it MUST resolve with only the keys that begin with it, code point for code point; an empty `prefix` lists every key. A `prefix` that is not a string, or that contains an unpaired UTF-16 surrogate, MUST make `list` reject.
- A key MUST be an opaque string compared by exact equality. The host MUST NOT normalize, parse, trim, or otherwise interpret it.
- A key that contains an unpaired UTF-16 surrogate MUST make the call it is passed to reject, without reading, listing or changing anything, the same on every target. Such a string has no UTF-8 form, so it can name no file and cannot be measured or compared alike on both targets.
- The host MUST NOT validate what a plugin stores beyond the rules above, and MUST NOT validate what a plugin reads. A plugin is responsible for checking that a value it reads has the shape it expects, since a value can be hand-edited and an older version of the plugin may have written it.
- A failure to read, write, or list stored values MUST reject the call that needed it, with a message a plugin can show, and MUST NOT be a plugin failure by itself.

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

#### Scenario: Listing by prefix

- **GIVEN** a plugin with values under `chat/2`, `chat/10` and `settings`
- **WHEN** it lists with the prefix `chat/`, and then with no prefix
- **THEN** the first listing resolves with `["chat/10", "chat/2"]` and the second with `["chat/10", "chat/2", "settings"]`

#### Scenario: A key with an unpaired surrogate is refused

- **GIVEN** a plugin approved for `storage`, on the desktop or on the web
- **WHEN** it writes, reads and removes under the key `"a\uD800"`, and lists with that string as the prefix
- **THEN** every call rejects, and nothing is created or changed

#### Scenario: Values beyond a bound are refused

- **GIVEN** a plugin holding a value under `history`
- **WHEN** it writes under `history` a string whose JSON is one byte longer than the bound on one value, and then a key one byte longer than the bound on a key
- **THEN** both writes reject, `history` still holds its previous value, and nothing was created for the long key

### Web Storage

- On the web, `tx.storage` MUST behave as [Plugin Storage](#plugin-storage) and [Reading and Writing](#reading-and-writing) require, with the same API, the same bounds, and the same isolation between plugins. The file layout and the escaping of keys are the desktop's alone.
- Values MUST be kept in the browser's IndexedDB, apart from every other deployment's, as [Architecture: State Ownership](../architecture/index.md#state-ownership) defines a deployment. There is no file, and nothing stored MUST leave the browser.
- Storage on the web is per browser. It MUST NOT be assumed to be shared with the desktop or with another browser.
- [Storage and Persistence](#storage-and-persistence) governs the desktop only. Its guarantee that a stored value survives an interrupted write MUST hold on the web as well.
- A browser that offers no IndexedDB, or refuses to keep a value, MUST make the call that needed it reject with a message a plugin can show.
- The web target removes no marketplace, under [Plugin System: Web Deployments](../plugin-system/index.md#web-deployments), so it MUST delete no stored value on a marketplace's account: a deployment that stops offering a marketplace leaves its plugins' values in the browser, and they are read again if it offers that marketplace again.

#### Scenario: The same plugin on the web

- **GIVEN** a plugin in a web deployment approved for `storage` with a 128 MiB per-value bound
- **WHEN** it writes a string of 4 MiB plus one byte, the page is reloaded, and it reads the key and lists its keys
- **THEN** it reads the value it wrote, the listing holds the key, and nothing was sent to any server to store it

## Design

### Ownership

The host owns the document and the `storage` directory and is the only thing that opens them. Host commands read and write host properties directly. A plugin's calls arrive from its isolate as a key, a plain value or a prefix, and the host maps them onto that plugin's directory or, on the web, its records; a plugin never holds a path, a handle, or the document.

### Document Shape

```json
{
  "marketplace": [
    { "source": "https://github.com/example/tools.git", "name": "tools" }
  ]
}
```

The document holds only what the host keeps, so it stays small enough for every command to read whole, and a user editing the configured list never meets a plugin's values.

### Storage Layout

```text
<user data directory>/tx/
  config.json                        the host's settings
  removed/                           values of removed marketplaces, a new directory per removal, until deleted
  storage/
    tools/                           a marketplace's local name
      notes/                         one of its plugins
        settings.json                the value under "settings"
        chat%2F2026-12-14.json       the value under "chat/2026-12-14"
        .json                        the value under ""
```

One file per key means a write touches only the value it changes, a read parses only the value it asks for, and a plugin can hold far more than any one document could while no command ever reads it whole. Nesting by marketplace and plugin means a user editing one plugin's values does not have to understand another's, and the host can delete a marketplace's values without knowing what they mean. Escaping keeps an ordinary key readable as its own file name while any string — a `/`, a `.`, an empty key — maps to exactly one name that cannot leave the plugin's directory or collide with another key.

### Why Plugins Are Keyed by Marketplace and Plugin

A plugin's name alone is not an identity: [Plugin System: Plugin Names](../plugin-system/index.md#plugin-names) lets two marketplaces declare the same name and decides between them. The pair is what the user installed and approved, so it is what stored values belong to. It is also why removal has to delete them — the pair is a name, and a name can be reused by something else.

### Why a Plugin Validates What It Reads

The host cannot check that a stored value has the shape a plugin expects. A checking function cannot be handed across the boundary between a plugin's isolate and the host, and running plugin code inside the host to validate a value would undo the isolation. A plugin therefore validates what it reads, in its own code, where it already knows the shape it wants. The host checks only what it can check without the plugin: that a value is plain data, and that it fits.

### Why a Plugin May Keep a Credential

A plugin that talks to a service needs somewhere to keep the key the service gave the user, and asking the user for it on every run is not a workable answer, least of all on the web, where there is no program to fetch it from. `tx` is a tool for running plugins the user chose, and [Architecture: Trust Posture](../architecture/index.md#trust-posture) makes the user responsible for which plugins those are. A plugin the user trusts with network access to a service can be trusted with the key to it; storage is where it keeps one. The host does not encrypt values, because a key the host could decrypt without the user's help would protect nothing from another program running as the same user, which is what could read the files.

### The Bounds

| Bound | Value | Why |
|---|---|---|
| One key | 80 bytes of UTF-8, a key with an unpaired surrogate having no UTF-8 form and being refused | Escaped, a byte becomes at most three, so the longest file name is 240 bytes and `.json`, inside the 255-byte limit common Linux file systems put on one name |
| One value | 4 MiB by default, up to 128 MiB | A plugin can save a large document under one key and replace it in one write. Reading and writing still need room in plugin memory for the value and its copies |
| Keys of one plugin | 10,000 | A listing of every key then holds at most 800,000 bytes of keys in UTF-8, and a directory that size is quick to read. Like a read, a listing is a result of the host, which the 1 MiB bound on a call between plugins does not cover |
| All keys and values of one plugin | 64 MiB by default, up to 512 MiB | Room for three full-sized values with their keys and space left for smaller records. Available disk space or a browser quota may be lower |

A manifest MAY declare per-plugin value and total bounds in whole MiB under `capabilities.storage` as [Plugin System: Capabilities](../plugin-system/index.md#capabilities) defines. The effective value bound MUST be strictly less than the effective total. Each write MUST use the bounds in the running plugin’s grant and a refusal MUST name the bound in force. A reduction MUST leave existing data readable, listable and removable.

A key is measured as its length in UTF-8 bytes, and a value as its length as stored. The host stores a value as compact JSON, so a value the host wrote counts as its compact JSON, and a value a user wrote by hand counts as the user wrote it. All values of a plugin are measured as the sum of every key's length and every value's length. A write is measured as if it had already replaced the value under its key. A removal is never refused, so a plugin over a bound — after a hand edit, for instance — can always shrink back under it. Two processes writing at once may together take a plugin past a bound; the bounds guard against a runaway plugin, not an accounting error. They hold on the web as on the desktop, are design values rather than contract, and may be tuned. [Change 0114](../../changes/0114-raise-plugin-storage-bounds.md) made the value and total bounds configurable and retained the defaults set by [Change 0064](../../changes/0064-move-plugin-storage-out-of-the-document.md), which replaced the 1 MiB bound on a plugin's whole entry that [Change 0054](../../changes/0054-add-plugin-storage.md) set when every value lived in the document.

## Constraints

- Stored values are not encrypted. They are plain JSON in files readable by anything running as the user, and in browser storage on the web. A plugin may keep a credential in them, under [Architecture: Trust Posture](../architecture/index.md#trust-posture); `tx` offers no other place for one and no capability for secrets.
- The document and the stored values hold what the user configured and what plugins chose to store, locally only. The host adds nothing that identifies the user, and transmits none of it, per [Architecture: State Ownership](../architecture/index.md#state-ownership).
- Encryption, schemas, a validation language, and migration or versioning of a stored shape are out of scope. A plugin that changes its own shape is responsible for tolerating or rejecting what an older version wrote.
- Cross-process locking and transactions spanning more than one call are out of scope.
- Subscribing to changes is out of scope.
- A `tx config` inspection or editing command is out of scope. A user reaches the document and the stored values by editing files.
- Sharing values between plugins is out of scope: there is no key two plugins can both read.
- A browser shares storage among all pages of an origin. `tx` keeps deployments on one origin apart, but a page on that origin that is not `tx` can read what `tx` stored. A deployment's origin should serve nothing its publisher does not trust.

## Open Questions

- Should there be a `tx config` command that lists or edits what is persisted, for users who would rather not edit files?
- Should stored values sync between the desktop and the web, or between browsers? Today they are separate by construction.
- On a file system that does not tell capital and small letters apart — the default on macOS and Windows, which `tx` 3.0.0 does not support — two keys that differ only in case would name one file. Should escaping cover capital letters too before those platforms are supported?

## References

- [Architecture](../architecture/)
- [Architecture: State Ownership](../architecture/index.md#state-ownership)
- [Architecture: Trust Posture](../architecture/index.md#trust-posture)
- [Plugin System](../plugin-system/)
- [Plugin System: Capabilities](../plugin-system/index.md#capabilities)
- [Plugin System: Configured Marketplaces](../plugin-system/index.md#configured-marketplaces)
- [Updates](../updates/)
- [Change 0054: Add Plugin Storage](../../changes/0054-add-plugin-storage.md)
- [Change 0064: Move Plugin Storage Out of the Document](../../changes/0064-move-plugin-storage-out-of-the-document.md)
- [Change 0074: Give Plugins a Stop Notice](../../changes/0074-give-plugins-a-stop-notice.md)
- [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir-spec/latest/)
- [IndexedDB](https://www.w3.org/TR/IndexedDB/)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0054-add-plugin-storage](../../changes/0054-add-plugin-storage.md) |
| 2026-12-13 | Set the per-plugin size bound to 1 MiB | [0054-add-plugin-storage](../../changes/0054-add-plugin-storage.md) |
| 2026-12-14 | Plugin values move out of `config.json` into a storage directory of one file per key on the desktop and into IndexedDB on the web; add `list`; bound a key to 80 bytes, a value to 4 MiB, a plugin to 10,000 keys and 64 MiB; values are unencrypted and a plugin may keep a credential among them; removing a marketplace moves its values aside first and deletes them last, and a later removal deletes only what a completed removal left; a key with an unpaired surrogate is refused; resolve whether a plugin can list its keys and whether there is a capability for secrets | [0064-move-plugin-storage-out-of-the-document](../../changes/0064-move-plugin-storage-out-of-the-document.md) |
| 2026-12-15 | A write or removal replaces the key's value whole, so a process that ends while one is performed leaves the previous value or the new one, on both targets | [0074-give-plugins-a-stop-notice](../../changes/0074-give-plugins-a-stop-notice.md) |
| 2026-12-29 | Make plugin storage bounds configurable with ceilings of 128 MiB per value and 512 MiB total | [0114-raise-plugin-storage-bounds](../../changes/0114-raise-plugin-storage-bounds.md) |
