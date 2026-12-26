# Updates

## Overview

`tx` keeps two kinds of installed things current: the executable itself, and the marketplaces the user has installed. One command, `tx update`, gathers what could change and applies it. Nothing about it is automatic — `tx` never checks for a new version on an invocation the user did not spend on updating.

`tx update` is a host command on the desktop. The host owns both kinds of update item: installed marketplace checkouts, whose storage and manifests [Plugin System](../plugin-system/) owns, and the running `tx` executable, which is updated last. Plugins contribute no items to it; one the user approved for `marketplaces` may ask for a single marketplace to be updated, under [Plugin System: Reading Marketplaces](../plugin-system/index.md#reading-marketplaces). The web target has no updates: a web deployment is whatever its publisher deployed.

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. [Change 0058](../../changes/0058-add-updates.md) plans the work, [Change 0087](../../changes/0087-read-installed-marketplaces.md) validating a target before the checkout moves and keeping earlier commits, [Change 0089](../../changes/0089-update-a-marketplace-from-a-plugin.md) updates a plugin asks for, [Change 0101](../../changes/0101-select-past-unknown-capabilities.md) selecting past a tip that declares what the running `tx` does not know, and [Change 0111](../../changes/0111-limit-an-update-to-the-named-items.md) gathering only the named items.

## Background

Two things on a user's machine go out of date: the `tx` executable, and the marketplaces the user installed, each of which is a Git checkout. One command brings both up to date, and only when the user runs it. The one other way is a plugin the user approved to ask for a marketplace's update.

Updating is a host command over a fixed set of host-owned items. It runs no plugin code, so it works while a marketplace's plugins cannot be loaded, which is exactly when a user needs it. What it guarantees: `tx` never runs it unasked, a dry run changes nothing, one failure does not stop the rest, a marketplace only moves forward unless the user pinned it or the running `tx` refuses the commit it is on, and the executable is replaced atomically or not at all.

A marketplace's manifest declares the capabilities its plugins need and the providers they use, and a user approves them under [Plugin System: Approval](../plugin-system/index.md#approval). An update can widen that declaration. This spec owns what updating does and reports when it does.

Related specs: [Architecture](../architecture/) owns the command line and the release assets. [Plugin System](../plugin-system/) owns marketplaces, manifests, compatibility declarations, and approval.

## Requirements

### Never Automatic

- `tx` MUST NOT check for updates of anything, ever, except while running an update command the user invoked, or while performing `tx.marketplaces.update` for a plugin the user approved for it, under [Plugin System: Reading Marketplaces](../plugin-system/index.md#reading-marketplaces). That call concerns the one marketplace it names. `tx` MUST NOT make such a call itself, suggest one, or report to a plugin that an update is available, except in the result of the update that plugin asked for.
- Apart from that call, no invocation that is not an update command MAY contact a remote to learn what version of anything is available, read a cached update result, or print an update notice. This binds opening the application, opening a plugin, running a plugin command, resolving a name on the command line, `--version`, `--help`, and every host command other than `update`. It binds update traffic only: a command whose own work is a network operation the user asked for — cloning a marketplace, resolving a ref the user named — is unaffected, and so is a request a plugin makes through an approved capability, which is that plugin's traffic and not a check `tx` makes.
- `tx` MUST NOT install, schedule, or rely on a background process, timer, daemon, or shell hook to check for or apply updates. Moving a checkout, once begun, MAY finish after `tx` has exited.
- `tx` MUST NOT persist "an update is available" as state. A gathered result lives as long as the command that gathered it.
- These prohibitions are absolute and are not configurable. There is no opt-in flag, environment variable, or configuration key that turns automatic checking on, because a setting that exists gets set.

#### Scenario: A normal invocation stays offline

- **GIVEN** a newer `tx` release and newer marketplace commits exist
- **WHEN** the user opens the application, opens a plugin, or runs any command other than an update command, including `tx --version`
- **THEN** the host makes no request to learn what is available, no update notice is printed or shown, and nothing is written to disk about available versions

### The Update Command

- `tx update` MUST be a host command, under the name [Architecture: Command Line](../architecture/index.md#command-line) reserves for it. As that section requires of every host command, it MUST run without opening a window and MUST NOT require a display. `update` is the whole command: it has no subcommands.
- The web target MUST NOT offer updating in any form, per [Architecture: Web Target](../architecture/index.md#web-target).
- Update items are owned by the host. They MUST be exactly every installed marketplace, per [Marketplace Updates](#marketplace-updates), and the running executable, per [Executable Updates](#executable-updates). A plugin MUST NOT be able to add, remove, or change an update item; asking for one marketplace's update changes nothing about what the item does.
- `tx update` MUST gather every update item in scope, apply everything applicable, and report the outcome.
- `tx update --dry-run` MUST gather and report exactly what `tx update` would gather, and MUST NOT apply anything.
- Gathering is identical in both modes and MAY contact a remote, because learning what is available is what gathering is. What it MUST NOT do — in either mode — is change anything installed: gathering MUST NOT move, replace, or delete a checkout or an executable, and MUST NOT record an approval. Bookkeeping a gather writes in order to answer the question, such as a repository's remote-tracking refs and the objects behind them, is not a change to anything installed.
- `tx update` MUST accept optional positional arguments naming items to update. With none, every item is in scope. With one or more, only items whose names match are in scope. Names are matched exactly; a name carried by more than one item selects every item that carries it, which is the case for a marketplace the user named `tx`.
- An item that is not in scope MUST NOT be gathered, reported, or applied: with names given, the published version MUST NOT be looked up unless `tx` is one of them, and a marketplace that is not named MUST NOT be fetched. The state of such an item therefore cannot make the command exit non-zero.
- A name that no item carries MUST be reported as an error and MUST make the command exit non-zero. The executable carries the name `tx` also when its published version cannot be looked up. Where the installed marketplaces cannot be read, which names they carry is unknown, so that failure MUST be reported and no name MUST be reported as carried by nothing.
- Gathering and applying MUST both run in one fixed order: every marketplace in scope, in marketplace name order, and then the executable, last. The executable is replaced last so that a failure replacing it leaves the marketplaces already updated, and a failed self-update cannot strand them. Replacing the executable does not affect the running process, which keeps executing the file it started from.
- Applying MUST be sequential. Two items MUST NOT be applied concurrently, because an update's output belongs to a user reading one thing at a time.
- Applying one item MUST end in exactly one of three ways, and each MUST be reported: it was applied, nothing was applied, or applying it failed. Applying nothing is not a failure and MUST NOT change the exit code — it is the answer for an item that turned out to be current by the time it was asked, or that was declined for a reason needing no action from anyone. A refusal the user has to resolve MUST be a failure instead, so the command exits non-zero while something is outstanding.
- Every gathered item MUST be reported with its name, its current version label, and either the version label it would move to or an indication that nothing is available. An item MAY carry one line of detail, which MUST be reported as it is.
- An item that is already current MUST still be reported, so `tx update --dry-run` answers "is anything out of date" without the user having to interpret silence.
- Version labels are opaque to the command's reporting and to selecting what is in scope, which MUST NOT parse, compare, or order them. Deciding whether something is out of date belongs to the rules for the kind of item it is: [Marketplace Updates](#marketplace-updates) for a marketplace, [Executable Updates](#executable-updates) for the executable.
- A failure to gather one kind of item — the marketplaces as a whole, or the executable — MUST NOT prevent the other, where it is in scope, from being gathered, applied, or reported. It MUST be reported naming what could not be gathered, and MUST make the command exit non-zero. Failing to read the installed marketplaces is such a failure whatever is named, also when only `tx` is: a marketplace of that name may be among them.
- An item gathered with a failure of its own MUST be reported as failed, MUST make the command exit non-zero, and MUST NOT be applied. Its siblings MUST be reported and applied normally: one unusable installation among several is not a reason to withhold the others, and it is exactly what a user runs an update to find out about.
- A failure applying one item MUST NOT prevent the remaining items from being applied. Each failure MUST be reported against the item it belongs to and MUST make the command exit non-zero.
- *Gathering succeeded* when nothing failed to be gathered, the installed marketplaces included, no item came back carrying a failure, and every name matched an item. `tx update` MUST exit zero when gathering succeeded and every item in scope either applied successfully or had nothing to apply, and MUST exit non-zero otherwise.
- `tx update --dry-run` MUST exit zero when gathering succeeded, whether or not updates are available, and MUST exit non-zero otherwise, exactly as a real run does. An available update is not a failure, and a dry run that exits non-zero for one cannot be used to check anything.
- Results MUST go to standard output and failures to standard error, so a user can pipe one without losing the other.
- `tx update` MUST be able to gather and apply while the things it manages are broken. What it reports MUST come from what it reads out of storage, never from a plugin having loaded or run, because updating is how a user fixes a marketplace whose current commit is refused. `tx update` MUST NOT load or run any plugin.

#### Scenario: Dry run applies nothing

- **GIVEN** an out-of-date marketplace and an out-of-date executable
- **WHEN** the user runs `tx update --dry-run`
- **THEN** both are reported with their current and available versions, the marketplace's checked-out commit and working tree are unchanged, the installed executable is byte-for-byte unchanged, and the command exits zero

#### Scenario: One failure does not stop the run

- **GIVEN** three items are in scope and applying the first fails
- **WHEN** `tx update` runs
- **THEN** the remaining two are still applied, the failure is reported on standard error against the item that failed, and the command exits non-zero

#### Scenario: A named marketplace without the release host

- **GIVEN** installed marketplaces `alpha` and `tools`, where `tools` is out of date and neither the remote of `alpha` nor the release host can be reached
- **WHEN** the user runs `tx update --dry-run tools` and then `tx update tools`
- **THEN** neither the release host nor the remote of `alpha` is contacted, only `tools` is reported, the second command updates it, and both exit zero

#### Scenario: Updating a broken marketplace

- **GIVEN** an installed marketplace whose current commit fails validation, so its plugins are refused whenever one is asked for
- **WHEN** the user runs `tx update`
- **THEN** the marketplace is gathered and updated like any other, and a commit that validates resolves the failure

#### Scenario: Nothing to do

- **GIVEN** every installed item is current
- **WHEN** the user runs `tx update`
- **THEN** each item is reported as current, nothing is applied, nothing installed changes, and the command exits zero

### Marketplace Updates

Every installed marketplace is one update item. [Plugin System: Marketplace Management](../plugin-system/index.md#marketplace-management) owns marketplace storage, names, classification, and clone behavior, and [Plugin System: Marketplace Manifest](../plugin-system/index.md#marketplace-manifest) owns the manifest and its validation; this section owns only what updating one means.

- Each installed marketplace in scope MUST be gathered as one item named by its local marketplace name.
- A cloned marketplace's version label MUST identify the commit its checkout holds, and MUST prefer a tag reachable from that commit when one exists, so a user reads `v1.4.0` rather than a bare hash where the marketplace publishes tags.
- A referenced local marketplace MUST be reported as live and MUST NOT be fetched, moved, or modified. Its contents are whatever its directory holds when `tx` runs, so it has no version to compare and nothing to apply.
- Gathering a cloned marketplace MUST contact its recorded remote to learn what is available, and MUST NOT modify the checkout: after gathering, the working tree and the checked-out commit MUST be exactly as they were. Updating remote-tracking state is not a modification of the checkout.
- Gathering MUST resolve what the marketplace tracks: the remote's current default branch when it is not pinned, and its pinned ref when it is, per [Marketplace Versions and Pins](#marketplace-versions-and-pins). For an unpinned marketplace, [Compatible Marketplace Versions](#compatible-marketplace-versions) decides whether that branch's commit or one from its release history is the target.
- Fetching is a network operation and is therefore non-interactive on the terms [Plugin System: Marketplace Management](../plugin-system/index.md#marketplace-management) requires of every operation against a remote, which that section owns and this bullet only points at. It matters more here than anywhere else: `tx update` without names walks every installed marketplace, so one credential or host-key prompt would stall the whole run over a transport the user was not asked about.
- A fetch MUST use the remote recorded in the checkout, exactly as it stands. The SSH retry that [Plugin System: Marketplace Management](../plugin-system/index.md#marketplace-management) requires of `marketplace add` MUST NOT be applied to a fetch: the recorded remote is the source the marketplace was successfully cloned from, so there is no second spelling of it to try.
- The *commit installed* of a cloned marketplace is the one its checkout is at. An update changes it only to a commit it has validated. What a commit holds is what its hash names: a replacement ref in the clone MUST be ignored wherever `tx` selects, validates, checks out or reads a commit. A manifest that is a link inside the tree is the file it leads to, wherever `tx` reads one at a commit.
- Applying MUST move the checkout to the resolved target commit and MUST NOT merge, rebase, or create a commit.
- Applying MUST refuse a checkout carrying modifications to tracked files, and MUST report the marketplace as blocked rather than discarding them.
- An untracked file MUST NOT block an update on its own: one that is in nothing's way is not a reason to refuse. An untracked file occupying a path the target commit tracks MUST block it: the file cannot be kept and moved to, and it MUST NOT be discarded to make room. That collision MUST be reported as blocked, naming the path.
- An unpinned marketplace MUST only move forward: applying MUST refuse when its current commit is not an ancestor of the target, which is what a force-pushed or rewritten upstream looks like, and MUST report it as blocked with the remedy. A pin MAY move a checkout to any commit, in either direction, because the user named it. The one exception for an unpinned marketplace is a target selected from its release history, which [Compatible Marketplace Versions](#compatible-marketplace-versions) owns.
- Among all running `tx` processes, at most one update of a cloned marketplace MUST be applied at a time, from the last look at what it will change until the checkout has moved and commits past their time are let go. Another update, or a removal of that marketplace, MUST NOT wait for it: it MUST be reported as failed, saying to run it again. A removal MUST make sure of this before it changes anything, stored values and approvals included. The same holds for an update or a removal that finds the marketplace it began with removed, or installed again, since.
- An update MUST fetch and move the marketplace's own repository and nothing else: no submodule is fetched or checked out.
- Before the checkout moves, the target commit MUST be validated by the rules for a marketplace being added, with its manifest and files read from the commit, which holds nothing under `.git`, since it may declare different plugins, entries, or capabilities. Every file [Plugin System: Minimal Clone Footprint](../plugin-system/index.md#minimal-clone-footprint) makes available for the target MUST be in the clone before then.
- If validation fails, the checkout MUST NOT move, and the marketplace MUST be reported as failed.
- A commit a checkout held before an update moved it MUST stay readable, under [Plugin System: Reading Marketplaces](../plugin-system/index.md#reading-marketplaces), for 7 days from when that update began to move the checkout, and after that until the end of the next update of that marketplace. Every update of a marketplace that is not a dry run MUST end by no longer keeping the commits past their time, whether it moved the checkout, found nothing to do, was blocked or failed. One that another update turned away, that found its marketplace removed or installed again, or that ended with the plugin or the `tx` that asked for it, leaves that to the next. Removing the marketplace ends the keeping of all of them. Nothing MUST run in the background for this.
- A marketplace with nothing to move to, already at its target or held where it is, MUST NOT be revalidated: applying nothing costs no more than letting go of commits past their time.
- Each marketplace MUST be applied independently. A marketplace that is blocked or fails MUST NOT prevent another from updating.
- Marketplaces MUST be gathered and applied in the marketplace name order [Plugin System: Plugin Names](../plugin-system/index.md#plugin-names) defines.
- An update whose target manifest declares, for a plugin, anything beyond what the user approved MUST still be applied. Updating MUST NOT approve anything and MUST NOT ask for approval. The marketplace's item MUST report, as detail, each plugin that is withheld as a result, or whose browser module alone is, and that `tx marketplace approve <name>` approves it. That report is not a failure: the update was applied, and the exit code is unchanged by it. When a declaration exceeds what was approved, and what being withheld means, are owned by [Plugin System: Approval](../plugin-system/index.md#approval) and, for a provider, [Plugin System: Provided Capabilities](../plugin-system/index.md#provided-capabilities).
- `tx update --dry-run` MUST report the same plugins and the same remedy for the target it would move to, so a user learns that an update widens a plugin's access before taking it.

#### Scenario: An earlier commit expires

- **GIVEN** a marketplace updated ten days ago and not since
- **WHEN** a plugin reads a file at the commit it held before that update, the user then runs `tx update`, which finds nothing new, and the plugin reads it again
- **THEN** the first read succeeds and the second is refused

#### Scenario: A marketplace moves forward

- **GIVEN** an installed cloned marketplace whose remote default branch has advanced
- **WHEN** the user runs `tx update`
- **THEN** the remote's commit is validated, the checkout moves to it, and the new version label is reported

#### Scenario: A live reference is never touched

- **GIVEN** an installed marketplace that references a local directory
- **WHEN** the user runs `tx update`
- **THEN** it is reported as live with nothing to apply, and nothing in the referenced directory is fetched, moved, or modified

#### Scenario: Local modifications block the update

- **GIVEN** an installed cloned marketplace with an edited tracked file
- **WHEN** the user runs `tx update`
- **THEN** the marketplace is reported as blocked, the edit is intact, the checkout has not moved, and the command exits non-zero

#### Scenario: An untracked file in the way blocks the update

- **GIVEN** an installed cloned marketplace holding an untracked file at a path the target commit tracks
- **WHEN** the user runs `tx update`
- **THEN** the marketplace is reported as blocked naming that path, the file is intact, the checkout has not moved, and untracked files elsewhere in the checkout have blocked nothing

#### Scenario: A rewritten upstream blocks the update

- **GIVEN** an unpinned marketplace whose remote branch was force-pushed, so its current commit is not an ancestor of the remote's
- **WHEN** the user runs `tx update`
- **THEN** the marketplace is reported as blocked with the remedy, the checkout has not moved, and other marketplaces still update

#### Scenario: A failed validation leaves the checkout alone

- **GIVEN** a marketplace whose new commit carries an invalid manifest
- **WHEN** `tx update` applies it
- **THEN** the checkout has not moved, the marketplace is reported as failed, and the command exits non-zero

#### Scenario: An update that widens a plugin's access

- **GIVEN** an installed marketplace `tools` whose plugin `notes` is approved for `fetch` to one origin, and a remote commit whose manifest declares a second origin for it
- **WHEN** the user runs `tx update --dry-run` and then `tx update`
- **THEN** the dry run reports the available version with detail naming `notes` and `tx marketplace approve tools`, and changes nothing; the update moves the checkout, records no approval, reports the same detail, and exits zero; and `notes` does not run until the user approves it

### Marketplace Versions and Pins

- `marketplace add` MUST accept a version suffix on its source, spelled `<source>@<ref>`, where the ref is a commit-ish the remote publishes — a tag, a branch, or a commit hash — whose own name contains no `@`. `tx marketplace add fx/cc@1.4.0` installs that version.
- A ref whose name contains `@`, which Git permits and almost nothing uses, MUST be set through `marketplace pin`, where the ref is an argument of its own and needs no separator. The suffix cannot carry one: the separator is the last `@` outside the authority, so such a ref splits in the wrong place and names a source the user did not type. That failure MUST NOT be silent — the addition fails against the remote, reporting the source it actually tried.
- A ref MUST be taken from the source only when the source is not a local directory. [Plugin System: Local Marketplace Sources](../plugin-system/index.md#local-marketplace-sources) classifies the argument exactly as it is typed, first and unchanged; only a source that classification hands to Git MAY be split. A directory named `tools@2` is therefore added as a local reference, not as `tools` at ref `2`; because `@` is outside the marketplace name grammar [Plugin System: Marketplace Management](../plugin-system/index.md#marketplace-management) defines, no name can be derived from it, and the addition requires `--name`.
- Within a Git source, the ref MUST be separated by the last `@` that falls outside the source's authority — the part Git reads to locate the host, which is everything up to the first `/` after a `://` scheme, everything up to the colon in SCP-style `host:path` syntax, and nothing at all in a source carrying neither. An `@` inside the authority is an SSH login or an HTTP(S) credential and MUST NOT be read as a separator; `git@host:owner/repository` and `https://user@host/owner/repository` are unpinned sources.
- The ref MAY contain `/`, so `fx/cc@release/1.4` pins to that branch. Excluding the authority before searching is what makes that unambiguous. It is the same boundary [Plugin System: Local Marketplace Sources](../plugin-system/index.md#local-marketplace-sources) reasons about when it decides that a colon ahead of the first slash means a source carries Git syntax — the rule is shared, and where the authority *ends* is a question only this one has to answer.
- A ref suffix MUST be rejected when it is empty.
- A requested ref MUST be resolved against what the remote publishes, preferring a tag, then a branch, then a commit. A ref that begins with a digit and resolves to none of them MUST additionally be tried with a `v` prefix, so `@1.4.0` finds the `v1.4.0` tag that most repositories publish, this project included. A ref that resolves nowhere after that MUST fail the addition and publish nothing.
- A version suffix MUST NOT contribute to a derived marketplace name. `fx/cc@1.4.0` installs as `cc`.
- A local source given with a version suffix MUST be rejected, naming the reason: a reference is live, so there is no version to pin it to.
- A pinned marketplace MUST record the ref it was pinned to, as the user spelled it, and MUST keep it across updates.
- An unpinned marketplace MUST track its remote's current default branch, and MUST keep tracking it when the remote's default branch is renamed.
- Gathering a pinned marketplace MUST report the pin, and MUST report the commit its ref currently resolves to as what is available. A pin names a ref, not a commit: it is re-resolved on every update, so a pin to a hash never moves, a pin to a branch moves with that branch, and a pin to a tag moves if and only if the remote moves the tag. Following a moved tag is deliberate — the pin says "whatever `v1.4.0` is", and `tx` neither records what it used to be nor asserts that a remote's tags are immutable.
- Gathering a marketplace pinned to a tag MUST additionally report a higher tag published by the remote, as detail, without proposing to apply it. A user who pinned a version still wants to learn a newer one exists; moving them off the version they pinned without being asked would defeat the pin.
- "Higher" MUST mean higher as a semantic version. Only a tag that parses as one may be reported as higher, and only a pin that parses as one may be compared against; a pin to a tag that is not a semantic version reports no comparison at all. Creation time, lexical order, and reachability each order tags differently, and only one of the four answers the question a user asks about a release.
- A tag carrying a pre-release component MUST NOT be reported as higher, whatever the pin is. A user pinned to a release is not asking to hear about `1.5.0-beta.1`, and a pre-release is precisely the version its publisher has not offered yet. A pin MAY itself name a pre-release, and the first ordinary release above it is then reported normally.
- `marketplace pin` MUST set an installed marketplace's pin to a given ref, and MUST take effect on the next update rather than moving the checkout itself. `marketplace unpin` MUST clear it, returning the marketplace to tracking its remote's default branch.
- Pinning MUST reject a ref the remote does not publish. A rejected pin MUST leave the previous pin exactly as it was, so a mistyped ref never silently unpins a marketplace.
- Pinning a referenced local marketplace MUST be rejected for the same reason a local source cannot carry a version suffix.
- `marketplace list` MUST report each marketplace's version label alongside its name and source, and MUST report a referenced local marketplace as live. Listing MUST NOT contact any remote.

#### Scenario: Adding a pinned version

- **GIVEN** the user runs `tx marketplace add fx/cc@1.4.0`
- **WHEN** the marketplace is installed
- **THEN** it is installed as `cc` at the commit `1.4.0` names, its pin is recorded, and `marketplace list` reports that version

#### Scenario: A pin survives an update

- **GIVEN** a marketplace pinned to a tag and a newer tag published on its remote
- **WHEN** the user runs `tx update`
- **THEN** the marketplace is reported as pinned with the newer tag noted, the checkout does not move, and the command exits zero

#### Scenario: A directory beats a version suffix

- **GIVEN** an existing local directory named `tools@2`
- **WHEN** the user runs `tx marketplace add ./tools@2`, and then `tx marketplace add ./tools@2 --name tools-2`
- **THEN** the argument is classified as a live local reference and no ref is parsed from it; the first addition fails asking for `--name`, because `tools@2` is not a valid marketplace name, and the second adds the live local reference as `tools-2`

#### Scenario: Unpinning resumes tracking

- **GIVEN** a marketplace pinned to `v1.4.0` and a remote default branch well ahead of it
- **WHEN** the user runs `tx marketplace unpin cc` and then `tx update`
- **THEN** the marketplace moves to the remote's default branch commit

### Compatible Marketplace Versions

A marketplace that declares which `tx` releases it supports, and which commit carried each of its released versions, per [Plugin System: Marketplace Compatibility](../plugin-system/index.md#marketplace-compatibility), can be installed at the newest version that supports the running `tx` instead of at whatever its default branch holds now. This section owns which commit adding and updating select from that declaration. The fields, their validation, the range semantics, the running `tx` version, and the refusal to load an incompatible marketplace belong to that section and are not restated here.

Three terms are used throughout:

- The **tip** is the commit the remote's default branch points at, as [Marketplace Updates](#marketplace-updates) already resolves it for an unpinned marketplace: the commit `marketplace add` clones onto, and the commit gathering resolves after its fetch.
- A commit is **compatible** when the manifest it carries declares no `tx` range, or declares one the running `tx` version satisfies.
- The **candidate** is the element of the tip manifest's `versions` history with the highest precedence among those whose `version` carries no pre-release component and whose `tx` range the running `tx` version satisfies.

Reports describe a commit by the `version` its manifest declares when it declares one, by the `version` of the history element that selected it when it was selected from the history, and by its version label otherwise.

- Selection MUST apply to an unpinned marketplace cloned from Git, and only to one. A pinned marketplace targets what its pin resolves to, per [Marketplace Versions and Pins](#marketplace-versions-and-pins), and a live reference has no target, per [Marketplace Updates](#marketplace-updates); selection changes neither, and both remain subject to the load-time refusal [Plugin System: Marketplace Compatibility](../plugin-system/index.md#marketplace-compatibility) owns.
- Selecting a target MUST first parse the tip's manifest as JSON, read `version`, `tx` and `versions` from it, and MUST decide from them whether the tip is compatible. A tip that is not compatible MUST be judged on nothing else: what the rest of its manifest declares, such as a capability the running `tx` does not know, is written for the `tx` releases the tip supports. When the tip is compatible, the target MUST be the tip, exactly as it is for a marketplace that declares nothing.
- When the tip is not compatible, the target MUST be the candidate's commit. Only the tip's history MUST be consulted: the history any other commit carries, the installed commit's included, plays no part, so a publisher corrects or withdraws an entry by changing the default branch.
- An element whose `version` carries a pre-release component MUST NOT be a candidate. A pre-release is the version its publisher has not offered yet, exactly as [Marketplace Versions and Pins](#marketplace-versions-and-pins) treats one, and a user who wants one pins it.
- When the candidate's commit is not present in the checkout after the fetch, selection MUST fetch that commit by its object name from the recorded remote, under the non-interactive terms every fetch runs under. A commit the remote does not serve MUST make the candidate unusable.
- The candidate commit's own manifest is the authority on what that commit supports; the history element is a claim about it. When the commit's own manifest is not compatible, cannot be read, or is invalid, the candidate MUST be unusable, and every report of it MUST name the candidate's version, the range its history element declares, and the range the commit's manifest declares or why that manifest could not be read.
- An unusable candidate MUST NOT be replaced by a lower element of the history. Selection then has no usable target, and everything below that applies when no candidate exists applies to it.
- Selection MUST NOT record a pin, or anything else. A marketplace installed or held at a version from its history stays unpinned and is selected afresh on every update, so it returns to the tip once the running `tx` supports the tip.
- When the tip's manifest cannot be read, is not a JSON object the running `tx` can parse, or is invalid in `version`, `tx` or `versions`, the target MUST be the tip, exactly as it is for a marketplace that declares nothing. Selection MUST add no report of its own about the manifest of a tip that is the target, whatever is wrong with it. When the tip is not the installed commit, such a manifest's failure is reported where an invalid target's failure is already reported: by validation when the marketplace is added, or when the update is applied, with the checkout left where it was. When the installed commit already is the tip, there is nothing to apply, so it MUST NOT be revalidated, as [Marketplace Updates](#marketplace-updates) requires when there is nothing to move to; its failure is the diagnostic that commit already produces whenever one of its plugins is asked for, and is not repeated by the update.
- Whatever selected it, a commit MUST pass the full validation of a marketplace being added before it is installed or moved to. Reading three fields of the tip first decides only which commit that is.
- `marketplace add` with a Git source carrying no ref MUST select a target before validating and publishing, and MUST validate and publish the target rather than the tip.
- When the target `marketplace add` installs is not the tip, it MUST report on standard output the version it installed and that the tip requires a `tx` range the running version does not satisfy, naming that range.
- When selection has no usable target, `marketplace add` MUST fail and publish nothing. The failure MUST name the running `tx` version and the range the tip declares, MUST state why the candidate was unusable when there was one, and MUST name the `<source>@<ref>` suffix as the way to install a specific version anyway.
- `marketplace add` with a ref, and with a local source, MUST NOT select. When the commit or directory it installs is not compatible, adding MUST still succeed and MUST warn on standard error that the marketplace's plugins will be refused under the running `tx`, naming the range it declares and the running version. The user named that version or that directory, and the override [Plugin System: Marketplace Compatibility](../plugin-system/index.md#marketplace-compatibility) provides is how they run it.
- `marketplace pin` MUST warn the same way when the commit its ref resolves to is not compatible, and MUST record the pin regardless. When the manifest at that commit cannot be read, pinning MUST NOT warn; the manifest is validated when the update applies the pin.
- Gathering an unpinned marketplace MUST select its target by the rules above, and applying MUST select again rather than trust what gathering reported, exactly as applying re-reads everything else.
- When the target was selected from the history and the installed commit is not an ancestor of it, applying MUST move the checkout to the target only when the installed commit is not compatible. That is the case moving backwards exists for: the running `tx` refuses the installed commit, and the target is the newest version it does not refuse.
- Whether the installed commit is compatible MUST be decided by the manifest it carries. A manifest that cannot be read or is invalid MUST count as not compatible, because that commit does not load either.
- When the target was selected from the history, the installed commit is compatible, and it is not an ancestor of the target, the checkout MUST stay where it is and the marketplace MUST be reported as held. Moving would trade a commit that works for an older one. This MUST NOT be reported as blocked or as a rewritten upstream, because nothing is wrong with the remote.
- A marketplace whose tip is not compatible and whose checkout stays where it is — because the target is the installed commit, by the rule above, or because selection has no usable target while the installed commit is compatible — is **held**. A held marketplace MUST be reported with nothing available and with detail of the form `held at <installed>: <tip> requires tx <range>`. Being held is not a failure.
- A marketplace whose target was selected from the history and is applicable MUST report the target's version label as available, with detail of the form `<tip> requires tx <range>; <target> is the newest version supporting tx <running>`.
- When selection has no usable target, a marketplace whose installed commit is compatible MUST be reported as held, with the reason the candidate was unusable when there was one. A marketplace whose installed commit is not compatible MUST instead be reported as a failed item naming the running `tx` version, the range the tip declares, and the remedies: a newer `tx`, `tx marketplace pin <name> <ref>`, and the override. A newer `tx` or a pin resolves the failure; the override lets the installed commit load only when its manifest is otherwise valid, because it does not bypass validation. The two outcomes differ because a held marketplace runs and waits harmlessly for a newer `tx`, while a failed one is refused whenever one of its plugins is asked for until the user resolves it, which is why [The Update Command](#the-update-command) makes it exit non-zero.
- Gathering a pinned marketplace whose pin resolves to a commit that is not compatible MUST add that to the pin's detail, naming the range the commit declares and the running version, and MUST NOT otherwise change what is reported or applied.
- `marketplace list` MUST report, after each marketplace's source, the `version` its manifest declares, or a fixed non-empty placeholder when it declares none or its manifest cannot be read, so that column is never blank. The three columns [Marketplace Versions and Pins](#marketplace-versions-and-pins) requires keep their order and content. Listing stays offline.

#### Scenario: Adding installs the newest compatible version

- **GIVEN** the running `tx` is `3.2.0`, and the remote's default branch carries a manifest declaring `"version": "2.0.0"`, `"tx": "^4.0.0"`, and a `versions` history in which `1.5.0` at commit A declares `">=3.1.0 <4.0.0"` and `1.4.0` at commit B declares `">=3.0.0 <4.0.0"`
- **WHEN** the user runs `tx marketplace add example/tools`
- **THEN** `tools` is installed at commit A, no pin is recorded, and standard output reports that `1.5.0` was installed because `2.0.0` requires `tx` `^4.0.0`

#### Scenario: Nothing compatible publishes nothing

- **GIVEN** the running `tx` is `3.2.0`, and the remote's default branch declares `"tx": "^4.0.0"` with no history element `3.2.0` satisfies
- **WHEN** the user runs `tx marketplace add example/tools`
- **THEN** the addition fails naming `3.2.0`, `^4.0.0`, and the `@<ref>` suffix, and no marketplace is published

#### Scenario: A tip outside its range declares an unknown capability

- **GIVEN** the running `tx` is `3.2.0`, and a remote default branch declaring `"version": "2.0.0"`, `"tx": "^4.0.0"`, a plugin with a capability `3.2.0` does not know, and a history whose candidate is `1.5.0` at commit A
- **WHEN** the user runs `tx marketplace add example/tools`, or `tx update` with `tools` installed at an ancestor of commit A
- **THEN** commit A is validated in full and installed, `2.0.0` and `^4.0.0` are named as the reason, and the unknown capability is not reported

#### Scenario: A tip inside its range declares an unknown capability

- **GIVEN** the running `tx` is `3.2.0`, and a remote default branch whose manifest declares `"tx": ">=3.0.0"` or no `tx`, a plugin with a capability `3.2.0` does not know, and a history naming a release that supports `3.2.0`
- **WHEN** the user runs `tx marketplace add example/tools`, or `tx update` with `tools` installed at an earlier commit
- **THEN** the command fails naming the capability, nothing from the history is selected, and nothing is published or moved

#### Scenario: A compatible installation is held

- **GIVEN** the running `tx` is `3.2.0`, an unpinned `tools` installed at a commit declaring `">=3.1.0 <4.0.0"`, and a remote default branch that advanced to a commit declaring `"version": "2.0.0"` and `"tx": "^4.0.0"` whose history's candidate is the installed commit or one of its ancestors
- **WHEN** the user runs `tx update`
- **THEN** `tools` is reported as held with nothing available and detail naming `2.0.0` and `^4.0.0`, the checkout does not move, and the command exits zero

#### Scenario: A refused installation moves back to the last working version

- **GIVEN** the running `tx` is `3.2.0`, an unpinned `tools` installed at a commit declaring `"tx": "^4.0.0"`, and a candidate `1.5.0` whose commit is not a descendant of the installed one
- **WHEN** the user runs `tx update`
- **THEN** the candidate's commit is validated as any update's target is, the checkout moves to it, the item reports the candidate's label with detail naming `^4.0.0` and `1.5.0`, and its plugins run when next asked for

#### Scenario: A dry run reports the selection without moving

- **GIVEN** the installation from the previous scenario
- **WHEN** the user runs `tx update --dry-run`
- **THEN** the same target and detail are reported, the checkout and working tree are unchanged, and the command exits zero

#### Scenario: A newer tx returns to the tip

- **GIVEN** an unpinned `tools` installed at its `1.5.0` commit because its tip requires `tx` `^4.0.0`
- **WHEN** the user runs `tx update` under `tx` `4.0.0`
- **THEN** the tip is the target and the checkout moves forward to it

#### Scenario: A history claim the commit contradicts is not installed

- **GIVEN** the running `tx` is `3.2.0`, a tip whose history claims `1.5.0` at commit A supports `">=3.1.0 <4.0.0"` while commit A's own manifest declares `"^4.0.0"`, and a compatible `1.4.0` at commit B
- **WHEN** the user runs `tx marketplace add example/tools`
- **THEN** the addition fails naming `1.5.0`, `">=3.1.0 <4.0.0"`, and `"^4.0.0"`, and commit B is not installed in its place

#### Scenario: A pin is never re-selected

- **GIVEN** the running `tx` is `3.2.0` and `tools` pinned to `v1.6.0`, whose manifest declares `"tx": "^4.0.0"`
- **WHEN** the user runs `tx update`
- **THEN** the target is what the pin resolves to, nothing from the history is selected, and the pin's detail names `^4.0.0` and `3.2.0`

#### Scenario: Listing shows the declared version

- **GIVEN** one installed marketplace whose manifest declares `"version": "1.5.0"` and another that declares no `version`
- **WHEN** the user runs `tx marketplace list`
- **THEN** each line carries the name, version label, and source in their existing order, followed by `1.5.0` for the marketplace that declares it and the placeholder for the one that does not, and no remote is contacted

### Executable Updates

The running `tx` executable is one update item, gathered and applied after every marketplace in scope. A *release build* is an executable produced by the release process [Architecture: Continuous Integration](../architecture/index.md#continuous-integration) defines; an executable built any other way is a *development build*.

- The item MUST be named `tx` and its current version MUST be the version the running executable reports.
- The published version MUST be determined from the project's own release publication, whose version is identical to the published package's by [Architecture: Platforms and Distribution](../architecture/index.md#platforms-and-distribution). One source of truth serves every installation shape.
- The published version MUST be compared to the running version as a semantic version. An equal or older published version MUST report nothing to apply, so a locally built executable ahead of the last release is never downgraded.
- An available version MUST be reported only when the published version is strictly newer *and* updating this executable is possible in principle. Exactly two conditions decide that, and both are properties of the running program rather than of its surroundings: it is a release build, and its platform is one the release publishes an executable for — `linux-x64` or `linux-arm64`. Where either fails, the newer release MUST be reported as detail with no available version, so the user learns it exists and nothing is attempted that would only be refused.
- Everything else that can prevent an update — an unwritable location, a manager that cannot be interrogated, a checksum that does not match — MUST be an apply-time failure rather than a reason to withhold the available version. Those conditions can change between gathering and applying, and each is something the user can act on, so reporting them as failures is what makes the command exit non-zero while something is outstanding.
- A published-release lookup MUST send an authentication token when the environment supplies `GH_TOKEN` or `GITHUB_TOKEN`, preferring the first of those two that is non-empty, and MUST work without either. It MUST NOT read any other variable: a token is sent to the release host, and a credential the user configured for something else — a package registry, another forge — is not one they offered to this request. The token exists to raise a rate limit, not to reach anything private, and MUST be sent with the release lookup only: never with the download of a checksum file or an executable. It MUST be sent only to the project's own release host, and the lookup that carries it MUST NOT follow a redirect, so the token never reaches an address the user did not offer it to.
- A release build MUST retrieve the release lookup, the checksum file, and the executable over HTTPS only, and MUST refuse a redirect to any other scheme. The checksum is published beside the executable, so a channel that could swap one could swap both, and only the transport keeps them from being swapped together.
- `tx` MUST NOT apply anything when the running program is a development build. A development build is its builder's own work, and replacing it would overwrite that with something they did not ask for. This MUST be reported as nothing to apply rather than as a failure.
- `tx` MUST NOT apply anything when the running platform has no published executable for it, reporting the platform and the platforms that are published.
- When the executable is installed by a version manager `tx` recognizes, applying MUST delegate to that manager's own upgrade command rather than replacing the file. Replacing a file inside a manager's store leaves the manager recording a version that is not what is on disk, and its next install silently reverts the update.
- The recognized managers MUST be exactly those the project documents as installation paths — mise and npm — and MUST be recognized from the executable's own resolved location. A location no recognized manager owns MUST be treated as unmanaged, which is the only honest reading of it: `tx` cannot refuse on behalf of a manager it cannot name, and the replacement path below already reports an unwritable location rather than forcing one.
- Delegation MUST ask the manager which tool owns that location rather than reconstructing the tool's name from the path, and MUST report the manager's command, its output, and its outcome. A recognized manager that cannot be interrogated MUST be reported as a failure; `tx` MUST NOT then fall back to replacing a file inside that manager's store.
- A delegated upgrade MUST run in an environment that does not defer the release `tx update` has already offered. Where a recognized manager withholds a published release until it reaches a minimum age, that policy MUST be overridden for this one delegated command, because `tx update` is an explicit request to update this one tool now and a policy `tx` cannot see would otherwise let the command name an available version and then decline to install it. The override MUST apply to that single command and nothing else: it MUST NOT modify the user's configuration, and MUST NOT reach any other tool, any other invocation of the manager, or any other update item.
- A delegated upgrade MUST be reported as applied only when the manager afterwards reports, for the tool it upgraded, a version newer than the running one that it was not already reporting before the upgrade. A manager may list every version it has installed, so a newer one that was there all along is not evidence that this upgrade installed anything. Where a manager reports several versions, the newest that can be ordered at all decides, independently of the order they were listed in: a manager that names versions it does not order — an install tracking a branch — MUST NOT be able to hide the ones it does. A manager that exits successfully without installing anything newer — because it withheld the release, because the user pinned the tool, or because what it publishes is not yet what was offered — MUST be reported as nothing applied, carrying the manager's output and the version still installed as detail. A manager whose installations cannot be read afterwards MUST be reported the same way: an upgrade whose effect was not observed MUST NOT be reported as success.
- When no version manager owns the executable, applying MUST first obtain the release's `SHA256SUMS` and require it to list the executable for the running platform, then download that executable — `tx-linux-x64` or `tx-linux-arm64`, the asset names [Architecture: Platforms and Distribution](../architecture/index.md#platforms-and-distribution) publishes — compare its checksum with the listed one, and refuse on any mismatch. The web bundle the same release publishes is not an update item and MUST NOT be downloaded.
- A verified download MUST be checked by running it and requiring it to report the version that was published, before it replaces anything.
- Replacement MUST be atomic and MUST leave the installed executable untouched on every failure: the downloaded executable is staged beside the target, made executable, verified, and then moved onto the target in one step. A partially written file MUST NOT be reachable under the installed name at any point.
- A failure to write the downloaded executable MUST be reported as a failed write, with the system's reason, and MUST NOT be reported as a failed download.
- Every temporary file the update creates MUST be removed on every exit path, and a removal the filesystem refuses MUST NOT replace the failure that preceded it.
- When the executable's location is not writable and no version manager owns it, applying MUST report that, naming the path. `tx` MUST NOT attempt to acquire privileges.
- After a successful update, `tx` MUST report the version now installed, observed rather than assumed. A version that was not observed MUST NOT be named, whether the update replaced the file itself or was delegated to a manager.

#### Scenario: Direct replacement

- **GIVEN** a release build of `tx` at a writable path no version manager owns, and a newer published release
- **WHEN** the user runs `tx update`
- **THEN** the published executable is downloaded, its checksum verified, its version confirmed by running it, moved onto the installed path in one step, and the new version reported

#### Scenario: Managed installation delegates

- **GIVEN** `tx` was installed by a version manager and a newer release exists
- **WHEN** the user runs `tx update`
- **THEN** the manager's own upgrade command runs for the tool that owns that path, its output is reported, and no file inside the manager's store is replaced by `tx`

#### Scenario: A young release is not withheld from the delegated upgrade

- **GIVEN** `tx` was installed by a manager configured to withhold a release until it reaches a minimum age, and the release `tx update` offers is younger than that
- **WHEN** the user runs `tx update`
- **THEN** the delegated upgrade installs the offered release, the user's configuration is unchanged, and every other tool that manager installed keeps the policy

#### Scenario: A delegated upgrade that changed nothing is not reported as applied

- **GIVEN** `tx` was installed by a version manager whose upgrade command exits successfully while leaving the installed version where it was
- **WHEN** the user runs `tx update`
- **THEN** the item is reported as nothing applied, with the manager's output and the version still installed as detail, and no version is named that was not observed

#### Scenario: Checksum mismatch aborts

- **GIVEN** the downloaded executable does not match its published checksum
- **WHEN** `tx update` applies the executable item
- **THEN** nothing is replaced, no temporary file remains, the failure is reported, and the command exits non-zero

#### Scenario: A development build is not updated

- **GIVEN** `tx` is a development build rather than a release build
- **WHEN** the user runs `tx update`
- **THEN** the executable item reports nothing to apply, the running executable is untouched, and marketplace items still update

#### Scenario: Unwritable location is reported

- **GIVEN** a release build of `tx` at a path the user cannot write and no version manager owns
- **WHEN** the user runs `tx update`
- **THEN** the failure names the path, no privilege escalation is attempted, and the command exits non-zero

## Design

### One Driver, Host-Owned Items

Updating is one loop over items: ask what each has, print that, and — unless the run is a dry run — apply the items in scope. The loop holds no knowledge of what an item is. Everything specific to a kind of item lives in that kind's rules: a marketplace's version is a commit that only its own history orders, and the executable's is a semantic version.

That is why a version is an opaque label to the loop. It never compares two labels; it asks each item whether it has anything to apply. Keeping the comparison with the kind of item keeps the loop honest, and keeps the report the same shape for a commit hash, a tag, a pin, and a release number.

The loop also gives every item the same three outcomes and the same isolation. A marketplace that is blocked, one that fails validation, and an executable whose location is not writable are each reported against themselves, each make the command exit non-zero, and none of them stops the others.

### Why Update Items Are the Host's

`tx update` has to work precisely when a marketplace's plugins cannot be loaded: updating is how a user gets off a commit that is invalid, incompatible, or withheld. It therefore reports from what is in storage and runs no plugin code. A plugin is isolated, installs nothing outside its own storage, and is not loaded unless it is asked for, so a marketplace item already covers everything of a plugin's that can go out of date. An item that ran plugin code would need a capability, an approval, and a time bound of its own. `tx` 3.0.0 has exactly two kinds of item, both owned by the host; whether a plugin should be able to contribute one is an open question.

### Ordering

Marketplaces update first, in name order, and the executable last. A failure replacing the executable then leaves every marketplace already updated, and a self-update that goes wrong cannot strand them half-way. Replacing the executable does not disturb the running process, which keeps executing the file it started from, so nothing would be affected whichever came first; the executable is last because it is the one item whose failure the rest should least depend on.

The cost of that order is stated in [Constraints](#constraints): marketplaces are selected for the `tx` that is running, not for the one about to be installed.

### Compatibility Is Declared at the Tip

A marketplace's default branch is the one thing every installation of it already reads, so the release history lives there, in the manifest, rather than in tags or in a separate index. One manifest read answers "what may this `tx` install" for every installation, the publisher corrects a mistaken entry by committing to the branch they already publish from, and a history element names a commit rather than a tag because a commit is the one Git name its publisher cannot move.

The tip's range is read before the rest of its manifest because a release that needs a newer `tx` is the one most likely to declare what an older `tx` does not know. Judging the whole manifest first would turn the case the history exists for into a failure.

The history is an index, not the authority. Each released commit still carries its own manifest, and the commit's own `tx` range decides whether that commit is compatible; an element that disagrees with it is reported rather than trusted, and selection never reaches past it to an older release the user did not ask for. A user who wants a particular version names it with a pin, which selection never touches.

Moving an unpinned marketplace backwards is allowed for exactly one reason: the running `tx` refuses the commit it is on. A marketplace on a commit that works stays there, held, until the running `tx` supports something newer — the forward-only rule in [Marketplace Updates](#marketplace-updates) protects that commit.

## Constraints

- Automatic checking is prohibited by [Never Automatic](#never-automatic), which owns the rule. It is not a feature left out, and adding one would require changing that requirement rather than writing code against it. A plugin approved for `marketplaces` chooses when it asks for an update, which the host cannot tell from the user asking; approving it is trusting it with that.
- Rollback of a marketplace update is out of scope. An earlier commit that is still kept can be read, not run. A user reaches an older version by pinning to it; the only older version `tx` selects on its own is the one [Compatible Marketplace Versions](#compatible-marketplace-versions) selects when the running `tx` refuses the installed commit.
- `tx update` gathers every item in scope before applying any, and selects marketplace targets against the running `tx`. A run that also replaces the executable therefore selects marketplaces for the `tx` it started as, and the next run selects them for the `tx` it installed. This is tracked in [Open Questions](#open-questions) rather than solved.
- Signing and provenance verification are out of scope for marketplaces. The executable's published checksum is an integrity check on a download, not a signature.
- Updating one plugin inside a marketplace independently of the rest is out of scope. A marketplace is one Git checkout and moves as one.
- The published executable exists for the platforms [Architecture: Platforms and Distribution](../architecture/index.md#platforms-and-distribution) names, and self-update reaches no further than those.
- `tx update` is a desktop command. `tx` has no update screen of its own in 3.0.0, and the web target has no updates at all.
- Updating never approves a capability or a provider. A plugin an update leaves unapproved stays withheld until the user approves it.

## Open Questions

- Should `tx update` offer machine-readable output? Line-oriented output greps well enough for now, and a format is worth defining once something is consuming it.
- Should an item be able to report progress while it is applied, rather than only a result? Nothing here needs it yet; a large fetch may change that.
- Should a plugin be able to contribute update items? It would need a way for an isolated plugin to describe and apply an update without `tx update` loading plugins that may be broken, and a place in the fixed order.
- Should a marketplace pinned to a tag be able to follow tags matching a range, rather than an exact ref? That is a dependency-resolution feature and wants a version policy; [Compatible Marketplace Versions](#compatible-marketplace-versions) gives the manifest a release history, but selects from it only by `tx` compatibility.
- Should a run of `tx update` that replaces the executable select marketplaces for the `tx` it is installing rather than the one running? It would let one run finish what currently takes two, at the cost of marketplace selection depending on an executable update that the fixed order deliberately places last. It matters most where a release breaks the plugin API: the run that installs it selects marketplaces for the `tx` it started as, and they are refused under the new one until the next `tx update` selects for it.
- Should `marketplace add <source>@<version>` resolve a version through the manifest's history when the remote publishes no tag for it? It would let a publisher who does not tag releases still be pinned by version, and it would make one suffix mean two lookups.
- Should `tx update` be able to update a marketplace that is blocked by local modifications, given an explicit flag? The remedy today is to resolve them in the checkout, which is what a user editing an installed clone should be doing anyway.
- Should `tx update` be able to approve a widened declaration in the same run, when it is run on a terminal or given an explicit option, instead of leaving the plugin withheld until `tx marketplace approve`?
- Should the application offer an update screen, so a user who never opens a terminal can update? It would have to satisfy [Never Automatic](#never-automatic): nothing gathered until the user asks.

## References

- [Architecture](../architecture/)
- [Plugin System](../plugin-system/)
- [Config](../config/)
- [Change 0058: Add Updates](../../changes/0058-add-updates.md)
- [Change 0085: Let Plugins Accept HTTP Requests](../../changes/0085-let-plugins-accept-http-requests.md)
- [Change 0087: Read Installed Marketplaces](../../changes/0087-read-installed-marketplaces.md)
- [Change 0089: Update a Marketplace From a Plugin](../../changes/0089-update-a-marketplace-from-a-plugin.md)
- [Change 0101: Select Past Unknown Capabilities](../../changes/0101-select-past-unknown-capabilities.md)
- [Change 0111: Limit an Update to the Named Items](../../changes/0111-limit-an-update-to-the-named-items.md)
- [Git fast-forward merges](https://git-scm.com/docs/git-merge#_fast_forward_merge)
- [GitHub Releases API](https://docs.github.com/en/rest/releases/releases)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0058-add-updates](../../changes/0058-add-updates.md) |
| 2026-12-13 | A directory named like a versioned source requires `--name`; release retrieval is HTTPS-only and the token never follows a redirect | [0058-add-updates](../../changes/0058-add-updates.md) |
| 2026-12-24 | The report of plugins an update withholds covers everything approval does, addresses a plugin listens on included | [0085-let-plugins-accept-http-requests](../../changes/0085-let-plugins-accept-http-requests.md) |
| 2026-12-24 | A commit an update moved a marketplace from stays readable for 7 days and until the next update after that; an update validates its target before the checkout moves, and moves nothing when validation fails | [0087-read-installed-marketplaces](../../changes/0087-read-installed-marketplaces.md) |
| 2026-12-24 | A plugin approved for `marketplaces` may ask for one marketplace to be updated, by the same rules as `tx update` and touching nothing else; `tx` still checks for nothing itself; one update of a marketplace is applied at a time, and none reaches a submodule | [0089-update-a-marketplace-from-a-plugin](../../changes/0089-update-a-marketplace-from-a-plugin.md) |
| 2026-12-25 | Selection reads `version`, `tx` and `versions` of the tip first, and judges a tip whose range leaves the running `tx` out on nothing else | [0101-select-past-unknown-capabilities](../../changes/0101-select-past-unknown-capabilities.md) |
| 2026-12-26 | The report of what an update withholds says when only a plugin's browser module is | [0104-let-a-face-declare-its-own-uses](../../changes/0104-let-a-face-declare-its-own-uses.md) |
| 2026-12-26 | With names given, only the items they select are gathered: the published version is looked up only when `tx` is one of the names, and no other marketplace is fetched; where the marketplaces cannot be read, that is the error and no name is reported as carried by nothing | [0111-limit-an-update-to-the-named-items](../../changes/0111-limit-an-update-to-the-named-items.md) |
