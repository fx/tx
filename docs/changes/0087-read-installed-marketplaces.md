# 0087: Read Installed Marketplaces

## Summary

Add the `marketplaces` capability: `tx.marketplaces` lists the installed marketplaces with their manifests, reads files from them at an exact commit, and turns a TypeScript module into JavaScript with its imports listed. An update validates its target before the checkout moves, and the commit it leaves stays readable for a time. Implements [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces).

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0058, 0086

## Motivation

- A plugin that serves pages ([0085](./0085-let-plugins-accept-http-requests.md)) has no way to reach the browser modules other plugins declare ([0086](./0086-let-a-plugin-declare-a-browser-module.md)), nor its own files. A documentation viewer or a marketplace browser has the same need.
- Browsers do not run TypeScript or JSX. The host already removes types to load a plugin, and a plugin doing it again would ship a compiler and spend its run bound on it.
- An update validates a commit only after checking it out, so whoever reads the marketplace in between is told of a commit that may be refused a moment later. It also leaves nothing that says which earlier commits were installed, so a page served before it cannot ask for the rest of its modules.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests. The refusal on the web MUST be tested in the worker harness (`crates/tx-plugin/tests/worker.rs`); everything else exists only on the desktop.
- Every member MUST be tested refused when undeclared and unapproved, in a command, a screen and a provider when approved, and approval MUST be tested for its text and for a provider's reach.
- Listing MUST be tested with a clone, one whose checkout was edited to declare another capability, a live reference, one whose manifest is a link into `.git`, an unreadable, an incompatible and a missing marketplace, and a plugin withheld for each reason.
- Every `problem` and rejection MUST be tested to tell no source, remote address, remote output or absolute path, with one given as an argument too.
- Reading MUST be tested against real Git repositories: the installed commit, an earlier one still kept, one past its time and one never installed, each with a replacement ref present and with the working tree modified; links inside the tree, out of it and into `.git`; each kind of path refused, for a clone and a live reference alike; a file over the bound; one a reduced retrieval left out, with nothing sent to the remote; and `read` and `module` while an update moves the marketplace.
- Modules MUST be tested for each extension, types and JSX, each kind of import with its position, a file that is not UTF-8, and a syntax error's position.
- An update MUST be tested never checking out a commit that fails validation, for a full and a reduced retrieval, and accepting a target whose manifest or entry is a link inside the tree, or whose entry is written with a `.` part, for both. A tip whose manifest is a link to one that needs a later `tx` MUST be tested leading an update, a dry run and an installation to a compatible version.
- Retention MUST be tested over an update forward and a branch rewritten, the passing of the time with and without a later update, each outcome of that update, a dry run expiring nothing, `git gc`, and removal of the marketplace.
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
- An update MUST validate its target before it moves the checkout, as [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates) states. Adding a marketplace chooses among its versions with the same reader. Apart from that, adding, loading, exporting and removing one stay as they are.
- The demonstration marketplace MUST gain a plugin that lists what is installed and shows a module's code and imports.

## Design

**Reading.** `tx-market` reads a clone through Git's object store, one part of a path at a time: `git ls-tree -z` names what a tree holds under that part, and `git cat-file` prints a link's target or the file. `tx` follows the links itself, `.` and `..` parts included and at most 40 of them, and refuses one that leaves the tree, so containment needs no second check. Rejected: `git cat-file --batch --follow-symlinks`, which does not follow a target with a `.` part and takes a line break in a path for the end of it. The processes run with `GIT_NO_LAZY_FETCH=1` and `GIT_ALLOW_PROTOCOL` set and empty, which allows no transport at all: with the first, a blob a reduced retrieval left out is reported missing rather than fetched; the second makes the same promise on a Git too old to know the first, where the process fails instead and the read is refused all the same. Every Git process `tx` runs for a marketplace, which all start in one place (`crates/tx-market/src/git.rs:67`), gets `GIT_NO_REPLACE_OBJECTS=1`, so no replacement ref stands in for an object. A live reference is read from its directory with the containment check a module import uses today, and one more that check does not make: what the links lead to is not under `.git`.

**Modules.** `tx-plugin` gains a form of its stripper that leaves `import` as it is, for the languages `Language::of` (`crates/tx-plugin/src/strip.rs:39`) knows and for `.tsx`, which stays unknown to plugin loading. The parser already records every import with its position, but the stripper keeps only the first for each specifier (`crates/tx-plugin/src/strip.rs:226`), so this form collects them one by one, after the types are gone. The compiler obeys a `@jsxRuntime classic` comment, which leaves JSX calling a `React` nothing imports, so the comments that choose another runtime are hidden from it. It runs on a thread of its own, away from the plugin's isolate. The compiler has no limit on recursion, and a stack that overflows ends `tx`; here a file nobody runs could do that. The thread therefore has a stack of 256 MiB, of which only what is used takes memory, and a file with more than 10,000 brackets open at once is a `ModuleProblem`. The count takes in the text of strings and comments, closing brackets as well as opening ones, so the limit is high, and it guards against accidents, not against a file made to defeat it. Nesting without brackets is not counted: JSX elements directly inside each other, or a chain of operators, still overflow the stack somewhere above 30,000 levels, as they do when a plugin is loaded. What the parser does not report, an export of a name that does not exist for one, is left to the browser.

**Keeping commits.** Before a checkout moves, the commit it holds is recorded as a ref, `refs/tx/held/<time>-<commit>`, in the namespace `refs/tx/tip` already uses (`crates/tx-market/src/checkout.rs:9`). It is written in the one function that moves a checkout for an update (`crates/tx-update/src/marketplace.rs:305`); when it cannot be written, the checkout does not move. Expiry is a step of its own, after a marketplace's item has been gathered and applied and whatever came of it, a fetch that failed included. When letting go fails, that is not a failed update: the next one tries again. A commit an update moved forward from is part of the branch's history, so its ref keeps nothing that would otherwise go; only a rewritten branch, or a pin that moved back, keeps objects longer.

**Validating the target.** An update checks out its target and validates the working tree today (`crates/tx-update/src/marketplace.rs:305`, `crates/tx-market/src/retrieve.rs:139`). It does this in the other order instead: the manifest is read at the target commit, each file it names is looked up there, the contents a reduced retrieval needs are brought into the object store, and only then does the checkout move. The commit's tree says whether a path is an ordinary file, so validating brings no contents but the manifest and what a link leads to, and no path is unknown for want of a complete tree. Each lookup follows links as a plugin's read does, and a path keeps the meaning it has when a marketplace is added, `.` and `..` parts included. The one function that reads a manifest at a commit (`crates/tx-market/src/checkout.rs:170`) changes to this reader, so choosing a version, a dry run and validation all see the same manifest; unlike a plugin's read, it may fetch what a link leads to. A reduced retrieval is widened to the directories the target needs before the move, so that the one Git command that moves the checkout writes all of them. When the manifest or a file it names is a link, or is named with a `..` part, the complete tree is retrieved instead; so it is when a directory's name cannot be written as a sparse pattern, because it holds a line break or begins or ends with a space, and when widening fails. Untracked files in the way are looked for before widening, since Git overwrites them once a directory is part of the checkout. The contents are brought by checking the target out into a temporary directory with an index of its own (`git read-tree -u`), which fetches what is missing for exactly the files the move will write, all at once. A failure after the widening leaves the checkout wider than its commit needs, never without a file it needs. Git changes the checked-out commit last, in one step, so a reader finds the earlier commit or the new one, both validated. Two updates of the same marketplace at once are not kept apart until [0089](./0089-update-a-marketplace-from-a-plugin.md) adds a lock.

### Decisions

- **One capability, approved once.** Reading and having a marketplace updated could be two. Both concern everything the user installed, so a second question would add a line to approve and no choice worth making. The approval text names both from the start, before `tx.marketplaces` offers updating, because an approval must cover exactly what was shown.
- **Read from the object store, not the working tree.** A path at a commit then always has the same bytes, whatever was edited in the checkout, and an earlier commit needs no second checkout.
- **Plugins still run from the checkout.** Running them as committed as well was rejected here: it would stop an edit in a clone from running, which is a change of its own and not needed to read one.
- **Validate the target before the move.** Validating after it was rejected: for a time an unvalidated commit is checked out, and `list` would report it.
- **Earlier commits stay for a time.** [Plugin System: Why an Earlier Commit Stays Readable](../specs/plugin-system/index.md#why-an-earlier-commit-stays-readable) gives the reason. Rejected: only the current commit, which breaks a page opened before an update; a checkout for each commit, which costs its disk space again and has to be cleaned up; any commit the store happens to hold, which would serve code that was never installed; and keeping every commit, which never ends.
- **Specifiers are listed, not rewritten.** Where a package name or `./chart.ts` lives is known only to the plugin serving the page: an import map, a rewritten address, or a refusal.
- **A syntax error is a result.** An author's mistake in a file is ordinary while they edit it, and its position is what they need, which a rejection's message could only carry as text.
- **`.tsx` for modules, not for an `entry`.** A cell screen is described with plain objects and has no JSX runtime to compile to.

### Non-Goals

- Adding, removing, updating, approving or pinning a marketplace from a plugin.
- Telling a plugin that a live marketplace was edited, or that another process updated one.
- Bundling, minifying, source maps, and compiling any other language.
- Writing to a marketplace, or reading any file outside one.
- Any of this on the web target.
- Keeping an update from fetching or moving submodules: its fetch and its checkout follow the user's own `submodule.recurse` setting, as before.
- Applying Git attributes that change a file's contents when it is checked out, such as `working-tree-encoding` or a filter, when a target is validated: it is judged by its contents as committed.
- Following a link whose target is not valid UTF-8, or accepting a path that is not.
- Widening or completing a reduced checkout when the remote no longer has the contents of the commit it holds, because its history was rewritten and pruned: the update fails before anything moves, and removing the marketplace and adding it again brings it back.

## Tasks

- [x] Desktop: validating an update's target before its checkout moves, and keeping and expiring earlier commits; the manual's account of updates
- [x] Desktop: `marketplaces` in the manifest, approval and the grant; `list` and `read`; the refusal on the web with its test; their declarations and type fixtures; a demonstration plugin that lists what is installed; the manual's capability, bounds and data directory sections
- [x] Desktop: `module`, its declarations and type fixtures; the demonstration plugin showing a module's code and imports; its part of the manual

## References

- Spec: [Plugin System: Reading Marketplaces](../specs/plugin-system/index.md#reading-marketplaces), [Updates: Marketplace Updates](../specs/updates/index.md#marketplace-updates)
- Related changes: [0058-add-updates](./0058-add-updates.md), [0086-let-a-plugin-declare-a-browser-module](./0086-let-a-plugin-declare-a-browser-module.md)
- [git cat-file](https://git-scm.com/docs/git-cat-file)
