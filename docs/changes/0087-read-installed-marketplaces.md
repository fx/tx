# 0087: Read Installed Marketplaces

## Summary

Add the `marketplaces` capability: `tx.marketplaces` lists the installed marketplaces with their manifests, reads files from them at an exact commit, turns a TypeScript module into JavaScript with its imports listed, and updates one marketplace when the plugin asks. A running plugin keeps the code of the commit it was loaded from when its marketplace moves. Implements [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** draft
**Depends On:** 0058, 0086

## Motivation

- A plugin that serves pages ([0085](./0085-let-plugins-accept-http-requests.md)) has no way to reach the browser modules other plugins declare ([0086](./0086-let-a-plugin-declare-a-browser-module.md)), nor its own files. A documentation viewer or a marketplace browser has the same need.
- Browsers do not run TypeScript or JSX. The host already removes types to load a plugin, and a plugin doing it again would ship a compiler and spend its run bound on it.
- A long-running plugin shows what was installed when the user last ran `tx update` in a terminal. A plugin that manages what is installed should be able to offer an update where the user already is.
- Once a marketplace can move while its plugins run, a module a plugin imports late would come from the new commit and run with the access approved for the old one.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. The refusal on the web MUST be tested in the worker harness (`crates/tx-plugin/tests/worker.rs`); everything else exists only on the desktop.
- Every member MUST be tested refused when undeclared and unapproved, in a command, a screen and a provider when approved, and approval MUST be tested for its text and for a provider's reach.
- Listing MUST be tested with a clone, a live reference, an unreadable, an incompatible and a missing marketplace, a plugin awaiting approval and one whose provider cannot run, and while another process has moved a checkout and not yet validated it, validation then passing and failing.
- Every `problem`, `detail` and rejection MUST be tested to tell no source, remote address, remote output or absolute path, with a broken reference, an unreadable manifest, a remote that cannot be reached, a blocked update and one that fails validation.
- Reading MUST be tested against real Git repositories: the current commit, an earlier one still kept, one past its time, one fetched and never installed; a modified working tree that does not show; links inside the tree, out of it and into `.git`; each kind of path refused, for a clone and a live reference alike; a directory and other files that are not regular; a file over the bound; a file a reduced retrieval left out, refused with nothing sent to the remote; and a live reference whose file changes between two reads.
- Modules MUST be tested for each extension, type-only imports gone, constructs with run-time meaning kept, JSX with the default source and a named one, the order and position of each kind of import, a specifier imported twice and one written with an escape, and a syntax error's line and column after a character outside the basic plane.
- Retention MUST be tested over an update forward, a branch rewritten and pinned to, an update that failed validation, the passing of the time without a later update and with one that moved, found nothing, was blocked, failed or was a dry run, `git gc` and removal of the marketplace.
- A module first imported after the marketplace moved MUST be tested coming from the commit the plugin was loaded from, by an update from this process and from another, and refused once that commit is no longer kept.
- `update` MUST be tested in each case — moved, current, blocked, failed validation and restored, pinned, incompatible, and rejected for a live reference — contacting no remote but the marketplace's own and leaving the executable alone, for a marketplace named `tx` too; and in two calls at once, and at a stop before and after the checkout began to move.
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
- A late import MUST be read as [Plugin System: Plugin Model](../specs/plugin-system/index.md#plugin-model) states.
- The demonstration marketplace MUST gain a plugin that lists what is installed and shows a module's code and imports.

## Design

**Reading.** `tx-market` reads a clone through Git's object store: one `git cat-file --batch --follow-symlinks` process per read, or one kept for a while, given `<commit>:<path>`. It follows links within the tree and reports one that leaves it, so containment needs no second check. The process runs with `GIT_NO_LAZY_FETCH=1` and `GIT_ALLOW_PROTOCOL=none`: with the first, a blob a reduced retrieval left out is reported missing rather than fetched; the second makes the same promise on a Git too old to know the first, where the process ends instead and the read is refused all the same. A live reference is read from its directory with the containment check a module import uses.

**Modules.** `tx-plugin` gains a form of its stripper that leaves `import` as it is, for the languages `Language::of` (`crates/tx-plugin/src/strip.rs:39`) knows and for `.tsx`, which stays unknown to plugin loading. The parser already records every import with its position, but the stripper keeps only the first for each specifier (`crates/tx-plugin/src/strip.rs:226`), so this form collects them one by one. It runs on a thread of its own, away from the plugin's isolate.

**Keeping commits.** Before a checkout moves, the commit it holds is recorded as a ref, `refs/tx/held/<time>-<commit>`, in the namespace `refs/tx/tip` already uses (`crates/tx-market/src/checkout.rs:9`). It is written in the one function that moves a checkout for an update (`crates/tx-update/src/marketplace.rs:305`), and dropped when validation fails and the checkout is restored. Expiry is a step of its own, after a marketplace's item has been gathered and applied and whatever came of it: a remote that could not be reached and the early return for a checkout with nothing to do (`crates/tx-update/src/marketplace.rs:301`) included. Nothing runs in the background. A commit an update moved forward from is part of the branch's history, so its ref keeps nothing that would otherwise go; only a rewritten branch, or a pin that moved back, keeps objects longer.

**The commit installed.** A second ref, `refs/tx/installed`, says which commit readers see. An update writes the commit it is leaving there before it moves the checkout and advances the ref once the new commit is valid; a restored checkout leaves it where it was. A clone without the ref, one never updated since, is read at its checked-out commit. The manifest `list` returns is read at that commit too, so a reader in any process sees one commit or the other and never the one being validated, with no lock.

**Late imports.** A loaded plugin remembers the commit its marketplace was at. The resolver reads modules from the checkout when they are imported (`crates/tx-plugin/src/desktop.rs:328`); when the checkout is no longer at that commit it resolves and reads them from the object store at it, by the same path as `read`.

**Updating.** The gather and apply of one marketplace item become callable without the command around them, and `tx.marketplaces.update` calls them on a thread, one at a time.

### Decisions

- **One capability for all of it.** Reading and updating could be two. Both concern everything the user installed, and an update follows the rules of the user's own command, so a second question would add a line to approve and no choice worth making.
- **Read from the object store, not the working tree.** A path at a commit then always has the same bytes, whatever was edited in the checkout, and an earlier commit needs no second checkout.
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

- [ ] Desktop: `marketplaces` in the manifest, approval and the grant; `list`, `read` and `module`; the commit installed, keeping and expiring earlier commits, and late imports from the commit a plugin was loaded from; the refusal on the web with its test; the declarations and type fixtures; the demonstration plugin; the manual's capability, bounds and data directory sections. Until the next task lands, `update` is refused as unavailable
- [ ] Desktop: `update`, with its tests, and the manual's account of it beside `tx update`

## References

- Spec: [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces), [Updates: Never Automatic](../specs/updates/index.md#never-automatic), [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates)
- Related changes: [0058-add-updates](./0058-add-updates.md), [0086-let-a-plugin-declare-a-browser-module](./0086-let-a-plugin-declare-a-browser-module.md)
- [git cat-file](https://git-scm.com/docs/git-cat-file)
