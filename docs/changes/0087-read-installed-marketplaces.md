# 0087: Read Installed Marketplaces

## Summary

Add the `marketplaces` capability: `tx.marketplaces` lists the installed marketplaces with their manifests, reads files from them at an exact commit, turns a TypeScript module into JavaScript with its imports listed, and updates one marketplace when the plugin asks. A cloned marketplace's plugins run as committed, and a running one keeps to the commit it was loaded from. Implements [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** draft
**Depends On:** 0058, 0086

## Motivation

- A plugin that serves pages ([0085](./0085-let-plugins-accept-http-requests.md)) has no way to reach the browser modules other plugins declare ([0086](./0086-let-a-plugin-declare-a-browser-module.md)), nor its own files. A documentation viewer or a marketplace browser has the same need.
- Browsers do not run TypeScript or JSX. The host already removes types to load a plugin, and a plugin doing it again would ship a compiler and spend its run bound on it.
- A long-running plugin shows what was installed when the user last ran `tx update` in a terminal. A plugin that manages what is installed should be able to offer an update where the user already is.
- Plugins are loaded from a clone's working tree today. Once a marketplace can move while its plugins run, a module imported late would come from the new commit and run with the access approved for the old one. An update also validates a commit only after checking it out, so a plugin loaded in between would run code that may be refused a moment later.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. The refusal on the web MUST be tested in the worker harness (`crates/tx-plugin/tests/worker.rs`); everything else exists only on the desktop.
- Every member MUST be tested refused when undeclared and unapproved, in a command, a screen and a provider when approved, and approval MUST be tested for its text and for a provider's reach.
- Listing MUST be tested with a clone, a live reference, an unreadable, an incompatible and a missing marketplace, a plugin awaiting approval and one whose provider cannot run.
- Adding a clone, for a full and a reduced retrieval, MUST be tested accepting and refusing it by its committed manifest, `tx` range and each file the manifest names, where Git is set to write them differently when it checks them out.
- Updating MUST be tested never checking out a commit that fails validation, for an invalid manifest and a missing file of each kind the manifest names, for a full and a reduced retrieval; bringing what a reduced retrieval needs of the target before the move; an update and a removal each reported as failed while another process is updating the marketplace, at each step of that update, the removal leaving the stored values, the approvals and the checkout as they were; an update and a removal that opened the marketplace before it was removed and installed again, each failing and changing nothing in the new one; an interrupt sent to the foreground process group while the checkout moves, after which the move has finished; and killed while moving, after which plugins still run from the earlier commit and the next update is blocked with the remedy.
- Every `problem`, `detail` and rejection, the ones for an absolute path or an address given as `path`, `marketplace` or `commit` included, MUST be tested to tell no source, remote address, remote output or absolute path, with a broken reference, an unreadable manifest, a remote that cannot be reached, a blocked update and one that fails validation.
- Reading MUST be tested against real Git repositories: the current commit, an earlier one still kept, one past its time, one fetched and never installed; a commit, a tree and a file for which the clone has a replacement ref, for reading, loading, updating and exporting alike; a modified working tree that does not show; links inside the tree, out of it and into `.git`; each kind of path refused, for a clone and a live reference alike; a directory and other files that are not regular; a file over the bound; a file a reduced retrieval left out, refused with nothing sent to the remote; and a live reference whose file changes between two reads.
- Modules MUST be tested for each extension, type-only imports gone, constructs with run-time meaning kept, JSX with the default source and a named one, the order and position of each kind of import, a specifier imported twice and one written with an escape, and a syntax error's line and column after a character outside the basic plane.
- Retention MUST be tested over an update forward, a branch rewritten and pinned to, an update that failed validation or could not move the checkout, the passing of the time without a later update and with one that moved, found nothing, was blocked, failed, was a dry run, was turned away by another update or was abandoned because the plugin that asked for it ended, the last three expiring nothing, `git gc` and removal of the marketplace.
- A plugin of a clone MUST be tested running as committed while a tracked file is edited, for its manifest, entry, a module and an asset, with nothing sent to the remote, and exported so; and a live reference still running its edits.
- A module and an asset first read after the marketplace moved MUST be tested coming from the commit the plugin was loaded from, by an update from this process and from another, and refused once that commit is no longer kept. `read` and `module` MUST be tested answering from the `commit` given and, with none, from the one installed, each while an update moves the marketplace.
- `update` MUST be tested in each case — moved, current, blocked, failed validation, pinned, incompatible, and rejected for a live reference — contacting no remote but the marketplace's own and leaving the executable alone, for a marketplace named `tx` too; and in two calls at once, and at a stop before the checkout began to move and while it moves.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- The `marketplaces` capability, its approval text and `tx.marketplaces` MUST behave as [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces) states.
- Every move of a checkout by an update MUST keep the commit it left, as [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates) states.
- Loading a plugin of a clone, and what it reads later, MUST be as [Plugin System: Plugin Model](../specs/plugin-system/index.md#plugin-model) states, and an update MUST validate its target before it moves the checkout, as [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates) states. Adding a clone MUST validate the same committed files, as [Plugin System: Marketplace Management](../specs/plugin-system/index.md#marketplace-management) states.
- The demonstration marketplace MUST gain a plugin that lists what is installed and shows a module's code and imports.

## Design

**Reading.** `tx-market` reads a clone through Git's object store: one `git cat-file --batch --follow-symlinks` process per read, or one kept for a while, given `<commit>:<path>`. It follows links within the tree and reports one that leaves it, so containment needs no second check. The process runs with `GIT_NO_LAZY_FETCH=1` and `GIT_ALLOW_PROTOCOL` set and empty, which allows no transport at all: with the first, a blob a reduced retrieval left out is reported missing rather than fetched; the second makes the same promise on a Git too old to know the first, where the process ends instead and the read is refused all the same. Every Git process `tx` runs for a marketplace, which all start in one place (`crates/tx-market/src/git.rs:67`), gets `GIT_NO_REPLACE_OBJECTS=1`, so no replacement ref stands in for an object. A live reference is read from its directory with the containment check a module import uses today, and one more that check does not make: what the links lead to is not under `.git`.

**Modules.** `tx-plugin` gains a form of its stripper that leaves `import` as it is, for the languages `Language::of` (`crates/tx-plugin/src/strip.rs:39`) knows and for `.tsx`, which stays unknown to plugin loading. The parser already records every import with its position, but the stripper keeps only the first for each specifier (`crates/tx-plugin/src/strip.rs:226`), so this form collects them one by one. It runs on a thread of its own, away from the plugin's isolate.

**Keeping commits.** Before a checkout moves, the commit it holds is recorded as a ref, `refs/tx/held/<time>-<commit>`, in the namespace `refs/tx/tip` already uses (`crates/tx-market/src/checkout.rs:9`). It is written in the one function that moves a checkout for an update (`crates/tx-update/src/marketplace.rs:305`). One written for a move that then failed names the commit still installed, does no harm and expires like the others. Expiry is a step of its own, after a marketplace's item has been gathered and applied and whatever came of it, but for an update turned away by the lock and one abandoned before the move, which leave before it: a remote that could not be reached and the early return for a checkout with nothing to do (`crates/tx-update/src/marketplace.rs:301`) included. Nothing runs in the background. A commit an update moved forward from is part of the branch's history, so its ref keeps nothing that would otherwise go; only a rewritten branch, or a pin that moved back, keeps objects longer.

**Validating what is committed.** An update checks out its target and validates the working tree today (`crates/tx-update/src/marketplace.rs:305`, `crates/tx-market/src/retrieve.rs:139`). It does this in the other order instead: the manifest is read at the target commit, as selecting a version already does (`crates/tx-market/src/checkout.rs:170`), the contents a reduced retrieval needs are brought into the object store, each file the manifest names is looked up there, and only then does the checkout move. Adding a clone validates its staging directory's files today (`crates/tx-market/src/retrieve.rs:272`); it uses the same check instead, at the commit it selected, before it publishes. Git writes the files first and changes the checked-out commit last, in one step, so a reader finds the earlier commit or the new one, both validated, and an update killed midway leaves the earlier one. The Git that moves a checkout runs in a process group of its own, so Ctrl+C at a terminal reaches `tx` and not Git, and does not cut the move short. A lock file left by a Git that was killed blocks the next update, with the remedy.

**One update at a time.** An update holds an exclusive advisory lock on the clone's `.git` directory while it plans the move, validates, moves the checkout and records what it must; a removal takes it before it touches anything, stored values and approvals included, and holds it to its end. Taking it writes nothing, it is tried and never waited for, and it ends with the last process that holds it, so there is nothing to recover. Once it holds the lock, it checks that the directory it locked is still the `.git` of the marketplace installed under that name, and otherwise fails as if the lock were held: a removal and a new installation may have come between. From then on neither can, because a removal needs the lock. The Git that moves the checkout inherits it: should `tx` be killed meanwhile, no other update starts until Git is done. Git's own lock on the index is not enough, because Git releases it before it publishes the new commit: a second update could plan from the earlier one in between. Readers never take the lock.

**Loading plugins.** The catalogue reads the checked-out commit once, reads the clone's manifest at it and gives it to whatever loads the plugin, together with the grant decided from that manifest. The resolver and the asset reader, which read the checkout today (`crates/tx-plugin/src/marketplace.rs:75` for a module), read that commit from the object store by the same path as `read`, for the entry and for anything read later. The paths of a manifest and of an import keep their own rules: `./src/main.ts` is resolved against the root and `../shared.ts` against the importing file, and what results is looked up. The stricter rule on the parts of a `path` is for what a plugin passes to `tx.marketplaces`. A live reference is read from its directory as before.

**Updating.** The gather and apply of one marketplace item become callable without the command around them, and `tx.marketplaces.update` calls them on a thread, one at a time.

### Decisions

- **One capability for all of it.** Reading and updating could be two. Both concern everything the user installed, and an update follows the rules of the user's own command, so a second question would add a line to approve and no choice worth making.
- **Read from the object store, not the working tree.** A path at a commit then always has the same bytes, whatever was edited in the checkout, and an earlier commit needs no second checkout.
- **Plugins run from the object store too.** Reading the working tree and falling back to the store once a checkout has moved was rejected: between looking at the commit and reading the file an update can move it. The cost is that an edit in a clone no longer runs, which a live reference is for, and which blocked the next update anyway.
- **Validate the target before the move.** Validating after it was rejected: for a time an unvalidated commit is checked out, and hiding it from every reader, in this process and others, needs a lock readers take too and a recovery for an update cut short.
- **Earlier commits stay for a time.** [Plugin System: Why an Earlier Commit Stays Readable](../specs/plugin-system/index.md#why-an-earlier-commit-stays-readable) gives the reason. Rejected: only the current commit, which breaks a page opened before an update; a checkout for each commit, which costs its disk space again and has to be cleaned up; any commit the store happens to hold, which would serve code that was never installed; and keeping every commit, which never ends.
- **Specifiers are listed, not rewritten.** Where a package name or `./chart.ts` lives is known only to the plugin serving the page: an import map, a rewritten address, or a refusal.
- **A syntax error is a result.** An author's mistake in a file is ordinary while they edit it, and its position is what they need, which a rejection's message could only carry as text.
- **`.tsx` for modules, not for an `entry`.** A cell screen is described with plain objects and has no JSX runtime to compile to.
- **An update is one marketplace, asked for by name.** It keeps [Updates: Never Automatic](../specs/updates/index.md#never-automatic) meaningful: nothing happens that no one asked for, and the executable stays out of reach.

### Non-Goals

- Adding, removing, approving or pinning a marketplace from a plugin.
- Telling a plugin that a live marketplace was edited, or that another process updated one.
- Bundling, minifying, source maps, and compiling any other language.
- Writing to a marketplace, or reading any file outside one.
- Any of this on the web target.

## Tasks

- [ ] Desktop: validating a clone as committed, when it is added and before an update moves its checkout; one update of a marketplace at a time; keeping and expiring earlier commits; loading a clone's manifests, entries, modules and assets, and exporting, from the commit installed; the manual's account of updates and local edits
- [ ] Desktop: `marketplaces` in the manifest, approval and the grant; `list`, `read` and `module`; the refusal on the web with its test; their declarations and type fixtures; the demonstration plugin; the manual's capability, bounds and data directory sections
- [ ] Desktop: `update`, with its declaration, type fixtures and tests, and the manual's account of it beside `tx update`

## References

- Spec: [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces), [Updates: Never Automatic](../specs/updates/index.md#never-automatic), [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates)
- Related changes: [0058-add-updates](./0058-add-updates.md), [0086-let-a-plugin-declare-a-browser-module](./0086-let-a-plugin-declare-a-browser-module.md)
- [git cat-file](https://git-scm.com/docs/git-cat-file)
