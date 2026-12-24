# 0089: Update a Marketplace From a Plugin

## Summary

Add `tx.marketplaces.update`: a plugin approved for `marketplaces` has one cloned marketplace updated by the rules of `tx update`. At most one update of a marketplace is applied at a time, whichever process asked. Implements [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces) and [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates).

**Spec:** [Updates](../specs/updates/)
**Status:** complete
**Depends On:** 0087

## Motivation

- A long-running plugin shows what was installed when the user last ran `tx update` in a terminal. A plugin that shows what is installed should be able to offer an update where the user already is.
- Once a plugin can start an update, two at once stop being a rarity, and nothing keeps them apart today: a second could plan from a commit the first is moving away from.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. The refusal on the web MUST be tested in the worker harness (`crates/tx-plugin/tests/worker.rs`); everything else exists only on the desktop.
- `update` MUST be tested refused when undeclared and unapproved, and for each outcome — moved, current, blocked, failed validation, pinned with a higher version, incompatible, and rejected for a live reference and an unknown name — leaving the executable alone, for a marketplace named `tx` too.
- An update MUST be tested contacting no remote but the marketplace's own, with an initialized submodule whose pointer the target moves and Git set to recurse into submodules, for a commit fetched by its hash too, and a second update after it not blocked by the submodule left behind.
- Every `detail` and rejection MUST be tested to tell no source, remote address, remote output or absolute path.
- An update and a removal MUST each be tested failing with nothing changed while another process updates the marketplace, and when the marketplace was removed and installed again since they began, with no kept commit of the new one let go.
- Two calls at once MUST be tested running in order, the second from the commit the first moved to, and a call whose marketplace is removed, or installed again, while it waits its turn rejecting.
- The end of the plugin that asked, and an exit, MUST be tested before the checkout begins to move, leaving the marketplace as it was, and while it moves, the move finishing, with the entry of a plugin new in the target present in a reduced retrieval, and another update meanwhile being turned away.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `tx.marketplaces.update` MUST behave as [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces) states, and every update and removal of a marketplace as [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates) states.
- The demonstration plugin that lists what is installed MUST gain an update of the marketplace chosen.

## Design

**Updating.** The gather and apply of one marketplace item (`crates/tx-update/src/marketplace.rs:290`) become callable without the command around them, and `tx.marketplaces.update` calls them on a thread, one at a time. A request opens the marketplace's `.git` directory when it is made and keeps it open, sharing it with the other requests that wait for the same one, and compares it with the one installed when its turn comes. The update then opens its own to lock. An open directory, unlike a remembered inode number, cannot be mistaken for one created after it was removed. Each failure and detail has a text for the terminal and one for a plugin. The second is composed of the marketplace's name, relative paths, commits and `tx`'s own words, never cut out of the first, and refers to `tx update` where Git's words are left out. What the result says, plugins now withheld included, is worked out from the validated target before the checkout moves, which it does with one Git command. Whether the update is abandoned, because what asked for it has ended, is decided once, just before that: until then the installed commit and every file are as they were, and what was fetched or added to a reduced retrieval is of use to the next update. So nothing is left to do after it but expiring commits, which the next update can do as well.

**One update at a time.** An update holds an exclusive advisory lock on the clone's `.git` directory while it plans the move, validates, moves the checkout and lets expired commits go; a removal of a clone takes it before it touches anything and holds it to its end. Removing a live reference, or a directory that is no clone, needs no lock, since nothing updates either. Every removal looks up what is installed once, and ends without touching anything when something else is installed under the name by the time it would begin. Taking it writes nothing, and it is tried and never waited for. It ends with the update, or with the last process that holds it when `tx` ends first, so the lock itself never needs recovering. Where a file system refuses such a lock, the update or removal fails and says so. Once it holds the lock, it checks that the directory it locked is still the one installed under that name, and otherwise ends without touching anything. Readers never take the lock.

**Moving the checkout.** One Git command moves it, the directories of new plugins included, as [0087](./0087-read-installed-marketplaces.md) sets out. It runs in a process group of its own and inherits the lock, as its standard input. What it prints goes to a temporary file with no name, since writing to a pipe whose reader has exited would end it. Ctrl+C at a terminal and an exit of `tx` therefore do not cut the move short, and no other update starts until it is done. Git's own lock on the index is not enough, because Git releases it before it publishes the new commit. A Git that is killed leaves files of the target in the way, and its own `.git/index.lock`, with which every later move would fail. Both block the next update with the remedy. For the second, that is to delete the file when no other Git is running; `tx` never deletes it, because it may be that of a Git the user runs.

**Submodules.** Git fetches and checks out a submodule by itself when it is set to, or when the submodule is initialized. Every fetch (`crates/tx-market/src/checkout.rs:106`), that of a single commit (`crates/tx-market/src/checkout.rs:183`) included, and the move (`crates/tx-market/src/checkout.rs:230`) tell it not to. The submodule then stays at its earlier commit, so the check for modified files (`crates/tx-market/src/checkout.rs:194`) leaves a submodule's own checkout out, and the next update is not blocked by it. A target without the submodule leaves its directory behind, which counts as an untracked file: it blocks a later target only when that tracks a file there or below it.

### Decisions

- **An update is one marketplace, asked for by name.** It keeps [Updates: Never Automatic](../specs/updates/index.md#never-automatic) meaningful: nothing happens that no one asked for, and the executable stays out of reach.
- **Fail rather than wait for another update.** Waiting would hold a command or a plugin for as long as another process's network takes, for a result that process already reports.

### Non-Goals

- Adding, removing, approving or pinning a marketplace from a plugin.
- Telling a plugin that another process updated a marketplace.
- Reloading the plugins of a marketplace that was updated.
- Any of this on the web target.

## Tasks

- [x] Command line: one update of a marketplace at a time, no submodules, a move that outlives `tx`, and a removal that makes sure of the lock before it changes anything; the manual's account of them
- [x] Desktop: `tx.marketplaces.update` with its declaration, type fixtures and refusal on the web; the demonstration plugin; the manual's account of it beside `tx update`

## References

- Spec: [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces), [Updates: Never Automatic](../specs/updates/index.md#never-automatic), [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates)
- Related changes: [0058-add-updates](./0058-add-updates.md), [0087-read-installed-marketplaces](./0087-read-installed-marketplaces.md)
