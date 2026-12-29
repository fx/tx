# Plugins

This guide is for people who install plugins into `tx` 3 and for people who write them. Coming from `tx` 2? Read [Migrating from tx 2](#migrating-from-tx-2) first: no plugin written for `tx` 2 runs under `tx` 3. Writing a plugin, or having an agent write one? [Develop a plugin](#develop-a-plugin) shows how to run, reload, read and measure it, with or without a window.

A plugin is TypeScript that `tx` loads, strips of its types, and runs in an isolate of its own. It describes a screen as plain data, offers a headless command, provides functions for other plugins, or any mix of the three, all through one global object, `tx`. The code `tx` runs starts with no access to anything outside itself: no files, no network, no processes, no environment. It has no timer globals; it waits with [`tx.sleep`](#waiting). It reaches the clipboard, your browser, stored values, an HTTP origin, a local program, the list of installed plugins, or another plugin only when its marketplace's manifest declares that and you have approved it.

Plugins come in marketplaces: Git repositories or local directories that carry a `.tx/config.json` manifest. The same plugin runs in the desktop window, as a command in your shell, and in a browser. A plugin may also, or only, carry a [browser module](#browser-modules) for web pages, which `tx` never runs and [`tx web`](#web-faces) serves.

The specs are normative where this guide is not precise enough: [Plugin System](../specs/plugin-system/), [UI](../specs/ui/), [Dialogs](../specs/dialogs/), [Grid](../specs/grid/), [Theming](../specs/theming/), [Config](../specs/config/), [Updates](../specs/updates/) and [Architecture](../specs/architecture/).

## Install and manage marketplaces

```sh
tx marketplace add owner/repository
tx marketplace add https://example.com/tools.git --name tools
tx marketplace add owner/repository@1.4.0
tx marketplace add ./my-plugins
tx marketplace list
tx marketplace approve tools
tx marketplace pin tools v1.5.0
tx marketplace unpin tools
tx marketplace install
tx marketplace export ./site/marketplaces
tx marketplace remove tools
```

The full set of commands and options:

| Command | What it does |
|---|---|
| `add <source>[@<ref>] [--name <name>] [--full] [--approve]` | Install a marketplace from a Git source or a local directory. |
| `list` | List installed marketplaces and their plugins. |
| `remove <name>` | Remove an installed marketplace. |
| `pin <name> <ref>` | Update a marketplace to a tag, branch or commit from now on. |
| `unpin <name>` | Update a marketplace to its remote's default branch again. |
| `install [--approve]` | Install every configured marketplace that is not installed. |
| `approve <name> [--approve]` | Approve what a marketplace's plugins declare. |
| `export <directory> [<name>...] [--full]` | Write installed marketplaces for a [web deployment](#web-deployments). |

None of these opens a window or needs a display, and none of them runs plugin code.

### The standard marketplace

`tx` comes with no plugins. Its own repository, `fx/tx`, is a marketplace of plugins for everyday use, and one command adds it:

```sh
tx marketplace add fx/tx
```

It holds `launcher`, which claims the [home screen](#the-home-screen): `tx` alone then opens on a list of your other plugins that declare an `entry`, with their descriptions. Type to narrow the list by name or description, move with Up and Down, press Enter to open the chosen plugin, and F9 to come back. Escape clears what you typed. A plugin that offers only a command, as `web` and `notes` do, is listed too, and opens as a diagnostic saying so.

It also holds `web`, whose command `tx web` serves plugins' [faces](#web-faces) as web pages. The launcher has a face too: open the address `tx web` prints, and it lists your other plugins that have a face. Type to narrow, move with Up and Down, and press Enter or click to open one.

The third plugin, `notes`, is an example for authors: `tx notes serve` keeps a list of notes while it runs, and its face shows the list and adds to it. [A complete example](#a-complete-example) walks through it.

`tx` never adds this marketplace by itself, and treats it like any other: you approve what its plugins declare, `tx update` moves it forward, and `tx marketplace remove tx` removes it. A new installation needs `tx` 3.5.0 or later. `tx` 3.4 keeps the version it has, with the launcher alone: `tx update` then reports that `tx` does not know a capability, and updates `tx` itself. Run it once more to update the marketplace.

An update that widens what a plugin declares withholds that plugin until you approve it again. One such update adds [requests and credentials](#credentials) to `web`: after it, `tx web` does not start, and so serves no pages, until you approve. One already running goes on as the earlier version until you stop it. The same goes for a marketplace added before it had `web` at all:

```sh
tx update
tx marketplace approve tx
```

An update can also bring a new plugin, as one does with `notes`. A new plugin is withheld until you approve it, and the others go on. It can also take a name from a plugin of yours: when two marketplaces offer a plugin of the same name, the one whose marketplace name sorts first has it. If you have a plugin called `notes` in a marketplace whose name sorts after `tx`, `tx notes` and `/notes` no longer reach it. Rename yours, or install its marketplace under a name that sorts first.

### Sources

`add` accepts any Git clone source. A bare `owner/repository` expands to its GitHub HTTPS clone URL. An HTTP(S) source is tried over HTTP(S) first; if that clone fails for any reason, `tx` clones once more from the SSH source derived from it, `git@host:path`, under the same name, so a private repository installs from the shorthand with the SSH key you already have. The derived source never carries the HTTP(S) user, password or port; if you need another SSH login or port, give that SSH source yourself. Clones and fetches do not stop on a prompt: Git's terminal prompt is off, SSH runs in batch mode unless you have configured an SSH command of your own (which is used as it stands), and your credential helpers stay in effect. When both attempts fail, the message names both sources and carries both failures with credentials removed.

A source that names an existing directory is a **local source**. `tx` records a live reference to the directory's real path instead of copying it, so every later run reads what is on disk now: edit a plugin and run it again, or press F8 in the application, without committing or reinstalling. Where `owner/repository` also names a directory, the directory wins; the remote stays reachable by its full URL. A `file://` URL is still a Git source. `tx` never writes into a referenced directory, and `remove` removes only the reference.

The local name is `--name` when you give one, otherwise the last component of the source: with a `.git` suffix removed for a Git source, exactly as on disk for a local one. A name begins with an ASCII letter or digit and continues with ASCII letters, digits, `.`, `_` or `-`. A name that is already installed is refused.

By default a Git source is retrieved partially: only the manifest and the directories its plugins' files live in are checked out: each entry and each file of a [browser module](#browser-modules). If a plugin imports modules or shows images outside those directories, add the marketplace with `--full` to check out the complete tree.

### What adding does

`add` validates the whole marketplace before publishing it under its name; a marketplace that fails validation publishes nothing. It then asks you to approve what its plugins declare, as [Capabilities and approval](#capabilities-and-approval) describes, reports any plugin whose name another marketplace already owns, and records the marketplace in the configured list below.

### Listing

`tx marketplace list` reads only what is installed and contacts nothing. Each marketplace is one line of its name, its version label, its source and the `version` its manifest declares (`<none>` when it declares none). The version label is the nearest tag or the commit for a clone, and `live` for a local reference. Each plugin follows on an indented line with its description and anything standing in its way: withheld until approved, unable to run because something it uses is missing, the same for its [browser module](#browser-modules) alone, hidden by another marketplace's plugin of the same name, or refused because the marketplace does not support this `tx`. The listing also says which plugin has the home screen, which claims lost to it, and which have no effect because the plugin declares no `entry`. A marketplace whose manifest has become invalid, or whose local directory has gone, stays listed as broken and can still be removed.

### Plugin names

A plugin's name is what you type after `tx`. When two installed marketplaces declare the same name, the plugin of the marketplace whose name sorts first (by code unit) owns it; the other is unreachable by that name, is left out of `tx --help` and of what a launcher lists, and is reported by `add` and `list`. The names `marketplace`, `update` and `drive` belong to `tx`.

### Removing

`remove` first moves the values the marketplace's plugins stored, `storage/<name>`, in one step into a new directory of their own under `removed/`; then it deletes the marketplace's approval records and the marketplace itself; and only then deletes the values it moved. A marketplace whose plugins stored nothing has no `storage/<name>`, and that step is skipped. If the values cannot be moved, nothing is removed and the command fails, naming the directory. If a later step fails, the values are moved back before the command fails, or, when they cannot be, the message names the directory under `removed/` that holds them. If the marketplace is gone but the values cannot be deleted, the removal has succeeded and a warning names the directory left behind; no plugin reads anything under `removed/`, and the next `remove` deletes it. Only what a completed removal left is deleted later: a directory named by a failed move back, or left by an interrupted removal, is kept until you move its values back into `storage/` or delete it; an empty directory there holds nothing and is deleted. It also reports plugins of other marketplaces that used something this one provided.

### The configured list

Every successful `add` records the marketplace in the `marketplace` property of `config.json` in the data directory, and every successful `remove` deletes its entry. A Git source is recorded without credentials and keeps its `@<ref>`; a local source is recorded as its resolved real path. You may also write the list by hand before installing anything:

```json
{
  "marketplace": [
    { "source": "owner/repository" },
    { "source": "https://example.com/tools.git@v1.4.0", "name": "tools" }
  ]
}
```

`tx marketplace install` installs every entry that is not installed yet, exactly as `add` would, and leaves installed ones alone. It refuses the whole list, installing nothing, when two entries resolve to the same name. One entry failing does not stop the rest; the command then exits `1`. It never runs on its own.

### The data directory

Everything `tx` keeps on the desktop lives in one directory: `$XDG_DATA_HOME/tx` when `XDG_DATA_HOME` is an absolute path, otherwise `~/.local/share/tx`.

```text
~/.local/share/tx/
  config.json              the configured marketplace list
  marketplaces/<name>      a Git checkout, or a link to a local directory
  approvals/<name>.json    what you approved for that marketplace's plugins
  storage/<name>/<plugin>  the values that plugin stored, one file per key
  removed/                 values of removed marketplaces, until they are deleted
```

A pin is kept in its checkout's Git configuration, so it goes with the marketplace. A commit that an update moved a checkout away from is kept in the checkout for 7 days, and then until the end of the next `tx update` of that marketplace. `tx --help` and `tx --version` create nothing.

### Versions and pins

`add` takes a version on a Git source, `<source>@<ref>`: a tag, branch or commit the remote publishes. The ref is resolved as a tag, then a branch, then a commit; a ref beginning with a digit is also tried with a `v` prefix, so `@1.4.0` finds `v1.4.0`. A ref that resolves nowhere installs nothing. The separator is the last `@` after the host part, so `git@github.com:owner/repository.git` and `https://user@example.com/owner/repository.git` are unpinned, and a ref may contain `/` (`owner/repository@release/1.4`). The version never becomes part of the name. A local source cannot carry one, since a reference is live.

```sh
tx marketplace add owner/repository@1.4.0
tx marketplace pin repository v1.5.0
tx marketplace unpin repository
```

`pin` records a ref the remote publishes, refusing one it does not and keeping the previous pin when it refuses; the checkout moves on the next `tx update`. A pin names a ref, not a commit: a pin to a branch follows the branch, and a pin to a tag follows the tag if its publisher moves it. `unpin` returns the marketplace to its remote's default branch. Pinning a local reference is refused.

### Compatibility with your tx

A marketplace may declare the range of `tx` versions it supports. When the running `tx` is outside that range, none of its plugins load, and asking for one reports, for example:

```text
tx: marketplace tools requires tx ^2.0.0, but this is tx 3.0.0; run `tx update` for a tx it supports, pin a compatible version with `tx marketplace pin tools <ref>`, or set TX_IGNORE_COMPATIBILITY=1 to load it anyway
```

Other marketplaces are unaffected, and the refused one stays listed, updatable and removable. A local reference's diagnostic offers only the override. When you add a Git source without a ref and its default branch requires a `tx` you are not running, `add` installs the newest release from the manifest's `versions` history that supports your `tx`, and says so; when none does, it installs nothing and tells you how to install a specific version with `@<ref>`. It makes that choice from `version`, `tx` and `versions` alone, so a capability your `tx` does not know does not stand in the way; the release it picks is validated in full. A source you name with `@<ref>`, a local source, and a `pin` are never second-guessed: they warn that the plugins will be refused, and succeed.

To load a refused marketplace anyway, set `TX_IGNORE_COMPATIBILITY` to exactly `1`. Each marketplace it loads this way prints one warning line on standard error. Any other value leaves refusal in effect. The override does not make an invalid manifest valid, does not change what `add` or `tx update` installs, and does not exist on the web.

## Update what is installed

```sh
tx update
tx update --dry-run
tx update tools
```

`tx update` gathers every installed marketplace, in name order, and then the `tx` executable, reports what each could move to, and applies what it can. `--dry-run` gathers and reports exactly the same and changes nothing installed. Names limit the run to the items you name: with names given, no other marketplace is fetched, and the latest `tx` release is looked up only when you name `tx`, so `tx update tools` works where the release host cannot be reached. `tx` also selects a marketplace of that name. A name that matches nothing is an error. Each item prints a line of its name, its current version label, and `-> <available>` or `(nothing available)`, followed by indented detail; applying then prints `<name>: <summary>` or `<name>: nothing applied`. Results go to standard output and failures to standard error, as `tx: <name>: <failure>`.

`tx update` exits `0` when nothing failed to gather, every name matched, and every item applied or had nothing to apply, and `1` otherwise; one failure never stops the other items. A dry run applies nothing: it exits `0` when nothing failed to gather and every name matched, whether or not something is out of date, and `1` otherwise. Installed marketplaces that cannot be read at all are a failure to gather whatever you name, `tx` included.

`tx` never checks for updates on its own. A plugin approved for [`marketplaces`](#capabilities-and-approval) may ask for one marketplace to be updated; otherwise no other invocation contacts a remote to learn what is available, prints a notice, or remembers that an update exists, and nothing turns such a check on.

### Marketplaces

A cloned marketplace is fetched from its recorded remote, and its target commit is validated as it was when added; only then does the checkout move to it. A commit that fails validation is reported as failed, and the checkout stays where it was. A local reference is reported as `live` and never touched.

- **Unpinned** marketplaces track the remote's default branch and only move forward. A checkout whose commit is not an ancestor of the target, as after a force push, is reported as blocked.
- **Pinned** marketplaces move to what their pin resolves to, in either direction. When the pin is a tag and the remote publishes a higher release tag, the detail says so without moving you.
- **Local edits** to tracked files block the update and are never discarded. Untracked files block only when the new commit tracks the same path.
- **One at a time.** While one `tx` updates a marketplace, another update or removal of it fails at once and says to run it again.
- **Interruption.** Once Git has begun to move the checkout, neither Ctrl+C nor the end of `tx` stops it. If Git itself is killed, the next update is blocked until you delete the `.git/index.lock` it left, as the message says.
- **Submodules** are neither fetched nor checked out; one you initialized stays where you left it.
- **Compatibility.** When the default branch requires a `tx` you are not running, the target is the newest release in its `versions` history that supports yours, even if the default branch declares a capability your `tx` does not know. A marketplace whose installed commit works and is an ancestor of that release's commit moves forward to it; one on any other commit that works is *held* there with nothing to apply (`held at 1.5.0: 2.0.0 requires tx ^4.0.0`). One whose installed commit your `tx` refuses moves back to that release, or fails with the remedies when there is none.
- **Approval.** An update whose new manifest declares more than you approved is still applied, but approves nothing: the detail names each plugin that is now withheld, or `the browser module of` a plugin when only that is, and `tx marketplace approve <name>`. A dry run reports the same, so you learn about wider access before taking it.

`tx update` runs no plugin code, so it works on a marketplace whose plugins cannot load, which is how you move off a broken or refused commit.

### tx itself

The executable is updated last, only when the project's latest release is strictly newer as a semantic version, and only for a release build on `linux-x64` or `linux-arm64`. A build from source reports the newer release and applies nothing. When mise or npm installed `tx`, its own upgrade command runs for the tool that owns the executable's path, and the update counts as applied only when the manager then reports a newer version. Otherwise `tx` downloads the release's `SHA256SUMS` and executable over HTTPS, checks the digest, runs the download to confirm its version, and moves it into place in one step; any failure leaves the installed executable untouched, and an unwritable location is reported, never escalated. Set `GH_TOKEN` or `GITHUB_TOKEN` to raise the rate limit on the release lookup; no token is needed, and the token is sent with that lookup only.

### Take part as a marketplace publisher

A marketplace takes part in updates by being a Git repository: every commit on its default branch is a version. Three optional top-level manifest fields let `tx` pick a commit that suits the running `tx`:

- `version` — the version of the marketplace this commit is, a semantic version without a `v` prefix. `tx marketplace list` shows it.
- `tx` — the range of `tx` versions this commit supports, in npm's `semver` range grammar (`^3.0.0`, `>=3.1.0 <4.0.0`, `3.x`, `1.2.0 - 1.9.0`, `||`). Leave it out, or write `*`, to support every version. An empty value is an error.
- `versions` — the release history: one element per release, with its `version`, the full lowercase object name of the commit that carried it as `ref` (40 hexadecimal characters, or 64 in a SHA-256 repository), and the `tx` range that release supports, which is required here.

```json
{
  "version": "2.0.0",
  "tx": "^4.0.0",
  "versions": [
    { "version": "1.4.0", "ref": "4f1c0b8e2d9a7c6b5e4d3c2b1a0f9e8d7c6b5a49", "tx": ">=3.0.0 <4.0.0" },
    { "version": "1.5.0", "ref": "9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b", "tx": ">=3.1.0 <4.0.0" }
  ],
  "plugins": [{ "name": "notes", "entry": "plugins/notes/index.ts" }]
}
```

A pre-release `tx` matches only a range that names a pre-release of the same version: `4.0.0-rc.1` satisfies `^4.0.0-rc.0` and not `^4.0.0`. Two elements of `versions` may not carry the same version, and a release carrying a pre-release is never selected; users who want one pin it.

Only the history on the default branch is read, and each release commit's own manifest has the last word: a release whose own `tx` range contradicts its history entry is reported, not installed, and `tx` does not fall back to an older one. Release like this:

1. Set `version` and `tx` in the release commit, and tag it if you publish tags.
2. In a later commit, since a commit cannot contain its own object name, add a `versions` element with that commit's full object name (`git rev-parse 'v1.5.0^{commit}'`) and the same range.
3. Before the default branch raises its `tx` range, make sure the last release supporting the previous range is in the history; that is what users of an older `tx` install instead.

A `tx` outside the default branch's range reads only `version`, `tx` and `versions` there, so a release may declare a capability an earlier `tx` does not know, as long as its range leaves that `tx` out. The file must still be valid JSON, without numbers or nesting too large for a parser, and those three fields must be valid. Releases of `tx` up to 3.5.0 check the whole manifest first and still fail on such a branch. A `tx` inside the range, or any `tx` when there is no range, checks everything.

Keep every release commit reachable from a branch or tag you publish, because `tx` fetches it by object name. Declaring a range at all is what lets a `tx` that cannot run your plugins refuse them with a clear diagnostic.

## Marketplace layout

A marketplace carries its manifest at `.tx/config.json`, relative to its root. Nothing else is read: in particular, the root `tx.marketplace.json` that `tx` 2 still accepted is not.

```json
{
  "version": "1.4.0",
  "tx": "^3.0.0",
  "plugins": [
    {
      "name": "github",
      "description": "GitHub client other plugins use",
      "entry": "plugins/github/index.ts",
      "provides": { "version": "1.2.0" },
      "capabilities": { "fetch": ["https://api.github.com"] }
    },
    {
      "name": "notes",
      "description": "Notes kept beside the code",
      "entry": "plugins/notes/index.ts",
      "home": true,
      "uses": { "github": "^1.0.0" },
      "capabilities": { "storage": true, "exec": ["git"] }
    }
  ]
}
```

The manifest is a JSON object with a non-empty `plugins` array, and may carry `version`, `tx` and `versions` as [above](#take-part-as-a-marketplace-publisher). Other top-level keys are ignored. Each element of `plugins` is an object with:

| Member | Required | Meaning |
|---|---|---|
| `name` | yes | The plugin's name: an ASCII letter or digit, then letters, digits, `.`, `_` or `-`. Unique in the manifest, and not `marketplace`, `update` or `drive`. |
| `entry` | unless `web` is there | Path of the entry module relative to the marketplace root. It must resolve, after symbolic links, to a regular file inside the marketplace. |
| `web` | unless `entry` is there | The plugin's [browser module](#browser-modules) for web pages. |
| `description` | no | One line, shown by `tx --help`, `tx marketplace list` and launchers. |
| `home` | no | `true` claims the [home screen](#the-home-screen). |
| `capabilities` | no | What the plugin may reach. See [Capabilities and approval](#capabilities-and-approval). |
| `provides` | no | `{ "version": "<semantic version>" }`: the plugin offers functions to other plugins. See [Provided capabilities](#provided-capabilities). |
| `uses` | no | A non-empty object mapping each plugin it calls to the range of that plugin's `provides` version it accepts. |
| `webUses` | no | The same for the plugins only its [browser module](#browser-modules) uses. Needs `web`. |

The order of `plugins` is the order plugins are listed in. A manifest that breaks a rule is rejected with a message naming the element and field, when the marketplace is added, when an update validates a new commit, and when one of its plugins is asked for. These are refused in particular:

- an element carrying a `package` member, with a diagnostic stating that the plugin targets an earlier major version of `tx` (`tx` 3 installs no dependencies and runs no install scripts);
- a capability `tx` does not know, so that a plugin written for a later `tx` never runs with less than it declared;
- a `fetch` that is neither `true` nor a non-empty array of origins, a `fetch` origin with anything after the host and port, a `listen` that is neither `true` nor a non-empty array of IP addresses each with a port from 1 to 65535, an `images` that is neither `true` nor a non-empty array of `https` origins with nothing after the host and port, an `exec` program name containing a path separator, a flag capability other than `true`;
- a `memory` that is not a whole number of MiB from 1 to 1,024, a `response` that is not a whole number of MiB from 1 to 256, and a `response` above a quarter of the plugin's memory, as in `plugins[0].capabilities.memory: must be a whole number of MiB from 1 to 1024`;
- a member of `provides` other than `version`, an empty `uses` or `webUses`, a plugin that uses itself, `webUses` without `web`, and a name in both `uses` and `webUses`;
- an element with neither `entry` nor `web`, a member of `web` `tx` does not know, and an empty `styles`.

`tx` writes nothing into a marketplace when it loads a plugin.

### Browser modules

A browser module is an ES module your plugin offers to web pages. [`tx web`](#web-faces) shows it as a page of its own when it exports a React component by default. Whatever serves a page reads it from the marketplace and decides whether to load it and what to give it; `tx` never loads, runs or type-checks it, and neither does the [web target](#web-deployments), which runs a plugin's `entry`. Declare it in `web`, beside `entry` or in place of it, as a path or as an object:

```json
{
  "name": "clock",
  "description": "A clock for web pages",
  "web": { "module": "clock/clock.ts", "styles": ["clock/clock.css"], "types": "clock/clock.d.ts" }
}
```

| Member | Required | Meaning |
|---|---|---|
| `module` | yes | Path of the module. `"web": "clock/clock.ts"` is short for an object with only this. |
| `styles` | no | A non-empty array of paths: the style sheets the page links before it uses the module. |
| `types` | no | Path of the TypeScript declarations of the module's exports. |
| `sandbox` | no | `true` asks whoever serves the page to keep the module apart from other plugins' modules. |

Each path obeys the rule for `entry`, and `tx` checks that the files are there when the marketplace is added and before an update is applied. It does nothing else with them.

A plugin with no `entry` is installed, listed, named and approved like any other, but there is nothing for `tx` to run: `tx clock` exits `1` with `tx: clock has no screen or command: it declares only a browser module`, opening it in the application shows the same, and its `home` claims nothing. Another plugin may still [use](#provided-capabilities) it.

Plugins that only the browser module uses go in `webUses`, beside `web`:

```json
{
  "name": "notes",
  "entry": "notes/index.ts",
  "web": "notes/face.tsx",
  "webUses": { "widgets": "^1.0.0" }
}
```

While `widgets` is missing, outside the range or not approved, the browser module of `notes` is held back and its command goes on. Had it been in `uses`, both would stop. `tx marketplace list` says when a browser module is held back, and why. What `uses` names counts for the browser module too, so a name goes in one of the two; use `uses` when the command or screen calls the plugin as well.

`webUses` needs a `tx` later than 3.7.0. An earlier one ignores it and goes on running the command from the same commit. The page [`tx web`](#serve-faces) has for the face there says that it needs a later `tx`. A `web` installed before it knew `webUses` ignores the key too: it serves the face with only what `uses` reaches, and says that an import is not offered where the face imports anything else. To keep the face as it was for those versions, raise the manifest's [`tx` range](#take-part-as-a-marketplace-publisher) and name the last commit without `webUses` in `versions`. Naming the plugin in `uses` as well is not a way around it: `tx` refuses that manifest.

A `tx` from before browser modules refuses a whole manifest that has a plugin with no `entry`, and ignores `web` beside one. Once you declare such a plugin, set the manifest's [`tx` range](#take-part-as-a-marketplace-publisher) to begin at the first version you know runs it, so that an older `tx` says what it needs instead.

## Write a plugin

The shortest way to start is a directory with a manifest and one file:

```text
my-plugins/
  .tx/config.json
  hello/index.ts
```

```json
{
  "tx": "^3.0.0",
  "plugins": [{ "name": "hello", "entry": "hello/index.ts", "description": "Says hello" }]
}
```

```ts
let presses = 0;

const view = (size: Size): Node => ({
  type: "box",
  title: "hello",
  children: [
    { type: "text", text: `Hello from tx ${tx.version}`, variable: "strong" },
    { type: "text", text: `Enter pressed ${presses} times` },
    { type: "text", text: `${size.columns}x${size.rows} cells`, variable: "muted" },
  ],
});

const key = (pressed: Key): void => {
  if (pressed.key === "enter") {
    presses += 1;
  }
};

tx.mount({ view, key });
```

Add the directory as a local marketplace and open the plugin:

```sh
tx marketplace add ./my-plugins
tx hello
```

Edit `index.ts`, press F8 in the window, and the edited plugin is on screen.

### Modules

A plugin's code is its entry module and the modules it imports. Write TypeScript or JavaScript in `.ts`, `.mts`, `.js` or `.mjs` files; `tx` removes the types and runs the result, with no build step, compiler or package manager on your machine. Types are not checked when a plugin loads ([type-check it yourself](#type-check-a-plugin)), but enums and other constructs with runtime meaning behave as TypeScript makes them. A syntax error stops the plugin and is reported with its file and position.

Import other modules by relative path, spelling the file's extension:

```ts
export const greeting = (name: string): string => `Hello, ${name}!`;
```

```ts
import { greeting } from "./greeting.ts";

tx.command((invocation: Invocation): number => {
  invocation.out(`${greeting(invocation.args[0] ?? "world")}\n`);
  return 0;
});
```

A relative import must stay inside the marketplace after symbolic links are resolved. A bare package name, a `node:` module, an absolute path or a URL is refused with a diagnostic naming the specifier; a specifier in the `@fx/tx` scope also says the plugin targets an earlier major version of `tx`. To use a library, vendor its source into your marketplace and import it by relative path; to use another plugin's behaviour, [use it as a provider](#provided-capabilities).

Beyond `tx`, a plugin sees only the ECMAScript standard library. There is no `console`, no `setTimeout` or other timer global — wait with [`tx.sleep`](#waiting) — no `fetch` global, no `process`, and no `Bun` or Node API. Show what a screen needs to say on the screen, and write a command's diagnostics with `invocation.err`.

### What a plugin offers

By the time its entry module has finished evaluating, a plugin must have called at least one of these, each at most once:

- `tx.mount(screen)` — a [screen](#screens) for the application.
- `tx.command(run)` — a [headless command](#commands) for `tx <plugin> [arguments]`.
- `tx.provide(functions)` — functions for [other plugins](#provided-capabilities).

A plugin that offers none of them fails with "the plugin offers nothing". Offering one twice is a failure too. It may also register a [stop handler](#stopping) with `tx.stopping(handler)`, under the same rules; a handler offers nothing by itself. `tx.version` is the running `tx` version, the same string `tx --version` prints.

`tx` loads a plugin only when it is asked for: named on the command line, opened in the application, named by a web address, or called by a plugin that uses it. There is one running instance of each plugin per running `tx`: its screen, its command and its provided functions share the module's state.

### Screens

```ts
interface Screen {
  view: (size: Size) => Node;
  key?: (key: Key) => void;
  event?: (event: NodeEvent) => void;
  open?: (args: readonly string[]) => void;
  paste?: (text: string) => void;
}
```

`view` returns a description of the whole screen for the space the plugin has, in cells. `tx` asks for a new description after the screen opens, after each key, paste or event, after an asynchronous result the plugin was waiting on arrives, after another plugin's call is delivered to it, when the space changes, and when an image arrives. You never ask for a redraw; you change your state and `tx` looks again. `tx` may also ask at other times and more than once for the same state, so `view` must not change anything.

`view` is not called once for each asynchronous result. When results are already waiting, `tx` delivers them before it asks for the next description. You can rely on this:

- `tx` asks at the latest 16 milliseconds after the first result not yet shown, plus the delivery under way and at most another 16 milliseconds of looking through what is waiting, unless input is found waiting, which goes first. A steady stream of results therefore still shows its progress. A result with nothing waiting behind it is shown at once.
- No result is dropped, and results keep their order.
- A key, paste or pointer event that `tx` finds waiting behind results is handled before the redraw those results ask for. It is judged against the description still on screen, except that a dialog one of those results has asked for is open at once and takes the input, and the redraw that answers it shows the results too. Input behind more messages than `tx` can look through in 16 milliseconds waits for one redraw first.
- A key pressed while one of your handlers or `view` is running still waits for it to finish, so keep both short.

If nothing you show has changed, return the object you returned the last time. When that object is frozen throughout, `tx` keeps the description it has instead of reading the object's members again, so a plugin that polls while idle costs almost nothing to redraw, however large its screen. Freeze it with a helper such as this one, which keeps the type of what it is given:

```ts
const frozen = <T>(value: T): T => {
  if (typeof value === "object" && value !== null) {
    for (const held of Object.values(value)) {
      frozen(held);
    }
    Object.freeze(value);
  }
  return value;
};

let count = 0;
let kept: Node | undefined;

tx.mount({
  view: () => {
    kept ??= frozen({ type: "text", text: `count ${count}` });
    return kept;
  },
  key: () => {
    count += 1;
    kept = undefined;
  },
});
```

You can rely on this, on the desktop and on the web:

- The object must be the very one `view` returned the last time. One that is equal but new is read in full.
- *Frozen throughout* means that the object and every object and array in it are frozen, and that every member and element is a value the object or array itself holds, so there is no getter, no setter and no hole. `Object.freeze` on the root alone is not enough.
- An object that is not frozen throughout is read again each time, even when it is the same one. A plugin that changes its tree in place and returns it again works as it always has. `tx` never freezes what you return.
- `view` is still called every time, with the space the plugin has. If your description depends on the space, build a new one when `size` changes.
- What `tx` itself draws keeps changing over a kept description: spinners turn, dialogs open, move and close, images appear when they load, and a resize lays the description out again.
- When an asynchronous result is all that happened and `view` returned a kept description, `tx` draws nothing, provided that the description holds no spinner and no node that takes keys, such as a `select` or an `input`, that no dialog is open or has just closed, and that nothing waits to be handed over with a frame, such as an address to open, text to copy or a chunk of a paced stream. Otherwise it lays the kept description out and draws it again, which still costs less than reading it. A key, a paste or a pointer event is always answered with a frame.

[Measure it](#measure-it) shows how to see the difference.

`open` receives the arguments the screen was opened with — from `tx <plugin> [arguments]` when the plugin offers no command, from its command's `invocation.open`, or from a [web address](#web-deployments) — before the first `view`. `key` receives each key no focused node consumed, `paste` the text you paste that no dialog or focused node took ([Paste](#paste)), and `event` what an interactive node reports and what the pointer does to the nodes that ask for it ([Pointer](#pointer)). A screen that is not shown is not asked for a description; returning to the home screen keeps its state for when you come back.

### The description

A description is plain data: objects, arrays, strings, numbers and booleans. It is validated as a whole before anything is drawn; a node of an unknown type, a missing or mistyped member, a size, gap or padding that is not a whole number of cells, a colour that is not `#rrggbb`, an `outline` that is neither a boolean nor a colour, a `click`, `hover` or `wheel` that is not a non-empty string, an `href` that is not an address `tx` opens, a `highlight` that is not a boolean, or a `focus` that is not a boolean, or is `true` on a node that cannot take focus, fails the plugin with the path to the offending node, and nothing of it is drawn. Members `tx` does not define on a node's type are ignored, so `pad` on a text node does nothing.

| Node | Members | Draws |
|---|---|---|
| `text` | `text` | The string, left to right; a line break starts a new line. Never wrapped; cut off at the edge. |
| `row` | `children`, `gap?` | Children left to right, `gap` cells apart. |
| `col` | `children`, `gap?` | Children top to bottom, `gap` cells apart. |
| `box` | `children`, `title?` | A one-cell frame around its children, placed top to bottom, with `title` in the top edge. The frame is drawn in the `chrome` variable unless the box sets its own, on the box's background when it has one. |
| `layer` | `children` | Every child at the layer's top-left corner, each drawn over the ones before it. A later child hides an earlier one wherever it draws, and the earlier one shows wherever it draws nothing. A later child covers an image only where it has a background or draws a picture or a placeholder itself, and an outline only where it has a background. |
| `rule` | `vertical?` | A line through the middle of its space: across, one cell tall, or down, one cell wide, when `vertical` is `true`. Its length is what its parent gives it, so a rule in a column spans the column. Drawn in the `chrome` variable unless it sets its own. |
| `spinner` | | An activity indicator in one cell, which `tx` turns through `◐`, `◓`, `◑` and `◒` without running your plugin. See [Animation](#animation). |
| `image` | `svg` or `src`, `width?`, `height?`, `href?`, `focus?`, `highlight?` | A picture scaled to fit its cells, proportions kept. See [Images](#images) for how it is sized. |
| `select`, `input` | `id`, `request`, `focus?`, `keyHints?` | A host-drawn dialog. See [Select and input](#select-and-input). |
| `grid`, `grid-select` | See [Grids and printing](#grids-and-printing) | Aligned cells, static or driven. |

Every node accepts sizing: `width` and `height` fix its size in cells, cut off if its parent has less, and `grow: true` shares the space left over along its parent's direction equally with the other growing children. Along its parent's direction, a node with neither takes the size of its content. Across it, a `row`, `col`, `box`, `layer`, `rule` or `grid` takes the whole of the space its parent has, so its frame, background or line reaches the parent's edge, while text, spinners, images and dialog nodes keep the size of their content. In a layer, a child that stretches or grows fills the layer. An explicit `width` or `height` always wins on its own axis. An image is the exception to growing, stretching and filling: its size comes from its picture, as [Images](#images) describes. Content that does not fit is cut off; nothing wraps, scrolls or overflows. There is no scrolling container, so a plugin with more than fits shows a window of it, or uses a `select` or `grid-select`, which have viewports of their own.

`row`, `col`, `box` and `layer` also accept padding: `pad` insets their children by that many cells on every side, and `padX` and `padY` set the left and right, and the top and bottom, insets, each taking precedence over `pad` on its own axis. A box's padding is inside its frame. Padding adds twice its inset to the node's size, unless the node fixes its size.

`text`, `row`, `col`, `box`, `layer`, `rule` and `spinner` also accept style: a [theme variable](#theming) in `variable`, explicit `fg` and `bg` colours written `#rrggbb`, and `bold`. Explicit members win over the variable, and a container's style is the default for its children. Two more style members apply only to the node that sets them:

- `round: true` rounds the corners of what the node draws around itself: a box's frame together with its background, or the background of any other node, which is a pill when it is one row tall.
- `outline` draws a line along the node's edges that takes no space and changes no cell: `true` draws it in the `chrome` variable's colour, a `#rrggbb` colour in that colour. A node drawn later hides it only where that node draws a background of its own.

`round: false` and `outline: false` draw what leaving the member out draws. The same nodes accept `click`, `hover` and `wheel`, which make them answer the [pointer](#pointer), `highlight`, which when `false` keeps `tx` from drawing its highlight over the node while it is the click target under the pointer, and `href` and `focus`, which make them [links](#links).

Frames, rules and backgrounds are drawn as continuous shapes, so they join without seams and can be rounded, but the screen is still laid out in cells: every cell a frame or a rule passes through holds its box-drawing character, and that is what tests and the comparison between the desktop and the web read. Images and outlines are drawn above the cells: an image stays over text and lines, including those that come later in the description, and the cells under it keep their content, which shows beside a picture narrower or shorter than its cells. A later node with a background hides an image in the cells it fills, and the rest of the image stays where it is, so give a panel, a menu or a palette laid over a screen a `bg` or a variable that has one. At a rounded corner the image is cut at the edge of the corner's cell.

Text is measured in cells the way terminals measure it: whole grapheme clusters, two cells for East Asian wide characters and emoji, none for combining marks and control characters. A tab is a control character and draws nothing.

### Animation

A description is static until your next one, with one exception: the `spinner`. Put `{ type: "spinner" }` where you want to show that your plugin is working — beside a `loading` text while a request is out, say — and `tx` turns it through `◐`, `◓`, `◑` and `◒`, one step every 125 milliseconds, a full turn every half second. It is drawn in the style you give it, as text is, and its content size is one cell.

- Turning a spinner never runs your plugin and never asks for a description; nothing on screen changes but the spinner's glyph. Your plugin may be idle, or awaiting a fetch, a program or another plugin.
- Every spinner on screen shows the same glyph at the same moment, chosen by `tx`'s clock. A spinner keeps turning steadily however often you replace the description that holds it, so a screen that redraws on every key or every result does not freeze it.
- While no spinner is on screen — none in the description, or every one cut off by its containers or the edge of the screen — nothing is redrawn on a spinner's account, and a spinner never delays a key or a click: it is answered and drawn in the very next frame.
- A spinner is `tx`'s decoration: it copies as a space and ends a word, as the lines `tx` draws do, while a `◐` in your text is text.

Any other animation is yours: change the description each time it should move, timing it with [`tx.sleep`](#waiting), and `tx` draws each one as it would any other.

### Images

`svg` is markup drawn without fetching anything it references. `src` is a PNG, JPEG, WebP, GIF or SVG file named relative to the plugin's entry; it must stay inside the marketplace and needs no capability. A plugin approved for [`images`](#pictures-from-the-network) may also give an `https` address, as [Remote images](#remote-images) describes. An image leaves its cells empty while it loads, and shows a placeholder, not a failure, when it cannot be read or decoded or is larger than 8 MiB. The picture is drawn scaled to fit inside the cells the image occupies, its proportions kept.

An image is sized in one of three ways:

- **Both `width` and `height`.** It occupies exactly that many cells.
- **One of them.** It occupies that many cells along that axis and, along the other, as many cells as keep the picture's proportions, to the nearest whole cell, a half rounding up, and at least one unless the axis you gave is zero. `{ type: "image", src: "shot.png", width: 40 }` is 40 cells wide and as tall as the picture's shape makes it, so you need not read the file's header or know how large a cell is.
- **Neither.** It occupies the picture's own size in cells, at least one each way. When that is wider than its parent has room for, it takes the parent's width instead, with the rows that keep its proportions; a tall picture is cut off at the bottom like any other content that does not fit.

A picture's own size is measured in device-independent pixels, one pixel of the picture to one of the pixels `tx` draws cells in, so an image is the same number of cells on every display, on the desktop and on the web. A raster file's size is the width and height it states. An SVG's size comes from the `width`, `height` and `viewBox` of its outermost element: with a `viewBox`, a missing `width` or `height` is derived from the `viewBox`'s proportions and a percentage is a share of the `viewBox`; with no `viewBox` and not both lengths, its size is the extent of what it draws, or, when it draws nothing, a length as given, a percentage as that share of 100 pixels, and a missing dimension as 100 pixels. An SVG whose size is zero or less shows the placeholder. No size `tx` derives or takes from a picture is more cells than 8,192 pixels measure along either axis; a `width` or `height` you give is not limited.

Until its picture has loaded, and when it never will, an image counts as a square one row tall: given `width: 10`, it is 10 cells wide and as many rows as a square 10 cells wide; given neither, one row tall and as wide as a square that tall. When the picture arrives, `tx` asks for a new description and lays the image out with its proportions, so the screen settles once.

`grow`, the stretch across a row or column and a layer's filling do not size an image. `tx` remembers each picture's proportions for as long as your plugin runs, up to 4,096 pictures, forgetting the one shown least recently first, so an image that leaves the screen and comes back is laid out at once. Your plugin is never told how large a picture is or whether it has loaded: it is asked for a new description, and for nothing else.

#### Remote images

A plugin approved for [`images`](#pictures-from-the-network) on an origin can show a picture from it by giving its address as `src`:

```ts
{ type: "image", src: "https://img.example.com/avatars/42.png", width: 6 }
```

`tx` requests, keeps, decodes and draws the picture itself. Your plugin never receives its bytes, is never told whether it loaded, and is asked for a new description when it arrives, as for any image; drawing the screen again requests nothing.

- **Which addresses.** An absolute `https` address on an approved origin, with no user name or password in it and no longer than 2,048 characters, is requested. Any other address shows the placeholder and nothing is requested: an origin the plugin is not approved for, an address with credentials, one past the length bound, and an `http` address, which is not a file in the marketplace either. A remote image in nodes another plugin returned is judged by the approval of the plugin whose screen shows it.
- **What is sent.** A `GET` of the address, with no cookie, no stored credential and no referrer. On the desktop a redirect is followed only to an address that passes the same checks, up to ten times; on the web no redirect is followed and a redirecting answer fails. On the web the page makes the request, so the browser's cross-origin rules apply: the picture's server must allow the deployment's origin to read it, or the picture fails.
- **What is shown.** PNG, JPEG, WebP and GIF, recognised from the bytes received rather than the address or the headers; the first frame of an animated GIF. SVG from the network, a status outside the 200 range, more than 8 MiB received, and a picture stating more than 8,192 pixels a side or 256 MiB decoded all show the placeholder. A failure or refusal is never a plugin failure.
- **What is kept.** Pictures received are kept while the plugin runs, up to 64 MiB, the least recently shown dropped first, except that a picture an image is waiting to have drawn from them is dropped only when no other can be, and is then requested again; they are not requested again while kept, however many images name them. They are dropped when the plugin is reloaded, fails or exits, and nothing is written to disk; on the web the browser's cache is not used, so a picture not kept is requested again.
- **How many at once.** Six requests are in flight for one plugin, each until its picture is decoded, or fails, or arrives with no image given a share of the drawing budget below; the others wait and start in the order their images appear. A picture a request in flight has received counts toward the 64 MiB kept and is never dropped to make room. An image is visible while some of it is inside its containers and the screen. Covering it with a panel or a dialog changes nothing about its request, its picture or its share of the drawing budget: where this guide says that a picture or a placeholder is drawn or shown, it says what is drawn for the image, not how much of it a panel leaves in sight. A request is cancelled when no visible image names its address any more, and when the plugin is reloaded, fails or exits; one whose picture had already arrived ends, and its picture stays kept. One picture is decoded at a time.
- **How much is drawn.** A picture is drawn shrunk to the device pixels of its image's cells, never enlarged, and up to 128 MiB of such pixels, at four bytes a pixel, are drawn for one plugin. They are given out in the order of the description, judged from the size each file states: a picture that does not fit shows the placeholder while a later one that fits is still drawn, and the same images are drawn on every redraw until the visible remote images, their addresses or their cells change, or a picture arrives. Pictures beneath a panel count too. Local files and `svg` do not count.

### Keys

```ts
interface Key {
  key: string;
  char?: string;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
}
```

`key` is the key's name: the character for a printable key, or one of `enter`, `escape`, `tab`, `backspace`, `delete`, `insert`, `space`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`, `f1` to `f24`. `char` is the character the key types, when it types one. Names and modifiers are the same on every target. Keys arrive in the order pressed, each answered and drawn before the next.

Four keys belong to `tx` and never reach a plugin. Pressed with no modifier, **F8** reloads the plugin on screen, **F9** returns to the home screen, and **F10** quits (it does nothing on the web, where closing belongs to the browser). Reloading discards the plugin's state, reads its source again and starts it afresh, together with the providers it uses. Quitting and reloading first give the plugins they end a [stop notice](#stopping). **Ctrl+Shift+C** copies what you have [selected](#selecting-and-copying), and is kept from the plugin whether or not anything is selected; on the web a browser may take it for a command of its own before `tx` sees it, and there releasing the button after selecting is how you copy. Ctrl+C without Shift is an ordinary key and reaches the plugin. The paste shortcuts, Ctrl+V, Ctrl+Shift+V and Shift+Insert, are not keys either: they paste ([Paste](#paste)).

At most one node in a description may carry `focus: true`: an interactive node or a [link](#links). Each key is offered to it first; a key it consumes does not reach `key`.

### Pointer

The pointer reaches a plugin only through nodes that ask for it, and of the buttons only the primary one acts. A `text`, `row`, `col`, `box`, `layer`, `rule` or `spinner` node with `click: "<id>"` is a click target, one with `hover: "<id>"` a hover region, and one with `wheel: "<id>"` a wheel region; a node may be all three. The ids are your own: several nodes may share one, and one may equal an interactive node's `id`, because the event's `type` tells them apart. Images, dialog nodes and grids take none of them, and a click or the wheel on one reaches only a target or region that contains it, though an image may be a [link](#links).

```ts
type NodeEvent =
  | { id: string; type: "submit"; result: unknown }
  | { id: string; type: "cancel" }
  | { id: string; type: "click"; count: number }
  | { id: string; type: "enter" }
  | { id: string; type: "leave" }
  | { id: string; type: "wheel"; rows: number };
```

- **Clicks.** Pressing and releasing the primary button in one cell over a click target delivers `{ id, type: "click", count }` to `event`. `count` is the platform's own count of clicks in quick succession at that place, so a double click delivers a click with `count: 1` and then one with `count: 2`. Only the topmost target under the pointer hears a click: a node drawn later is above one drawn earlier, so a button inside a clickable row hears the click and the row does not. A press that moves to another cell before it is released is no click: it [selects](#selecting-and-copying).
- **Hovering.** When the topmost region under the pointer changes, `event` receives `{ id, type: "leave" }` for the region left and then `{ id, type: "enter" }` for the region entered. Moving between nodes with the same `hover` delivers nothing, and the pointer leaving the window leaves its region. For each id, `enter` and `leave` alternate, beginning with `enter`.
- **The wheel.** Turning the wheel or scrolling a trackpad over a wheel region delivers `{ id, type: "wheel", rows }`: `rows` is a whole number, never zero, positive when the wheel turns down, towards the end of your content, and negative when it turns up. Add it to the first row you show and clamp the result; `tx` scrolls nothing for you. The topmost wheel region under the pointer hears it, whichever node is focused, and nodes drawn over it that set no `wheel` do not hide it, so a list of clickable rows needs `wheel` only on its container. Less than a row is kept and added to the next turn, until the wheel turns over another region or the other way. Turns that arrive while your plugin is still answering are added into one event, so your content stops when the hand does. How many rows one notch is depends on the platform.
- **What is shown.** Over a click target, `tx` shows the platform's pointing cursor and draws the theme's hover highlight over the topmost target's visible area, rounded when that node sets `round`. `highlight: false` on that target turns the highlight off, as [below](#a-target-without-the-highlight). A hover or wheel region draws nothing of its own; draw what entering it reveals yourself.
- **When nothing is delivered.** While a dialog from `tx.select`, `tx.input` or `tx.grid.select` is open, while the approval screen is shown, and to a screen that is not shown or has failed, the pointer delivers nothing, shows no highlight and no pointing cursor, and moving it changes no region. The first movement after that delivers the `leave` and `enter` that bring the region up to date; the wheel turned meanwhile is lost.
- **Order.** Keys and pointer events arrive in the order they happened, each answered and drawn before the next, waiting turns of the wheel over one region counting as one.
- **Not a key press.** A pointer event is neither a key you pressed nor an event such a key caused, so `tx.clipboard.write`, `tx.plugins.open` and `tx.browse` are refused while `event` answers a `click`, an `enter`, a `leave` or a `wheel`.

The keyboard must still operate everything, so give every click target, hover region and wheel region a key that does the same thing; `tx` cannot know what a click means and does not check. `plugins/demo/pointer.ts` pairs each target and region with a key.

#### A target without the highlight

The highlight tints the target's whole area. That suits a row or a tab, but a large clickable area lights up entirely. Set `highlight: false` on such a target, and draw feedback of your own from `hover` if you want any:

```ts
let over = false;
let open = false;

const toggle = (): void => {
  open = !open;
};

tx.mount({
  view: (): Node => ({
    type: "box",
    title: "preview",
    click: "preview",
    hover: "preview",
    highlight: false,
    outline: over && "#7dd3fc",
    children: [{ type: "text", text: open ? "press p or click to close" : "press p or click to open" }],
  }),
  key: (pressed: Key): void => {
    if (pressed.key === "p") {
      toggle();
    }
  },
  event: (happened: NodeEvent): void => {
    if (happened.type === "click") {
      toggle();
    }
    if (happened.type === "enter" || happened.type === "leave") {
      over = happened.type === "enter";
    }
  },
});
```

- Only the highlight goes: the pointing cursor, clicks and `hover` work as before. `highlight: true` is the same as leaving it out.
- While such a target is the topmost one under the pointer, nothing lights up, also no target beneath it.
- It applies only to the node that sets it. A click target inside it lights up as usual.
- On a node that is not a click target it does nothing.
- There is no other look to choose: the theme decides how the highlight looks.

### Links

A `text`, `row`, `col`, `box`, `layer`, `rule`, `spinner` or `image` node with `href: "<address>"` is a link. A click on it, or Enter while it is focused, opens the address: a web address in your browser, a `mailto` address in your mail client, and on the web whatever the browser hands mail addresses to. `tx` opens it itself, so opening runs none of your plugin's code, asks it for no description, tells it nothing, and needs no capability.

```ts
{ type: "text", text: "the guide", href: "https://example.com/guide" }
{ type: "image", src: "thumbs/harbour.png", width: 8, height: 4, href: "https://example.com/harbour.png" }
```

- **What is accepted.** `href` must be an absolute address under the [WHATWG URL Standard](https://url.spec.whatwg.org/) with the scheme `http`, `https` or `mailto`, no username and no password, and at most 2,048 characters once serialised. Anything else — a relative address, `javascript:`, `file:`, `data:`, `tel:`, a scheme of your own, `https://user@example.com/` — fails the description with the path to the node, as any other invalid member does, and nothing of it is drawn. The check is the same on every target.
- **What is shown is what opens.** `tx` shows and opens the address's serialisation, the address as the standard writes it, never the string you wrote: `HTTPS://Example.COM/a b` is shown and opened as `https://example.com/a%20b`.
- **The address lines.** Before you follow a link, `tx` shows where it leads. While the pointer is over a link that is the topmost click target, the pointer line shows its address; while the description has a focused link, the focus line shows `Enter ` and its address; both are shown when both apply. They take the bottom two rows, the pointer line the lower, or the top two while the pointer is on one of the bottom two; a line on its own takes the bottom row, or the top row while the pointer is on the bottom one. Each is drawn from the row's first cell in the `chrome` variable on the theme's background. The lines change no cell, so tests and a selection never see them, and take no pointer input, so a click on a line reaches what lies beneath it. Neither is shown while a selection is being dragged, or while the pointer delivers nothing (see [Pointer](#pointer)).
- **Long addresses.** An address too long for its line keeps its leading part whole — the scheme, host and port, or for `mailto` everything before the first `?` — and loses the end of the rest, marked with `…`: `https://docs.example.com/guid…`. When even the leading part does not fit, the line shows `…` and the end of the leading part, and nothing after it: `…om.attacker.example`. The end of a host is what says whose it is, so no part of a host is ever shown as if it were the whole of it.
- **Narrow and short screens.** A line needs 16 cells for the address: the pointer line is not shown on a screen narrower than 16 cells, and the focus line, which also needs the six cells of `Enter `, on one narrower than 22. When the pointer is on a row of both the bottom and the top pair — on a screen of two rows, or on the middle row of three — only the pointer line is shown. On a screen of one row the line takes that row and covers the link the pointer is over; the click still reaches the link.
- **Only what was shown opens.** As the button or Enter is pressed, `tx` remembers the full address its line was showing, or that it showed none. When the press is answered, in order with your keys and events, the link — the topmost at the clicked cell, or the one then focused — opens only if its full address is the one remembered. A click or Enter where no line was shown, on a narrow screen say, opens nothing, though a `click` the link sets is still delivered; and Enter typed before the focus line caught up with a key that moved focus opens nothing, even between two addresses whose lines read alike. Press it again once the line shows the new address.
- **Clicks.** A link is a click target: the pointing cursor, the highlight, `highlight: false` and the topmost rule of [Pointer](#pointer) apply to it. Only the first click of a run opens, so a double click opens one page. A node may set both `href` and `click`: the first click opens the address, and every click is also delivered as a `click` event with its count, which lets you mark a link as followed. A link inside a clickable row opens and the row hears nothing; a clickable node inside a link hears the click and the link opens nothing. Modifiers held with a click make no difference.
- **Focus and Enter.** `focus: true` on a link focuses it, under the rule that at most one node is focused, and the focus line shows it. Move focus between links by describing another node as focused, with whatever keys suit your screen; `plugins/demo/links.ts` uses J and K. A focused link consumes Enter pressed with no modifier and opens its address; every other key passes on to `key`. A dialog from `tx.select`, `tx.input` or `tx.grid.select` takes Enter first, as it takes every key. `focus: true` without `href` on a node that takes style, or on an image, fails the description.
- **Images.** An image takes `href`, `focus` and `highlight`, and no other style member, so a thumbnail can open its full-size picture. With `highlight: false` its link is not highlighted, so the picture is not tinted while that link is the topmost target under the pointer. An image takes no `hover`, so to draw feedback of your own, put it in a container that does. Its link covers the image's visible cells whatever its picture shows — still loading, drawn, the placeholder, or nothing because a later background hides it — and it is ordered among click targets by its place in the description like every other node, not lifted above them because its picture is drawn above the cells: a node later in the description takes a click on the cells it shares with the image.
- **Ignored on interactive and grid nodes.** `href` on a `select`, `input`, `grid` or `grid-select` node is ignored, as every member a type does not define is: the node is no link, and keeps its own focus and Enter.
- **Links from another plugin.** A link in nodes another plugin returned through [provides and uses](#provided-capabilities) opens like any other, running neither plugin.
- **On the web.** The page opens the address in a new tab with no opener and no referrer, so the opened page gets no handle on `tx` and is not told where the link was. It does so only within your click or key press: if the browser holds no user activation for it, nothing opens.
- **From code.** A plugin approved for `browse` can open an address from its own code with [`tx.browse`](#browse), under the same check, opened the same way.

### Paste

You paste text into a screen as into any text field, and the screen receives it through `paste`, not as keys. Pasting belongs to you and `tx`, like copying: it needs no capability, and the plugin is given the text you pasted and nothing else of the clipboard.

- **How you paste.** Ctrl+V, Ctrl+Shift+V and Shift+Insert, each with no other modifier, paste on every target. V with Ctrl and Alt, Insert with Ctrl, and every other combination are ordinary keys. On the web, `tx` takes the text from the browser's paste event and never reads the clipboard itself, so pasting asks for no browser permission; a paste from the browser's own menu pastes too, and a shortcut the browser raises no paste event for pastes nothing. On the desktop, `tx` reads the system clipboard's plain text when you press the shortcut.
- **Where it goes.** As a key does: while a dialog from `tx.select`, `tx.input` or `tx.grid.select` is open, to that dialog only; otherwise to the focused `select` or `input`, which always consumes it; otherwise to `paste`. A screen without `paste` receives nothing, and the shortcut does not reach `key` either.
- **What arrives.** Each carriage return followed by a line feed, and each carriage return on its own, becomes a line feed; line feeds and tabs are kept; every other control character (U+0000 to U+001F, U+007F and U+0080 to U+009F) is removed. A paste that is empty once that is done is not delivered. Text longer than 1 MiB in UTF-8, once normalised, is dropped silently and whole: you are shown nothing and the plugin is told nothing. Only plain text is pasted; images, files and formatting are not.
- **When nothing is delivered.** While the approval screen or a diagnostic is shown, and to a screen that is not shown or has failed.
- **Order and selection.** A paste arrives in order with keys and pointer events, answered and drawn before the next, and clears the [selection](#selecting-and-copying) as a key does.
- **Not a key press.** A paste is neither a key you pressed nor an event such a key caused, so `tx.clipboard.write`, `tx.plugins.open` and `tx.browse` are refused while `paste` runs, whichever way you pasted.

```ts
let pasted = "";

tx.mount({
  view: () => ({ type: "text", text: pasted || "paste something" }),
  paste: (text: string) => {
    pasted = text;
  },
});
```

### Selecting and copying

You can select what any screen shows and copy it as text: a plugin's screen, a dialog over it, the approval screen and every diagnostic. Selecting and copying belong to you and `tx`; they need no capability, run no plugin, and tell no plugin what was selected or copied.

- **Selecting.** Press the primary button and drag to another cell to select a stream of cells from the cell pressed to the cell under the pointer, in reading order whichever way you drag. Hold Alt as you press to select the rectangle between the two cells instead; a window manager that takes Alt with a drag for itself leaves the rectangle unavailable. A double click selects the word under the pointer — the run of cells showing something other than a space, bounded by blank cells, the lines `tx` drew and spinners — and a triple click selects the whole row. Over a click target a double or triple click stays a click with its `count` and selects nothing; drag to select text inside a target.
- **Copying.** Releasing the button after a drag, or after a double or triple click that selected something, copies the selection, and so does **Ctrl+Shift+C** wherever `tx` receives it. On the web a browser may take Ctrl+Shift+C for itself — at least one Chromium-based browser copies a link to the page instead — so there, selecting copies on release. The copied text is what the selected cells show: the frames of boxes and rules `tx` drew, spinners, and blank cells, copy as spaces, while a `─`, `│` or `◐` your text node supplies copies as itself; a two-cell character comes whole; trailing spaces are removed from every row, and rows are joined by line feeds. Nothing is written when the text is empty.
- **What is shown.** The selected cells lie under the theme's selection highlight, over everything else on screen. The selection marks cells, not content: it stays on the same cells when your next description is drawn.
- **Clearing.** The selection stays after it is copied until you press any key other than Ctrl+Shift+C, paste, click without moving, or start another selection. The key or paste that clears it is still delivered as usual, and a click that clears it on a click target is still a click.

### Commands

```ts
interface Invocation {
  readonly args: readonly string[];
  readonly cwd: string;
  readonly terminal: Terminal;
  read: () => Promise<string | undefined>;
  out: (text: string) => void;
  err: (text: string) => void;
  open: (args?: readonly string[]) => void;
}
```

`tx <plugin> [arguments]` runs the plugin's command with no window. `args` is everything after the plugin's name, exactly as typed, options included: `tx` parses nothing. `cwd` is the directory `tx` was run from. `terminal` says whether standard input, output and error are terminals, and gives `columns` exactly when standard output is a terminal of known width. `read` resolves with the next piece of standard input as it arrives and with `undefined` at its end; `out` and `err` write to standard output and error at once, in order.

A command runs until the value it returned settles. A whole number from 0 to 255 is the exit status, and returning nothing is status 0. Any other value, an uncaught exception, or a rejection is written to standard error and exits `1`. The time bound applies to each synchronous run, not to the command's life, so a command may wait on input, a capability or another plugin for as long as it needs.

A command that [accepts requests](#listen) awaits its listener's `wait()`, because an open listener alone does not keep a command running. While the command awaits anything besides `read`, a listener's `wait()` included, `read` may not resolve before something else does, so read standard input before you listen.

A command that needs the user hands over to its screen: `invocation.open(args)` ends the command and opens the application on the plugin's screen, whose `open` receives `args`. Calling it when the plugin offers no screen is a failure. A command never draws in the terminal any other way, and the members that show something — `tx.select`, `tx.input`, `tx.grid.select`, `tx.plugins.open` — and `tx.clipboard.write` and `tx.browse` are refused in it. Commands do not exist on the web.

```ts
const words = (text: string): number => text.split(/\s+/u).filter((word) => word.length > 0).length;

const count = async (invocation: Invocation): Promise<number | undefined> => {
  const [first] = invocation.args;
  if (first === "--help") {
    invocation.out("usage: tx count < file\n");
    return undefined;
  }
  if (first !== undefined) {
    invocation.err(`count: unexpected argument ${first}\n`);
    return 2;
  }
  if (invocation.terminal.stdin) {
    invocation.open();
    return undefined;
  }
  let text = "";
  for (let chunk = await invocation.read(); chunk !== undefined; chunk = await invocation.read()) {
    text += chunk;
  }
  invocation.out(`${words(text)}\n`);
  return undefined;
};

tx.command(count);
tx.mount({ view: (): Node => ({ type: "text", text: "Pipe text into tx count to count its words." }) });
```

When a plugin offers only a screen, `tx <plugin> [arguments]` opens the application on that screen and hands it the arguments. A plugin that offers neither a command nor a screen is reported as an error when you name it.

### Waiting

A plugin has no timer globals. To wait, await `tx.sleep(ms)`: it resolves with `undefined` no sooner than `ms` milliseconds later. A loop of sleeps is an interval, and racing a sleep against a request with `Promise.race` is a timeout.

```ts
let seconds = 0;

const tick = async (): Promise<void> => {
  for (;;) {
    await tx.sleep(1000);
    seconds += 1;
  }
};

tx.mount({ view: (): Node => ({ type: "text", text: `${seconds} seconds` }), open: () => void tick() });
```

- Sleeping needs no capability and no declaration, and works in a screen and a provider on every target, and in a command on the desktop.
- No sleep is shorter than 16 milliseconds, about one frame at 60 Hz: `tx.sleep(0)`, a negative value or anything below the floor sleeps 16 milliseconds, so a loop of sleeps never runs the plugin without pause. An `ms` that is not a finite number — `NaN`, `Infinity`, a string — rejects.
- A resolved sleep is delivered as any other asynchronous result: while the screen is shown, `tx` asks for a new description, so the example above redraws each second by itself. Results already waiting beside it may share that description, as [Screens](#screens) describes.
- Time asleep does not count against the bound on one synchronous run; the code after the sleep is a run of its own, bounded like any other.
- Sleeps resolve in the order their deadlines fall, and two with the same deadline in the order they were made.
- A sleep ends with its plugin: when the plugin fails, is reloaded with F8 or exits, or the command it was made in ends, a pending sleep never resolves and runs nothing. For a plugin given the [stop notice](#stopping), it ends when the stop ends instead, so a handler can still await one.

### Bounds and failures

These are the current limits; they may be tuned.

| Limit | Value |
|---|---|
| One synchronous run of plugin code (evaluating modules, `view`, a key, a paste, an event, a call, a continuation) | 1 second, of processor time on the desktop and of elapsed time on the web |
| Plugin memory | 64 MiB on the desktop unless the plugin [declares its own](#memory-and-response-bounds), from 1 to 1,024 MiB, a `Uint8Array` handed to a capability counting only as the array itself; not enforced on the web |
| One module; all modules of a plugin together | A sixteenth of the plugin's memory, 4 MiB by default; its memory, 64 MiB by default, on the desktop and the web alike |
| The result of one `view`, key, event, command or call, as JSON text | A sixteenth of the plugin's memory, 4 MiB by default |
| A web worker's start-up, before plugin code runs | 30 seconds, not charged to the plugin |
| One clipboard write | 1 MiB |
| One paste delivered to a screen | 1 MiB, in UTF-8 once normalised; a larger paste is dropped |
| One stored key | 80 bytes of UTF-8 |
| One stored value | 4 MiB by default, up to 128 MiB as stored |
| Keys one plugin stores | 10,000 |
| Everything one plugin stores | 64 MiB by default, up to 512 MiB including keys and values as stored |
| One image file | 8 MiB |
| One file read from a marketplace | 8 MiB |
| One remote image | An address of 2,048 characters, and 8 MiB received |
| Remote images kept for one plugin | 64 MiB received, pictures that requests still in flight received in full included |
| Remote image requests in flight for one plugin | 6, the rest waiting, each until its picture is decoded |
| Remote pictures decoded at once for one plugin | 1 |
| Remote pictures drawn for one plugin | 128 MiB of pixels, at four bytes a pixel |
| One decoded raster picture | 8,192 pixels a side, and 256 MiB |
| Proportions remembered for one plugin's images | 4,096 pictures, the least recently shown forgotten first |
| One `fetch` response | 4 MiB unless the plugin [declares its own](#memory-and-response-bounds), from 1 to 256 MiB and at most a quarter of its memory |
| One chunk of a streamed response | 64 KiB |
| What a streamed response holds that the plugin has not taken | 4 MiB, or 256 chunks, at which reading pauses until the plugin takes some |
| Listeners of one plugin, open or opening | 16 |
| Connections to every listener of one running `tx` together | 256, further ones waiting for a place |
| Head of one request to a listener | 64 KiB and 4,096 header lines, and 10 seconds from its first byte to arrive whole |
| An idle connection to a listener, until the first byte of a head | 60 seconds |
| A connection `tx` closes, until the client closes it too | 2 seconds, what still arrives being read and dropped |
| One request's body the plugin has not taken | 256 KiB and 256 chunks, the client waiting past either |
| Headers of one answer | 64 KiB, names and values together, and 4,096 header lines |
| Bytes of one answer taken from the plugin and not yet sent | 256 KiB, the plugin waiting past it |
| Output collected from one program | 1 MiB each for standard output and standard error, for `exec` and `spawn` alike |
| Writes to a running program not yet fully written to its standard input | 4 MiB, each write counting as at least one byte and counting whole until it completes |
| Writes to one playback queued and not yet played | 32 MiB, each write counting as at least one byte and counting whole until it has played |
| Arguments, and result, of one call between plugins | 1 MiB each, as JSON text |
| Nesting of each argument and of the result of a call | 64 levels of arrays and objects |
| The shortest sleep | 16 milliseconds |
| A whole [stop](#stopping), from the moment it is asked for | 2 seconds |

On the desktop, waiting does not use up the bound on one synchronous run: a machine short of CPU, a slow disk or a slow reader of a command's output makes the run take longer, and only what it computes counts. An endless loop is stopped once it has computed for a second, which takes longer on a busy machine; F8, F10 or a signal still ends it within 2 seconds, but while it waits inside a call to `tx`, such as a write, can end it only after that call returns. On the web a page cannot tell computing from waiting, so on a very busy machine a run that computes little can still be stopped.

A plugin failure — a load error, an uncaught exception, an exceeded bound, or an invalid description — replaces that plugin's screen with a diagnostic showing the plugin's name, the message, and the file and position when known, and how to reload (F8) or go home (F9). A headless command writes `tx: <plugin> failed: <message>` to standard error and exits `1`. Other plugins and `tx` itself are unaffected, and F8 starts the plugin afresh. An answer to an HTTP request that fails is not a plugin failure: only [that request](#listen) fails. A diagnostic never shows host paths outside the plugin's marketplace or environment values.

### Stopping

A plugin keeps what it has not written yet in memory: a draft, a cursor, a cache. When `tx` ends it on purpose, it is told first and given a moment to save. Register a handler while the entry module evaluates:

```ts
let draft = "";

tx.mount({
  view: (): Node => ({ type: "text", text: draft }),
  key: (key: Key) => {
    draft += key.char ?? "";
  },
});

tx.stopping(async () => {
  await tx.storage.write("draft", draft);
});
```

`tx.stopping` follows the rules of `tx.mount`, `tx.command` and `tx.provide`: call it while the entry module evaluates, at most once, with a function. It needs no capability and no declaration, and a screen, a provider and a command alike can register one, on every target.

These are stops, and they are the only times the handler is called:

| Stop | Plugins it notifies |
|---|---|
| Quitting: F10, closing the window, or SIGINT or SIGTERM | Every running plugin |
| F8 reloading the plugin on screen | That plugin and the running providers it uses, directly or through others |
| A command ending, because its value settled or SIGINT or SIGTERM arrived | Every running plugin of the process |
| On the web, closing, reloading or leaving the page | Every running plugin of the page, without waiting; see below |

F9, opening another plugin and a command handing over to its screen leave the plugin running and are not stops. A plugin that has failed is never notified, nor is a provider started afresh because it failed, nor a plugin whose entry module has not finished evaluating. Nothing runs when the process is killed, crashes or loses power.

- **In turn, the plugin the stop is about first.** That is the plugin on screen for a quit or a reload, and the command's plugin at the end of a command; the others follow in the order they started. Each handler is called as soon as the previous one has returned, without waiting for its promise. Every plugin being stopped keeps running meanwhile: what it was waiting on is still delivered, `fetch`, `exec`, `spawn` and calls to running providers work, and providers answer calls.
- **One bound for the whole stop.** The stop ends when every handler has returned and its promise has settled, or 2 seconds after the stop was asked for, whichever comes first; the bound is not per plugin. It counts from the moment you pressed the key, closed the window or sent the signal, so a run still going then counts against it. A handler not yet reached when it passes is never called, and a run of a plugin the stop ends that is still going then is stopped. Save first, before any long synchronous work. Pressing F10 or F8 again, closing the window again, or a second signal ends the stop at once.
- **Storage work is finished.** Every `tx.storage` write and removal that reached `tx` before the stop ended is processed, in order, before `tx` exits or starts the reloaded plugin afresh, whatever becomes of the run that asked for it. It is processed as at any other time: a write that is accepted replaces its value whole, and one that is refused or fails rejects and changes nothing. A write already being performed is never cut short.
- **No provider is started.** Until the stop has finished — ended, and its storage work done — a call from any plugin to a provider that is not running rejects with `tx.use is refused: tx is stopping, so the provider <name> is not started`, and the first call after it starts the provider. A provider that is running is called as usual.
- **Some members are refused.** `tx.select`, `tx.input`, `tx.grid.select` and a command's `open` reject with `<member> is refused: tx is stopping the plugin`, because nothing is shown and the process is ending; `tx.clipboard.write`, `tx.browse` and `tx.plugins.open` are refused from the moment the stop is asked for, even in a run answering a key pressed before it. No key, pointer event or paste is delivered during a stop, one still waiting when the stop was asked for is dropped, and a plugin being stopped is asked for no description, so the last frame stays on screen. `tx.listen` rejects too, a listener accepts no request from that moment, and requests in progress go on being answered until the stop ends. A plugin a reload leaves running is not being stopped and keeps every member.
- **Failures are lines, not diagnostics.** A handler that throws or rejects, or any other run of the plugin that fails during the stop, ends that plugin as usual, but shows no diagnostic and does not change the exit status. The desktop writes one line to standard error, and the web one to the browser's console: `tx: <plugin> failed while stopping: <message>`, `tx: <plugin> did not finish stopping` for a handler still pending when the stop ended, or `tx: <plugin> was stopped before it was notified` for one the stop never reached. A plugin a reload leaves running fails as at any other time.

At the end of a command the command's own exit status stands whatever the handlers do; a command stopped by SIGINT exits `130`, and by SIGTERM `143` ([Exit codes](#exit-codes)).

**On the web, closing, reloading or leaving the page does not wait for the handler.** When the page is hidden and not kept in the browser's back-forward cache, `tx` sends the notice to every running plugin that has not had it and waits for nothing; the browser may end the plugin before or while its handler runs, and nothing the handler asks for afterwards is guaranteed to be done. A write whose promise had resolved before the page was hidden is kept. Switching tabs or minimising gives no notice, and a page kept in the back-forward cache is frozen, not stopped. A web plugin should save as it goes; F8 on the web is a stop like the desktop's and waits.

### Type-check a plugin

The declarations of the whole API are one file, `plugins/api/tx.d.ts` in the repository, published with every release as `tx.d.ts` at the root of the `@fx/tx` package and named as its `types` (the package root export carries a `types` condition, and the package has a top-level `types` field). The packaged copy ends with `type TxApiVersion = "<version>";`, naming the release whose API it declares. It is a global script: it declares `tx` and the types this guide names (`Node`, `Key`, `Invocation`, `SelectRequest`, `GridRow`, `Call` and the rest) without imports, so plugin source names them directly.

Add the package's types to your project:

```json
{
  "compilerOptions": {
    "target": "ES2025",
    "lib": ["ES2025"],
    "types": ["@fx/tx"],
    "module": "Preserve",
    "moduleResolution": "Bundler",
    "moduleDetection": "force",
    "allowImportingTsExtensions": true,
    "noEmit": true,
    "strict": true,
    "exactOptionalPropertyTypes": true,
    "noUncheckedIndexedAccess": true
  },
  "include": ["**/*.ts"]
}
```

This is for screens, commands and providers; a web face has [declarations of its own](#type-check-a-face).

Leave `DOM` out of `lib`, and add no Node or Bun types: a plugin has no timer globals (it waits with `tx.sleep`), no `console` and no browser or runtime APIs, and with those libraries in place the compiler would accept calls that fail when the plugin runs. `moduleDetection: "force"` treats each of your files as the module `tx` runs it as, and `allowImportingTsExtensions` accepts the `./file.ts` imports `tx` requires.

The package is published to GitHub Packages for Linux x64 only (its `os` and `cpu` fields say so) and needs an authenticated registry, as the [installation guide](../../README.md#github-packages) describes. On any other platform, or without that setup, copy `plugins/api/tx.d.ts` from the release tag of the `tx` you target into your marketplace, and list it in `include` instead of `types`. Either way, the declarations are all you need: `tx` itself does not check types.

## Capabilities and approval

A plugin can compute and describe a screen with nothing approved. Everything else is a capability, declared in its manifest entry and approved by you:

```json
{
  "name": "deploy",
  "entry": "deploy/index.ts",
  "capabilities": {
    "clipboard": true,
    "browse": true,
    "storage": true,
    "fetch": ["https://api.example.com", "http://localhost:8080"],
    "listen": ["127.0.0.1:8080"],
    "images": ["https://img.example.com"],
    "exec": ["git", "kubectl"],
    "audio": true,
    "plugins": true,
    "marketplaces": true,
    "memory": 256,
    "response": 16
  }
}
```

| Capability | Declared as | Gives |
|---|---|---|
| `clipboard` | `true` | `tx.clipboard.write(text)` |
| `browse` | `true` | `tx.browse(url)` |
| `storage` | `true` or an object with optional `value` and `total` bounds in MiB | [`tx.storage`](#storage) |
| `fetch` | non-empty array of `http` or `https` origins, or `true` | `tx.fetch(request)` to those origins, or to any `http` or `https` origin |
| `listen` | non-empty array of IP addresses with a port, or `true` | [`tx.listen(request)`](#listen) on those addresses, or on any |
| `images` | non-empty array of `https` origins, or `true` | [Remote images](#remote-images) from those origins, or from any `https` origin |
| `exec` | non-empty array of program names | `tx.exec(request)` and `tx.spawn(request)` for those programs |
| `audio` | `true` | `tx.audio.play(request)` |
| `plugins` | `true` | `tx.plugins.list()` and `tx.plugins.open(name)` |
| `marketplaces` | `true` | `tx.marketplaces.list()`, `tx.marketplaces.read(file)`, `tx.marketplaces.module(file)` and `tx.marketplaces.update(name)`, for every installed marketplace |
| `memory` | a whole number of MiB from 1 to 1,024 | Its own [memory bound](#memory-and-response-bounds) in place of 64 MiB |
| `response` | a whole number of MiB from 1 to 256, at most a quarter of its memory | Its own [bound on one `fetch` response](#memory-and-response-bounds) in place of 4 MiB |

`uses`, under [Provided capabilities](#provided-capabilities), is approved the same way. Nothing a plugin does at run time can widen what it may reach.

### Any origin

Declare the origins your plugin needs whenever you know them: a list is what lets the person approving it see where it sends what it sends. A plugin that cannot know its origins in advance — a feed reader, a client for a service its user hosts at an address only they know — declares `fetch` as `true` instead:

```json
{ "name": "reader", "entry": "reader.ts", "capabilities": { "fetch": true } }
```

`true` allows every origin a list could name: any `http` or `https` origin, and nothing else. It changes where the plugin may reach and nothing more. A URL with another scheme or with credentials in it is still refused before anything is sent; `tx` still sends only what the plugin put in the request; the plugin's [bound on one response](#memory-and-response-bounds) and the bounds on a stream are the same; on the desktop a redirect is still followed up to ten times, now to any `http` or `https` origin; and on the web no redirect is followed and the browser's cross-origin rules still apply. A wildcard inside a list, such as `["*"]`, is not an origin and makes the manifest invalid; `false` does too.

Approval shows the two forms differently. An origin list shows its origins:

```text
    fetch: send HTTP requests to these origins
      https://api.example.com
```

`true` shows one plain line instead:

```text
    fetch: send HTTP requests to any address, including ones on your own machine and network
```

Approving it lets the plugin reach any address it chooses, services on your own machine and network included, such as a router's page or a development server. `true` is a wider declaration than any list: a plugin whose list becomes `true` is withheld until you approve it, and the line is marked `(new)`, while a plugin whose `true` becomes a list again needs nothing.

### Memory and response bounds

A plugin that needs more than the default bounds — an editor holding a large file, a client reading a large export — declares its own under `capabilities`, in whole MiB:

```json
{ "name": "viewer", "entry": "viewer.ts", "capabilities": { "fetch": ["https://data.example.com"], "memory": 256, "response": 32 } }
```

- `memory` replaces the 64 MiB memory bound, from 1 to 1,024 MiB. The bounds taken from it follow it: one module may be a sixteenth of it, all modules together as much as it, and the result of one `view`, key, event, command or call a sixteenth of it. On the web the memory itself is not enforced, but the bounds taken from it are.
- `response` replaces the 4 MiB bound on one `fetch` response, from 1 to 256 MiB, and at most a quarter of the plugin's memory — its declared `memory`, or 64 MiB — which keeps a response's bound well inside the memory bound. It does not promise that every response within it fits: a response is delivered as `bytes` and as `text`, and text that expands on delivery, such as text full of control characters, can still exhaust the plugin's memory, so a plugin that reads such data raises its memory or streams it. The quarter applies only to a declared `response`: a plugin that declares none keeps the 4 MiB bound whatever its memory, even below 16 MiB, where a response near that bound may not fit in its memory. A streamed response is bounded as before, by what is held for the plugin.
- A bound at or below its default narrows the plugin and needs no approval. A bound above its default is shown for approval as `memory: up to 256 MiB` or `response: fetch responses up to 32 MiB`, and the plugin is withheld until you approve it; raising it again later is a wider declaration, and lowering it needs nothing.
- A bound is the plugin's own: a provider's raised bound is not part of what the plugins that use it reach, so their approvals stay as they are and they need no new approval. Like the users of any provider awaiting approval, they run again once the provider's raise is approved.
- The ceilings, 1,024 MiB and 256 MiB, are fixed: a manifest that declares more is invalid, whatever you would approve.

A failure names the bound in force, as in `the plugin exceeded the memory bound of 256 MiB` or `tx.fetch failed: the response to https://data.example.com/export is larger than 33554432 bytes`.

### Approval

A plugin that declares a capability or a `uses` does not run until you approve it; a [bound](#memory-and-response-bounds) at or below its default needs no approval. Approval is always your explicit act:

- **When you add a marketplace on a terminal**, `tx` shows every plugin that declares something, each capability — `browse`, for instance, as `browse: open web addresses in your browser and mail addresses in your mail client while you press a key in it` — every origin and program (with the reminder that a program runs with your permissions and environment), or for `fetch`, `listen` or `images` declared as `true` the statement of what it can then reach, each [bound raised above its default](#memory-and-response-bounds), and for each plugin it uses, that plugin's marketplace and everything it can reach in turn. For a plugin that also declares a [browser module](#browser-modules) it adds that modules sharing a page are not kept apart; that line is information, not something you approve. A plugin only the module uses is shown as `its browser module uses …`. It then asks `Approve? [y/N]`.
- **Off a terminal**, `add` and `install` ask nothing and approve only with `--approve`. Without it the marketplace is still installed, its plugins are withheld, and the output names `tx marketplace approve <name>`.
- **`tx marketplace approve <name>`** shows what the marketplace declares beyond what you approved and asks again; off a terminal it needs `--approve`.
- **In the application**, opening a withheld plugin shows the same request; press `y` to approve, or F9 to go home without approving. This works on the web too.

What you approve is exactly what was shown, recorded per marketplace and plugin. When the manifest later declares more for a plugin — another origin for `fetch` or `images`, another address for `listen`, `true` in place of a list, another program, a new capability, a bound raised beyond what you approved, a new `uses` — that plugin is withheld until you approve the addition, whether the change came from `tx update` or from editing a local source; declaring less needs nothing. When the plugin a name refers to comes from a different marketplace than the one you approved, or a provider you approved can now reach more, the plugins using it are withheld too, and the request for the provider lists them. For a provider in [`webUses`](#browser-modules) each of these withholds only the browser module, and the plugin goes on running; moving a name from `uses` to `webUses` needs no new approval. A `uses` or `webUses` whose provider is missing, provides nothing, is outside the accepted range, is refused or is part of a cycle is shown as unsatisfied and cannot be approved until it can be shown. Updating never approves anything. There is no way to withdraw an approval short of removing the marketplace, which deletes its records.

A withheld plugin stays listed and says how to approve it wherever it is asked for: `tx <plugin>` exits `1` naming `tx marketplace approve`, and the application shows the approval request.

### Refusals

Calling a capability the plugin has not declared fails with an error naming it — `tx.fetch is refused: the plugin has not declared the fetch capability, or it was not approved` — and has no effect. A capability the target cannot provide is refused the same way, saying the target does not provide it: `exec` on the web, for instance, which refuses `tx.spawn` as `tx.spawn is refused: this target does not provide the exec capability, because a browser cannot run a local program`. Every member of `tx` exists on every target, so a plugin never tests for one; it handles the rejection.

### Clipboard

`tx.clipboard.write(text)` puts text on the system clipboard, up to 1 MiB, and only while the plugin is answering a key you pressed or an event that key caused. A write at any other time — after a network response, from a call, in a command, or while answering a [pointer](#pointer) event — is refused. Reading the clipboard is not offered: what you [paste](#paste) into a screen reaches it without this capability, and is all of the clipboard the plugin is given. Pasting into a `select` or `input`, and copying what the user [selected](#selecting-and-copying), are the host's and need no capability.

```ts
let copied = "";

tx.mount({
  view: (): Node => ({ type: "text", text: copied === "" ? "c copies the time" : `copied ${copied}` }),
  key: (pressed: Key): void => {
    if (pressed.key === "c") {
      copied = new Date().toISOString();
      tx.clipboard.write(copied);
    }
  },
});
```

### Browse

`tx.browse(url)` opens an address from the plugin's own code: a web address in your browser, a `mailto` address in your mail client. It is what a key needs whose meaning the plugin decides — `o` on the selected row, a row action, a command in a palette — where a [link](#links) covers what you click.

```ts
const rows = [
  { label: "the guide", address: "https://example.com/guide" },
  { label: "write to us", address: "mailto:hello@example.com" },
];
let at = 0;
let refused = "";

tx.mount({
  view: (): Node => ({ type: "text", text: refused === "" ? `o opens ${rows[at]?.label}` : refused }),
  key: (pressed: Key): void => {
    if (pressed.key === "j") {
      at = (at + 1) % rows.length;
    }
    if (pressed.key === "o") {
      try {
        tx.browse(rows[at]?.address ?? "");
        refused = "";
      } catch (error) {
        refused = error instanceof Error ? error.message : String(error);
      }
    }
  },
});
```

- **A key you press, once.** A call is honoured only while the plugin's screen is shown and answering a key you pressed or an event that key caused, and only once for each such key: a second call while answering the same key is refused. A call after a network response, a sleep or a dialog's result, from `view`, from a [pointer](#pointer) event, from [`paste`](#paste), or from a function another plugin [calls](#provided-capabilities), is refused. A refused call does not use up the key's one call.
- **The check links use.** The address must pass the check of [Links](#links) — `http`, `https` or `mailto`, no username or password, at most 2,048 characters — and is opened as its serialisation. Any other address is refused with the reason: `tx.browse("file:///etc/passwd")` throws `tx.browse is refused: the address cannot be opened because its scheme file is not http, https or mailto`.
- **It returns nothing.** `tx.browse` neither waits for the address to open nor says whether it did; a refusal throws when you call it, and nothing is reported afterwards. On the desktop the address is handed to the platform's handler for its scheme; where nothing can open it, nothing fails.
- **Not in a command.** A command has no window to open an address from, so `tx.browse` is refused there as a capability the target does not provide. A command that needs a browser can run one through `exec`, declared and approved as such.
- **On the web.** The page opens the address in a new tab with no opener and no referrer, within the user activation your key press gave it. A key the browser does not count as an activation, such as Escape, opens nothing: the call returns without an error as on the desktop, nothing fails, and the plugin is told nothing. The same happens when the activation lapsed while earlier input was being answered.

Approving `browse` trusts the plugin to open addresses of its choosing when you press a key in it, without showing you the address first; what a key means is the plugin's to decide. `plugins/demo/links.ts` opens the focused link with `o` and shows the refusal of an address the check refuses with `x`.

### Storage

`tx.storage` keeps values between runs:

```ts
interface Storage {
  readonly read: (key: string) => Promise<unknown>;
  readonly write: (key: string, value: unknown) => Promise<void>;
  readonly remove: (key: string) => Promise<void>;
  readonly list: (prefix?: string) => Promise<readonly string[]>;
}
```

`read` resolves with the stored value or `undefined`. `write` replaces the value under the key. `remove` deletes it and resolves whether or not it existed. `list` resolves with every key the plugin has a value under, sorted by Unicode code point, or with only the keys that begin with `prefix` when you give one; an empty prefix lists every key. A key is any string, compared exactly, except that a key or prefix holding an unpaired UTF-16 surrogate makes the call reject without reading, listing or changing anything, since it has no UTF-8 form. A value must be plain data JSON represents exactly — `null`, booleans, finite numbers, strings, and arrays and plain objects of these — and anything else (`undefined`, a function, a class instance, `NaN`, a structure that contains itself) makes `write` reject without changing anything.

One plugin may hold 10,000 keys of at most 80 bytes of UTF-8 each, a value of at most 4 MiB by default, and 64 MiB in all by default, measured as the length of every key and every value as stored, added up ([Bounds and failures](#bounds-and-failures)). A write that would pass any of these rejects without changing anything; a removal always succeeds, so a plugin over a bound can always shrink back under it. `tx` stores a value as compact JSON, so a value it wrote counts as its compact JSON and a value you wrote by hand counts as you wrote it. A write is measured as if it had already replaced the value under its key.

Use `"storage": true` for the defaults, or declare whole MiB bounds under `capabilities.storage`. The object grants storage even if empty. Its optional `value` is from 1 to 128, and `total` is from 1 to 512. An omitted member uses its default. The effective value bound must be strictly less than the effective total to leave room for the key. For example:

```json
{
  "tx": "^3.14.0",
  "plugins": [
    {
      "name": "editor",
      "entry": "editor.ts",
      "capabilities": { "storage": { "value": 128, "total": 512 }, "memory": 512 }
    }
  ]
}
```

The object form requires tx 3.14.0 or later. Earlier versions reject it. Existing `"storage": true` declarations and approvals keep working. Bounds above their defaults must be approved before the plugin runs. A further increase beyond the approval requires approval again. Smaller bounds need only the ordinary storage approval. After a reduction, existing values can still be read, listed and removed.

Reading or writing a value can take several times its stored size in memory. In desktop tests a plugin with a [memory bound](#memory-and-response-bounds) of 512 MiB could read and write 128 MiB of JSON both as one string and as an array of records of about 1 KiB each. Smaller records or another copy of the document in memory can take more. On the web the browser manages memory and `tx` does not enforce the plugin's memory bound. Test with your own data. A large operation can pause the screen or run past the [time allowed for stopping](#stopping), so save as you go. A disk or browser quota can also run out before the storage bound.

Each plugin has its own storage, keyed by its marketplace's name and its own name. It cannot see another plugin's values, in its own marketplace or another, nor anything of `tx`'s. The values are the same for its screen and its command. On the desktop they live in the [data directory](#the-data-directory) under `storage/<marketplace>/<plugin>`, one file per key holding that key's value as JSON, where you may read and edit them. A key's file is named by the key escaped, followed by `.json`: every byte of the key's UTF-8 that is not an ASCII letter, an ASCII digit, `-` or `_` is written as `%` and two uppercase hexadecimal digits. So `settings` is `settings.json`, `chat/2026-12-14` is `chat%2F2026-12-14.json`, and the empty key is `.json`:

```text
~/.local/share/tx/storage/tools/notes/
  settings.json
  chat%2F2026-12-14.json
```

A file whose name is not exactly the escaped form of a key — a character that should have been escaped, a lowercase hexadecimal digit, an escape that need not be one — is not a value: `tx` does not read, list or count it, and leaves it alone. A value file that is not valid JSON makes a read of its key reject and is still listed, so the plugin can find it and write or remove that key. You may seed a plugin's directory before its marketplace is installed.

Because a file can be edited by hand and an older version of your plugin may have written it, check what you read:

```ts
interface Settings {
  readonly pageSize: number;
}

const fallback: Settings = { pageSize: 20 };

const isSettings = (value: unknown): value is Settings =>
  typeof value === "object" && value !== null && "pageSize" in value && typeof value.pageSize === "number";

const settings = async (): Promise<Settings> => {
  const stored = await tx.storage.read("settings");
  return isSettings(stored) ? stored : fallback;
};

tx.command(async (invocation: Invocation): Promise<number> => {
  const current = await settings();
  const [option, value] = invocation.args;
  if (option === "page-size" && value !== undefined) {
    const pageSize = Number(value);
    if (!Number.isInteger(pageSize) || pageSize < 1) {
      invocation.err(`notes: ${value} is not a page size\n`);
      return 2;
    }
    await tx.storage.write("settings", { ...current, pageSize });
    return 0;
  }
  invocation.out(`page size ${current.pageSize}\n`);
  return 0;
});
```

A failure to read, write or list rejects the call with a message you can show; it is not a plugin failure. Writes within one `tx` are applied in order; two `tx` processes writing one key at once may race, and the last write wins. On the web, values live in the browser's IndexedDB, apart for each deployment. Removing a marketplace deletes its plugins' values, in the order [`remove`](#install-and-manage-marketplaces) describes; a withheld plugin keeps them, and so does a plugin its marketplace stops declaring.

Values are not encrypted: on the desktop they are plain files any program running as you can read, and on the web they are in the browser's storage for the deployment's origin. A plugin may keep a credential, such as an API key for a service it talks to, among its values. Whether to trust a plugin with one is your decision as the person who installed it; `tx` offers no other place for a secret.

### fetch

```ts
interface FetchRequest {
  url: string;
  method?: string;
  headers?: Record<string, string>;
  body?: string | Uint8Array;
  stream?: boolean;
  origins?: readonly string[];
}
```

`tx.fetch` sends an HTTP request to one of the declared origins — `scheme://host` with an optional port and nothing after it — or, when `fetch` is declared as `true`, to [any `http` or `https` origin](#any-origin), and resolves with `status`, `headers` (names in lower case, repeated values joined with `, `), `bytes` and `text` (the body decoded as UTF-8), whatever the status. `method` defaults to `GET`. A request to any other origin is refused before anything is sent. `tx` sends only what you put in the request: no cookies, no stored credentials, no identifying headers. On the desktop a redirect is followed only while it stays within the declared origins, which for `true` is every `http` or `https` origin, up to ten times; on the web no redirect is followed and a redirecting response is a failed request. On the web the browser's cross-origin rules also apply, and a request the browser blocks is a failed request. A refused, blocked or failed request, or a response over the plugin's [response bound](#memory-and-response-bounds) — 4 MiB unless it declares its own — rejects.

`origins` limits one request to some of the origins the plugin may reach:

```ts
const response = await tx.fetch({
  url: "https://api.example.com/items",
  headers: { "x-api-key": key },
  origins: ["https://api.example.com"],
});
```

- It only narrows. Each entry is written as a `fetch` origin in the manifest is, and an origin the plugin did not declare is still refused when `origins` names it.
- The URL is checked before anything is sent and, on the desktop, so is every redirect. A URL or a redirect that leads elsewhere rejects with an error naming the origin, and nothing is sent there. On the web a redirect still fails.
- An empty list refuses every URL. Leave `origins` out to allow every origin the plugin may reach.
- The case of the host and a default port written out make no difference: `https://API.example.com:443` is `https://api.example.com`.
- An `origins` that is not an array, or an entry that is not an origin, rejects with a `TypeError`.

When a redirect changes origin, `tx` drops the `authorization`, `cookie` and `proxy-authorization` headers. Every other header goes along, because `tx` cannot know that one such as `x-api-key` holds a credential. Give a request that carries a credential in any other header that credential's own origin alone in `origins`, as above.

#### Streamed responses

A body worth showing before it has all arrived — a model's answer, a log, an event stream — can be asked for as a stream with `stream: true`. It needs nothing beyond the `fetch` declaration, and every rule above applies to it unchanged: the declared origins, `origins`, the redirects, what is sent, the browser's cross-origin rules, resolving whatever the status, and rejecting a request that is refused, blocked or fails before its headers arrive.

```ts
interface FetchStream {
  readonly status: number;
  readonly headers: Readonly<Record<string, string>>;
  readonly body: AsyncIterableIterator<FetchChunk>;
  readonly close: () => void;
}

interface FetchChunk {
  readonly bytes: Uint8Array;
  readonly text: string;
}
```

What `tx.fetch` resolves with follows from `stream`, and the declarations say so to the type checker:

| `stream` | Resolves with |
|---|---|
| `true` | a `FetchStream`, as soon as the status and headers arrive |
| absent or `false` | a `FetchResponse`, once the whole body has arrived |
| only known to be a `boolean` | either; narrow it, with `"body" in response` for instance, before using it |

A `stream` that is not a boolean rejects.

```ts
let answer = "";

const ask = async (question: string): Promise<void> => {
  const response = await tx.fetch({ url: "https://api.example.com/answer", method: "POST", body: question, stream: true });
  void tx.sleep(30_000).then(() => response.close());
  for await (const chunk of response.body) {
    answer += chunk.text;
  }
};
```

- Iterate `body` with `for await`. Each chunk holds between one byte and 64 KiB, and the bytes of all chunks, in order, are the body exactly as received. A chunk ends on a character boundary — a character split between network reads is held until the rest arrives — so `text`, its bytes decoded as UTF-8, never shows half a character; bytes that are not UTF-8, and an unfinished character at the end of the body, decode as U+FFFD.
- The loop ends once the server has ended the body and you have taken every chunk. A failure after the headers — the connection dropping, or a body that cannot be read — rejects the waiting or the next step with a message naming the request.
- `close()` closes the stream at once, whatever the server is doing: it drops the connection if one is open and discards every chunk not yet taken, even after the server has ended the body, and a step that was waiting, and every later one, finishes as if the body had ended. Leaving the loop between chunks — `break`, `return` or an exception — does the same. Once the loop has been given its end or a failure, `close()` does nothing, and calling it twice is harmless.
- A stream has no time bound: not on its length, its duration, or how long the server may go without sending. A loop waiting on a silent server cannot `break`, so to keep a time bound race a sleep against it and call `close()`, as above; a key that cancels does the same from `key`.
- What has arrived and you have not taken is held for you. Once 4 MiB or 256 chunks are held, `tx` stops reading from the connection until you have taken enough to bring both below that, so at most one more read passes a bound and the server is slowed to your pace; on the web the browser may hold more of its own, and slows the server only as far as it chooses. A body of any size can be read this way, however slowly. A stream paused like this closes as promptly as any other, and a server that gives up on it meanwhile has dropped the connection: once you take enough for `tx` to read on and find that, the chunks still held are discarded and the step rejects.
- While the screen is shown, chunks are paced by drawing: chunks that arrive before the description that followed the previous delivery has been drawn are held and delivered together, followed by one description, so a fast stream asks for at most one description per frame. Holding starts with the description that shows a chunk; until `tx` asks for it, more chunks already waiting may be delivered too. Other results waiting beside them share that description, as [Screens](#screens) describes.
- An open stream is closed when its plugin fails, is reloaded or exits, and, on the desktop, when the command it was opened in ends.
- A `FetchStream` is not plain data, so a provider cannot return one or pass one on; [provided capabilities](#provided-capabilities) stay calls and their results.

### listen

A plugin approved for `listen` accepts HTTP requests: a webhook receiver, a preview of a file being edited, a small API over its own data. Name an address and give a function; what it returns, or resolves with, is the answer:

```ts
tx.command(async (invocation) => {
  const listener = await tx.listen({
    address: "127.0.0.1:8080",
    answer: async (request) => {
      if (request.method !== "POST") {
        return { status: 405, headers: { allow: "POST" } };
      }
      let text = "";
      for await (const chunk of request.body) {
        text += chunk.text;
      }
      return { headers: { "content-type": "text/plain" }, body: `${text.length} characters` };
    },
  });
  invocation.out(`listening on ${listener.address}\n`);
  await listener.wait();
});
```

- **Addresses.** An address is an IP address and a port, such as `127.0.0.1:8080` or `[::1]:8080`, never a host name, and covers only itself: `0.0.0.0:8080` does not cover `127.0.0.1:8080`, and an IPv6 address accepts IPv6 connections only. Declare the addresses you know. `true` allows any, and only then may a call ask for port 0, a free port the system picks and `listener.address` tells.
- **Who can reach it.** A listener has no sign-in, no TLS and no limit on how often it is asked. Every program on the machine reaches a loopback address, and so does every web page open in a browser on it, so check the `host` and `origin` headers before acting on a request. Approval says beside each address whether only this machine or any machine that can reach it gets in.
- **The request.** `method` and `url`, its path and query, are exactly as sent; `headers` go by lower-case name, a repeated one joined with `, `, or with `; ` for `cookie`. `body` gives chunks as a [streamed response](#streamed-responses) does, and a client that sends faster than you read waits. You may leave a body unread. `answer` is called as soon as the headers are in, so a body cut short fails the loop reading it.
- **The answer.** Every member may be left out: `status` is then 200, `headers` none and `body` empty. A header given as an array is sent once for each value, which several cookies need. `tx` frames the body itself and ignores `connection`, `content-length`, `keep-alive`, `te`, `trailer`, `transfer-encoding` and `upgrade`; it adds no content type.
- **Streaming.** Give `body` an async iterable of strings, `Uint8Array`s or chunks, such as an async generator or the `body` of a `FetchStream`. The headers go out at once, each chunk as soon as you give it, and the next is asked for once the client has room. Do not change an array before the next chunk is asked for, or before `request.wait()` settles: `tx` reads it where it is.
- **Compression.** With `gzip: true`, `tx` compresses the body for a client whose `accept-encoding` allows gzip, sets `content-encoding`, and sends what each streamed chunk compresses to at once. It adds `accept-encoding` to `vary` for every client, and changes no other header, so an `etag`, a digest or a range must fit the compressed body. An answer that names its own `content-encoding` is sent as it is, and an empty text or array and an answer with status 204, 205 or 304 are never compressed.
- **A client that leaves.** `request.wait()` resolves with `"sent"` once the whole answer is handed to the system, or with `"left"` when the connection ends first. The body's iterator is then returned, which closes a `FetchStream`. A generator waiting at an `await` notices only once it continues, so race a long wait against `request.wait()`.
- **Failures.** An answer that throws, rejects or is not one `tx` can send becomes status 500 with an empty body, or a closed connection once the headers are out. The reason goes to standard error only, as `tx: <plugin> could not answer a <method> request: <message>`, and other requests go on. Headers over their bound fail only that answer; exceeding the bound on time or memory still fails the plugin and ends its listeners.
- **The end.** `close()` accepts nothing more and lets requests in progress finish, and `wait()` then resolves. A listener also ends when its plugin fails, is reloaded or exits, and when the command that opened it ends. On the web `tx.listen` is refused.

The demonstration marketplace's `serve` plugin serves a small page and a streamed answer. The plugin `notes` of the standard marketplace checks who asks and tells its readers of changes; [A complete example](#a-complete-example) explains it.

### Pictures from the network

`images` lets a plugin show pictures from the network in its image nodes, as [Remote images](#remote-images) describes, and gives nothing else: it does not let the plugin read what the server answers, which needs `fetch`. It takes `https` origins, with nothing after the host and port, and an `http` origin makes the manifest invalid. It also takes `true`, for a plugin that cannot know where its pictures will come from, such as one that shows whatever a message links to; `true` allows any `https` origin and changes nothing else.

Approval shows the two forms as it does for `fetch`. A list shows its origins:

```text
    images: load and show pictures from these origins
      https://img.example.com
```

`true` shows one plain line:

```text
    images: load and show pictures from any https address, including ones on your own machine and network
```

A wider declaration — another origin, or `true` in place of a list — withholds the plugin until you approve it, with the line marked `(new)`.

### exec

```ts
interface ExecRequest {
  program: string;
  args?: readonly string[];
  cwd?: string;
  stdin?: string | Uint8Array;
  attach?: boolean;
}
```

`tx.exec` runs a declared program, found by name on your `PATH`, directly and never through a shell, with the arguments exactly as given, in `cwd` or the directory `tx` was run from, with `stdin` as its standard input or an empty one: text is given as UTF-8, and a `Uint8Array` byte for byte, so a program that reads binary input gets exactly the bytes you pass. It runs with your permissions and environment, and approval says so. It resolves with `status` (`null` when a signal ended it), `stdout` and `stderr`, each collected up to 1 MiB and decoded as UTF-8, whatever the status; a program that cannot be found or started rejects. In a headless command, `attach: true` runs the program on the command's own standard streams instead, for programs that need the terminal; its `stdout` and `stderr` are then empty. `attach` outside a command, or together with `stdin`, is refused. `exec` is refused on the web.

```ts
interface Status {
  readonly state: string;
}

const isStatus = (value: unknown): value is Status =>
  typeof value === "object" && value !== null && "state" in value && typeof value.state === "string";

tx.command(async (invocation: Invocation): Promise<number> => {
  const response = await tx.fetch({
    url: "https://api.example.com/status",
    headers: { accept: "application/json" },
  });
  const parsed: unknown = JSON.parse(response.text);
  if (response.status !== 200 || !isStatus(parsed)) {
    invocation.err(`deploy: the service answered ${response.status}\n`);
    return 1;
  }
  const head = await tx.exec({ program: "git", args: ["rev-parse", "--short", "HEAD"], cwd: invocation.cwd });
  if (head.status !== 0) {
    invocation.err(head.stderr);
    return 1;
  }
  invocation.out(`${head.stdout.trim()} ${parsed.state}\n`);
  return 0;
});
```

Approving `exec` of a general-purpose program approves whatever that program can do as you; `tx` cannot narrow it and only says so.

#### Running programs

```ts
interface SpawnRequest {
  program: string;
  args?: readonly string[];
  cwd?: string;
}

interface Spawned {
  readonly write: (data: string | Uint8Array) => Promise<void>;
  readonly close: () => void;
  readonly kill: () => void;
  readonly wait: () => Promise<ExecResult>;
}
```

`tx.spawn` starts a declared program the way `tx.exec` runs one and resolves with a handle once it has started, so you can feed it its standard input in pieces while it runs, such as samples to an encoder as you produce them. It needs nothing beyond `exec`: the program must be in your `exec` list, it is refused wherever `tx.exec` is, the web included, and approval says nothing more for it. A program that cannot be found or started rejects. There is no `stdin` or `attach`: input goes through the handle, and a spawned program is never attached to the terminal.

- `write(data)` gives the program text as UTF-8 and a `Uint8Array` byte for byte, in the order you call it, awaited or not, and resolves once the data is written to the program's standard input, not once the program has read it. It rejects after `close()`, once the program no longer reads its standard input — it ended, was killed or closed it — and when the writes not yet fully written to its standard input would pass 4 MiB, each counting as at least one byte and counting whole until it completes, so a write blocked behind a program that reads slowly holds its whole length; the program keeps running then, so await writes to pace a program that reads slowly. An empty write writes nothing and resolves unless you closed the input, killed the program, it has ended, an earlier write failed because it stopped reading, or the 4 MiB bound is reached.
- `close()` closes the program's standard input after everything you wrote before it, which is how most programs learn their input has ended. `kill()` ends the program and its process group at once. Neither fails, and both do nothing once done or once the program has ended.
- `wait()` resolves once the program has ended, with `status` (`null` when a signal ended it, `kill()` included), `stdout` and `stderr`, collected as `tx.exec` collects them; you need not `close()` first, and every call returns the same promise. Output over 1 MiB on either stream ends the program and makes `wait()` reject. Output is given only by `wait()`; it is not streamed while the program runs. `tx` holds an ended program's output until `wait()` settles or the plugin ends, so a plugin that starts many programs should `wait()` for each; once it has settled, `write()` rejects as for an ended program.
- A program ends with its plugin: when the plugin fails, is reloaded with F8 or exits, or the command it was started in ends, it is killed with its process group. For a plugin given the [stop notice](#stopping), that happens when the stop ends, so a handler can still feed a program and await it. Only `tx` itself being killed or crashing can leave one running. A command ends when the value it returns settles, or when it hands over to its screen, and that ends its programs; to keep a program's output, await `wait()` before returning. A handle kept past that still answers: `write()` rejects, and `wait()` resolves with `status` `null` unless the program had already ended.
- A handle is not plain data, so it cannot be passed to another plugin.

```ts
tx.command(async (invocation: Invocation): Promise<number> => {
  const counter = await tx.spawn({ program: "wc", args: ["-c"] });
  for (const piece of ["one ", "two ", "three"]) {
    await counter.write(piece);
  }
  counter.close();
  const counted = await counter.wait();
  invocation.out(counted.stdout);
  return counted.status ?? 1;
});
```

### Audio

```ts
type AudioRequest =
  | { format: "wav"; data?: Uint8Array }
  | { format: "pcm"; encoding: "s16le" | "f32le"; rate: number; channels: number; data?: Uint8Array };

interface Playback {
  readonly write: (bytes: Uint8Array) => Promise<void>;
  readonly close: () => void;
  readonly stop: () => void;
  readonly wait: () => Promise<"ended" | "stopped">;
}
```

`tx.audio.play` plays sound on your system's default output device, declared as `"audio": true` and approved as `audio: play sound`. It takes a WAV file — integer samples of 8, 16, 24 or 32 bits, or float samples of 32 bits — or raw PCM: interleaved little-endian samples with no header, as `s16le` or `f32le`, at a `rate` from 1,000 to 384,000 samples a second and with 1 to 8 `channels`. Give the whole sound as `data`, or leave it out and write it through the handle as you produce it. `play` resolves with the handle once the playback has started, and rejects when your default output device cannot be opened (`tx` does not fall back to another), when `data` cannot be decoded or ends early — before the WAV header or the samples it declares are complete, or part-way through a frame — and with a `TypeError` for a malformed request. A WAV file streamed before its length is known, such as speech from a service or `ffmpeg` writing to a pipe, gives a data size of 0 or 0xFFFFFFFF: its samples then run to the end of the input, until `close()`, whatever its RIFF length says, and must still end on a whole frame. Otherwise a chunk after the samples that runs past the RIFF length is refused, and anything after that length is ignored. Several playbacks play at once, mixed, each converted to the device's rate.

- `write(bytes)` gives the playback more of its data, in order, split anywhere, a sample or the WAV header included, and resolves once the data is queued to play, not once it has played. It rejects after `close()`, once the playback has ended or been stopped, when the data cannot be decoded, which stops the playback, and when the data queued and not yet played would pass 32 MiB, each write counting whole until it has played; the playback keeps playing then. Awaiting a write does not wait for the sound, so a plugin that produces sound faster than it plays paces itself.
- `close()` ends the input: the playback ends once everything written has played, or stops when what was written ends early. `stop()` silences it at once. Neither fails, and both do nothing once done or once the playback has ended.
- `wait()` resolves with `"ended"` once the input was closed and everything has played, or `"stopped"` when it was stopped, could not decode what was written, was closed with input that ended early, lost its output device, or ended with its plugin; every call returns the same promise. Once it has settled, `tx` holds nothing more for the playback and `write()` rejects.
- A playback ends with its plugin exactly as a [spawned program](#running-programs) does: when the plugin fails, is reloaded or exits, or the command it was started in ends, and for a plugin given the [stop notice](#stopping) when the stop ends. A command that plays a sound awaits `wait()` before returning. A handle kept past that still answers: `write()` rejects and `wait()` resolves with `"stopped"` unless the playback had already ended.
- A handle is not plain data, so it cannot be passed to another plugin.

The desktop opens the output device at the first `play` of any plugin that streams its sound, leaving out `data`, or gives whole `data` that holds samples, and closes it once the last playback has ended. A streaming `play` opens the device before it resolves, so it can reject even if you never write to the handle. Every plugin plays through that one device, mixed, so two plugins can play at once even on a device that takes one stream at a time, but your playbacks stay yours: ending your plugin stops only them. `play` opens the device, when the playback needs it, without holding up your plugin, so a slow sound system does not count against your plugin's run; if your plugin ends meanwhile, nothing plays and `wait()` gives `"stopped"`. Whole `data` with no samples opens no device and ends at once, with `"ended"`. When the device fails or is disconnected, every plugin's playbacks on it stop, and the next `play` that needs it opens it again, once the system has released the old one.

On the web, sound plays through the browser's Web Audio, in one audio context for your plugin that the first `play` opens and that closes once the last playback has ended; if the browser stops it, its playbacks stop and the next `play` opens a new one. A browser plays sound only once the page has been clicked or a key pressed on it, so until then `play` rejects at once and says so; start sound from a key or a click, or show the error and let the user try again. Answering the approval request with a key counts. A browser that offers no Web Audio refuses `tx.audio` as a capability the target does not provide.

```ts
tx.command(async (): Promise<number> => {
  const rate = 48_000;
  const samples = new Int16Array(rate / 2);
  for (const [index] of samples.entries()) {
    samples[index] = Math.round(Math.sin((2 * Math.PI * 440 * index) / rate) * 8_000);
  }
  const tone = await tx.audio.play({ format: "pcm", encoding: "s16le", rate, channels: 1 });
  await tone.write(new Uint8Array(samples.buffer));
  tone.close();
  return (await tone.wait()) === "ended" ? 0 : 1;
});
```

### The plugins capability

`tx.plugins.list()` resolves with every plugin that owns its name — `name`, `marketplace`, `description` when it has one, and `entry`, which is `false` for a plugin with only a [browser module](#browser-modules) — in marketplace order and then manifest order, without loading any of them. `tx.plugins.open(name)` opens that plugin's screen in place of the caller's, as you opening it would, with no arguments; it never runs the plugin's command. It is honoured only while the caller's screen is shown and answering a key you pressed or an event that key caused, never a [pointer](#pointer) event, and the opened plugin learns nothing from the caller and acts with its own approved access. A withheld or failing plugin opens as its approval request or diagnostic, and a name no plugin owns is refused. This is what a launcher needs; `plugins/launcher/index.ts`, the [standard marketplace](#the-standard-marketplace)'s, is one built on a `select` node, and `plugins/demo/launcher.ts` one that draws its own rows.

### The marketplaces capability

`tx.marketplaces.list()` resolves with every installed marketplace in name order, a refused or broken one included:

| Member | What it is |
|---|---|
| `name` | The marketplace's name |
| `live` | `true` for a local directory, `false` for a clone |
| `commit` | The full hash of the commit installed; absent for a live one |
| `manifest` | Its `.tx/config.json` as parsed, with members `tx` does not define; absent when it cannot be read. For a clone it is the one committed |
| `withheld` | The names of its plugins that would not run now, for want of approval or because something they use cannot run. A plugin hidden by another of the same name is not listed |
| `blocked` | Those in `withheld` that do not wait for their own approval, each a `plugin` and the `problem` that keeps it from running. A plugin that waits for its own approval is not listed, whatever else is missing too: approve it first. A `tx` up to 3.10.0 does not give it |
| `withheldWeb` | Its other plugins whose [browser module](#browser-modules) should not be served now, each a `plugin` and the `problem`. There is no `problem` while the module's own approval is missing, whatever else is missing too: approve it first. A `tx` up to 3.7.0 does not give it |
| `problem` | Why it is refused or broken, when it is |

`tx.marketplaces.read({ marketplace, path, commit })` resolves with one file as a `Uint8Array`:

```ts
const [first] = await tx.marketplaces.list();
if (first !== undefined) {
  const file = { marketplace: first.name, path: "docs/guide.md" };
  const bytes = await tx.marketplaces.read(file);
}
```

- `path` is relative to the marketplace's root: parts joined by `/`, none of them empty, `.` or `..`, the first not `.git`, with no NUL and no line break. Links are followed as long as they lead to a file inside the marketplace and outside its `.git`.
- A clone is read as committed, never from its working tree, so one commit and path always give the same bytes. Leave `commit` out for the commit installed, or give the full lower-case hash of one that is [still kept](#the-data-directory): a page or a view that began before an update can go on reading the commit it began with. Any other commit is refused, even one the clone happens to hold.
- A live marketplace is read as it is at that moment, and a `commit` given for one is refused.
- Nothing is ever fetched. A file that a [reduced retrieval](#sources) left out is refused with an error naming `tx marketplace add --full`.

`tx.marketplaces.module({ marketplace, path, commit })` reads one file by the same rules and resolves with it as JavaScript a browser runs, `code`, and what it imports, `imports`. It is how a plugin that serves pages gets the [browser modules](#browser-modules) other plugins declare; leave out those of a plugin `withheld` or `withheldWeb` names. A manifest may write a path with `.` parts, such as `./clock.ts`, which `module` and `read` refuse, so drop those parts from a declared path first:

```ts
const compiled = await tx.marketplaces.module({ marketplace: "tools", path: "clock.ts" });
if ("problem" in compiled) {
  report(compiled.problem, compiled.line, compiled.column);
} else {
  serve(compiled.code, compiled.imports);
}
```

- `.ts` and `.mts` lose their types. `.tsx` has its JSX compiled as well, importing from `react/jsx-runtime`, or from `<source>/jsx-runtime` when the file has a `@jsxImportSource <source>` comment; a `key` after spread attributes imports `createElement` from `react` or that source. No comment selects another runtime. `.js` and `.mjs` come back unchanged. Any other extension is refused.
- `imports` has one element per import left in the code: `specifier`, `dynamic` (`true` for `import()`), and `line` and `column` of the specifier in the file as written, counted from 1 with the column in UTF-16 units. Imports that compiling JSX added come last and have no position. An `import()` of anything but a string or a template without substitutions is left out, and so is an import only of types.
- Specifiers are never resolved or rewritten. Where `react` or `./digits.ts` lives is for the page's server to say, with an import map or an address of its own; a relative one is relative to the `path` you asked for.
- A file that does not parse, is not UTF-8 or nests more than 10,000 brackets resolves with `problem` and `file`, and `line` and `column` where they are known. A file that cannot be read rejects, as `read` does.
- Compiling happens beside your plugin and does not count against its [bound](#bounds-and-failures) on one run.

`tx.marketplaces.update(name)` updates one cloned marketplace by the rules of [`tx update`](#update-what-is-installed), and nothing else: not another marketplace, and never `tx` itself.

```ts
const { commit, moved, detail } = await tx.marketplaces.update("tools");
```

- `commit` is the full hash of the commit installed afterwards, and `moved` says whether that is another one than before. `detail`, when there is any, is one line about the result, such as plugins now withheld until you approve them. An update approves nothing.
- It rejects when `tx update` would report the marketplace as blocked or failed, and for a live marketplace or a name not installed. The checkout then stays at its installed commit, and commits it held earlier may [expire](#the-data-directory) as after any update.
- Updates run one at a time in the order asked for. A call rejects, rather than waits, when another process is updating or removing the marketplace as its turn comes.
- When your plugin ends before the checkout begins to move, the marketplace stays as it was. A move that has begun is finished, even when `tx` exits.
- Plugins already running keep running what they started with, so list again to see what changed.

An error, a `detail` or a `problem` never tells where a marketplace came from, what Git printed, or an absolute path. The approval covers every installed marketplace, private ones included, and updating them too. `plugins/demo/installed.ts` lists what is installed, updates it and shows the modules it declares.

### The home screen

`tx` has no home screen of its own. A plugin claims it with `"home": true` and an `entry`; the first claim wins, taking marketplaces in name order and plugins in manifest order, and `tx marketplace list` says which plugin has it. The plugin with the home screen is an ordinary plugin: approved, withheld and isolated like any other, and when it is withheld or failing the home screen shows that rather than falling through to the next claim. With no claim, `tx` opens on a notice saying so and how to open a plugin by name; on the desktop it also names `tx marketplace add fx/tx`, which adds the launcher of the [standard marketplace](#the-standard-marketplace). `tx` with no arguments opens the home screen, and F9 returns to it.

### Desktop and web

The API is the same object on both. On the web, `exec` is refused, `tx.spawn` with it, `tx.marketplaces` is refused because a deployment has no installed marketplaces to read or update, `tx.audio` plays only once the page has been clicked or a key pressed on it, commands and `tx.grid.print` do not exist, `fetch` follows no redirect and is subject to cross-origin rules, memory is not bounded, F10 does nothing, a browser may take Ctrl+Shift+C before `tx` sees it, a paste comes from the browser's paste event rather than a read of the clipboard, and `TX_IGNORE_COMPATIBILITY` has no effect. Stored values live in the browser's IndexedDB and approvals in its local storage, apart for each deployment. A key the browser does not count as a user activation, such as Escape, opens no address with `tx.browse`. Everything else, the clipboard included, behaves as on the desktop.

## Theming

A plugin names what a piece of text is, and the theme decides how it looks. Write one of these into a `text`, `row`, `col` or `box` node's `variable`, or a grid cell's:

| Variable | Names | Default theme |
|---|---|---|
| `chrome` | Frames, titles, dividers, key hints, prompts | dimmed |
| `content` | A surface's own text | foreground |
| `cursor` | The bar marking the active row | inverted |
| `marker` | A glyph that annotates a row | dimmed |
| `muted` | De-emphasized content | dimmed |
| `strong` | Emphasized content | bold |
| `positive` | A good state | green |
| `caution` | A state that needs attention | yellow |
| `danger` | A bad state | red |

The default theme is greyscale, a dark canvas and light text with dimmed, bold and inverted forms, except for state: `positive`, `caution` and `danger` have a colour each. There is one theme in `tx` 3.0.0; a plugin cannot change it, read what a variable resolves to, or restyle anything but its own nodes. A variable `tx` does not know is drawn as `content`. For colours that mean nothing as a role, such as a chart or a mark, set `fg`, `bg` and `bold` on your own nodes; those do not follow the theme.

The three state colours are chosen to stay apart from each other and from normal text for people with colour vision deficiency. Do not rely on colour alone: some people see no colour, and a terminal may show none. Say the state in words too, such as `down` or `failed`.

On the cursor bar every variable takes the dark colour of the bar's text, because the variables' own colours are not legible there. So `muted`, `chrome` and `marker` are not dimmed on the bar; `strong` is still bold. The nearest background decides: the node's own `bg`, or else the background of the closest node around it that has one. That holds also for a node that inherits the role. So a node on the bar that names another variable and has another `bg` keeps that variable's colour, and a node whose own `bg` is the bar's colour gets the dark text wherever it is. The placeholder of an image that cannot be shown is drawn as `muted` on the image's nearest background, so it is dark on the bar too.

Text that takes its colour from `cursor`, named or inherited, gets the dark or the light text on any other background, whichever is easier to read there. On a background of medium brightness neither may be easy to read, so set `fg` there yourself. An `fg` you set is always drawn as it is. One bar has light text: the active row of a `select` or `grid-select` whose nearest background has the bar's colour. It is drawn with the two colours of the bar exchanged, so it stays visible. On any other background it is the usual bar.

Text a command prints through [`tx.grid.print`](#grids-and-printing) carries the terminal's own attributes. Whether it carries hues is decided by `tx`, in this order: the request's `colour` member when it is exactly `true` or `false`; `NO_COLOR` set to anything; `FORCE_COLOR` (`0` or `false` off, anything else on); `TERM=dumb`; standard output not being a terminal. A plugin never learns the outcome.

## Select and input

`tx` draws two dialogs for plugins: a `select`, single-choice unless a column is `multiple`, and a one-field text `input`. Each comes in two forms that behave identically: a promise a screen awaits, and a node a screen places in its own description.

```ts
interface SelectRequest<T> {
  readonly message: string;
  readonly options: readonly SelectOption<T>[];
  readonly headers?: readonly string[];
  readonly filter?: "typed" | "always";
  readonly expand?: "enter" | "tab";
  readonly multiple?: boolean;
}
```

An option carries a `value` of your own and exactly one of a `label` or a list of `cells`; every option of one column uses the same one. Cells align into fields shared by the column, under optional `headers` of the same number. An option with `fields` (text fields with a `name`, a `message` and an optional `initialValue`) collects those values when chosen, one at a time. An option with a `dialog` — a nested request or a single text field — opens it as a column to the right. In a column with `multiple: true`, Space ticks the active option, and `selected: true` opens one ticked.

The result carries the completing option's `value`, the collected `values` keyed by field name, and `selected`: every ticked value across the columns opened, or the completing value alone when nothing is ticked. `tx.select` resolves `undefined` when cancelled; `tx.input` resolves with the text exactly as entered, the empty string included, or `undefined` when cancelled.

The keys: Up, Down, Home, End, Page Up and Page Down move; Enter takes an option, or opens its sub-dialog; Right opens a sub-dialog and Left closes one (with `expand: "tab"`, Tab and Shift+Tab open and Enter always takes); typing always filters, by case-insensitive terms matched against labels or individual cells, and `filter: "always"` shows the filter before anything is typed; Backspace edits; Ctrl+V, Ctrl+Shift+V and Shift+Insert, or on the web any paste the page receives, paste ([Paste](#paste)), with control characters, line breaks included, left out; Escape closes a sub-dialog or cancels, and is the only cancel key. A request with no options, an option with both or neither of `label` and `cells`, mixed shapes in a column, mismatched cell or header counts, an empty or repeating field list, `selected` outside a `multiple` column, or anything that is not plain data is rejected before anything is drawn. Option values cross as copies, so a result's values are equal to yours, not the same objects.

### Asking and waiting

`tx.select`, `tx.input` and `tx.grid.select` show the dialog over the plugin's screen and take its keys until it settles; the screen is described again afterwards. They are available to the screen being shown only: refused in a command, while answering another plugin's call, and while another such dialog is open.

```ts
let branch = "main";
let message = "";
let problem = "";

const choose = async (): Promise<void> => {
  const picked = await tx.select({
    message: "Which branch?",
    options: [
      { label: "main", value: "main" },
      { label: "release/1.4", value: "release/1.4" },
      { label: "Other…", value: "other", fields: [{ type: "text", name: "branch", message: "Branch" }] },
    ],
  });
  if (picked === undefined) {
    return;
  }
  branch = picked.values["branch"] ?? picked.value;
  const typed = await tx.input({ message: "Commit message", initialValue: message });
  if (typed !== undefined) {
    message = typed;
  }
};

tx.mount({
  view: (): Node => ({
    type: "col",
    children: [
      { type: "text", text: `${branch}: ${message}` },
      { type: "text", text: problem, variable: "danger" },
      { type: "text", text: "b choose a branch", variable: "chrome" },
    ],
  }),
  key: (pressed: Key): void => {
    if (pressed.key === "b") {
      choose().catch((error: unknown) => {
        problem = String(error);
      });
    }
  },
});
```

### Dialog nodes

A screen that is more than one question places the dialog in its description instead, as a `select` or `input` node with an `id` and the same `request`. Mark it `focus: true` to give it the keys; an unfocused node draws the same rows and answers nothing. It reports once, through `event`, as `{ id, type: "submit", result }` with exactly what the promise would resolve with, or `{ id, type: "cancel" }`. `tx` keeps a node's state (filter, cursor, ticks, open columns, entered text) for as long as descriptions carry a node of the same type and `id` with an equal request; a new `id` or a different request starts a fresh dialog, which is how you ask again. `keyHints: false` drops the hint line, and `width` and `height` bound the node. A focused select consumes Up, Down, Home, End, Page Up, Page Down, Left, Right, Enter, Escape, Backspace, printable input and paste (and Tab and Shift+Tab under the Tab binding); a focused input consumes Enter, Escape, Backspace, printable input and paste. Everything else, function keys and Ctrl combinations other than the paste shortcuts included, reaches `key`.

```ts
const request: SelectRequest<string> = {
  message: "Which hosts?",
  multiple: true,
  options: [
    { label: "alpha", value: "alpha" },
    { label: "beta", value: "beta", selected: true },
    { label: "gamma", value: "gamma" },
  ],
};

let round = 0;
let chosen: readonly string[] = [];

tx.mount({
  view: (): Node => ({
    type: "row",
    gap: 2,
    children: [
      { type: "select", id: `hosts-${round}`, request, focus: true, width: 30 },
      { type: "text", text: chosen.length === 0 ? "nothing chosen" : chosen.join(", "), grow: true },
    ],
  }),
  event: (happened: NodeEvent): void => {
    if (happened.type === "submit") {
      chosen = (happened.result as SelectResult<string>).selected;
    }
    round += 1;
  },
});
```

`plugins/demo/dialogs.ts` exercises every form, including nested columns, cells with headers, collected fields and ticks.

## Grids and printing

A grid lays text out in aligned cells, as a static `grid` node, a driven `grid-select` node or `tx.grid.select`, or lines a command prints with `tx.grid.print`. All three measure the same cells the same way and need no capability.

```ts
interface GridContent {
  readonly layout?: "table" | "flow";
  readonly headers?: readonly string[];
  readonly rows: readonly GridRow[];
  readonly empty?: string;
  readonly summary?: string;
}
```

A row is a list of cells, each a string or `{ text, variable?, align? }`. A **table**, the default, aligns each column to its widest cell, separates columns by two cells, draws `headers` once above as `strong`, `empty` in place of no rows, and `summary` below after a blank line as `muted`; `align: "end"` pads a cell at its start, for numbers. A **flow** places the cells of every row, in order, into as many equal columns as the width affords, reading down before across, and ignores headers and alignment. Control characters are removed from every string, an empty cell shows `—`, a short row is padded, and the grid never adds trailing whitespace. A static grid answers no keys and does not scroll; a table is cut off at the edge of its space, and a flow lays out against the width it has.

`tx.grid.print(request)` writes the same lines to a command's standard output, against the terminal's width or 80 columns when that is unknown, identically to a terminal or a pipe apart from hues, and with no cursor movement or screen clearing. It is refused outside a command. A `colour` member of exactly `true` or `false` is your request for or against hues, weighed as [Theming](#theming) describes.

```ts
type State = "up" | "down";

interface Host {
  readonly name: string;
  readonly state: State;
  readonly load: string;
}

const hosts: readonly Host[] = [
  { name: "alpha", state: "up", load: "0.42" },
  { name: "beta", state: "down", load: "" },
  { name: "gamma", state: "up", load: "12.07" },
];

const roles: Readonly<Record<State, ThemeVariable>> = { up: "positive", down: "danger" };

const fleet: GridContent = {
  headers: ["host", "state", "load"],
  rows: hosts.map((host): GridRow => [
    host.name,
    { text: host.state, variable: roles[host.state] },
    { text: host.load, align: "end" },
  ]),
  empty: "No hosts.",
  summary: `${hosts.length} hosts`,
};

tx.mount({ view: (): Node => ({ type: "grid", ...fleet }) });

tx.command((invocation: Invocation): number | undefined => {
  if (invocation.args[0] !== "list") {
    invocation.open(invocation.args);
    return undefined;
  }
  if (invocation.args.includes("--no-colour")) {
    tx.grid.print({ ...fleet, colour: false });
  } else {
    tx.grid.print(fleet);
  }
  return 0;
});
```

### Driven grids

A driven grid is a select over rows: movement, filtering, the viewport and cancellation are the select's. Each row carries its `cells`, the `value` that identifies it, and optionally its own `actions`, which open as a column when the row is taken. The selection carries the row's `value` and, when the row offered actions, the chosen `action`. A row that offers none — no `actions`, or an empty list — resolves on its own and its selection has no `action` key, so test with `"action" in selection`, since an action's value may itself be `undefined`. A cell's `variable` and `align` do not survive into a driven grid; put a row's state in its text.

```ts
type Action = "connect" | "logs";

let outcome = "g picks a host";

const pick = async (): Promise<void> => {
  const chosen = await tx.grid.select<string, Action>({
    message: "Hosts",
    headers: ["host", "state"],
    rows: [
      {
        cells: ["alpha", "up"],
        value: "alpha",
        actions: [
          { label: "connect", value: "connect" },
          { label: "open logs", value: "logs" },
        ],
      },
      { cells: ["beta", "down"], value: "beta", actions: [{ label: "open logs", value: "logs" }] },
      { cells: ["gamma", "retired"], value: "gamma" },
    ],
  });
  if (chosen === undefined) {
    outcome = "cancelled";
  } else if ("action" in chosen) {
    outcome = `${String(chosen.action)} ${chosen.value}`;
  } else {
    outcome = `picked ${chosen.value}`;
  }
};

tx.mount({
  view: (): Node => ({ type: "text", text: outcome }),
  key: (pressed: Key): void => {
    if (pressed.key === "g") {
      pick().catch((error: unknown) => {
        outcome = String(error);
      });
    }
  },
});
```

The `grid-select` node takes `id`, `request`, `focus`, `keyHints` and sizing, and reports through `event` exactly as a select node does, with the selection as `result`. The grid runs nothing itself; act on a selection with [`exec`](#exec) if that is what it means. `plugins/demo/grid.ts` shows all three forms, and `tx demo print fleet` prints one.

## Provided capabilities

Plugins build on each other without sharing code or state: one plugin provides named functions, and others declare that they use it and call them through `tx`. A client for a service, a shared data source or a sign-in helper is written once and used by many.

The provider declares `provides` with the version of what it offers, and calls `tx.provide` once while its entry module evaluates. A plugin that declares `provides` without calling `tx.provide`, or calls it without declaring, fails. A provider is named by its plugin name and provides one set of functions; to offer two things, offer two plugins. Each function receives a `Call` first, carrying the identity of the plugin calling — `call.caller.marketplace` and `call.caller.plugin`, supplied by `tx` and impossible for a caller to set — then the caller's arguments:

```ts
const notes = async (): Promise<string[]> => {
  const stored = await tx.storage.read("notes");
  if (!Array.isArray(stored)) {
    return [];
  }
  return stored.filter((note): note is string => typeof note === "string");
};

tx.provide({
  list: async (_call: Call): Promise<string[]> => notes(),
  add: async (call: Call, text: string): Promise<number> => {
    const kept = [...(await notes()), `${text} (from ${call.caller.plugin})`];
    await tx.storage.write("notes", kept);
    return kept.length;
  },
});
```

The user declares `uses`, mapping the provider's name to the range of `provides` versions it accepts, and calls `tx.use<T>(name)`, describing the provider's functions without the `Call` and returning promises:

```ts
interface Store {
  readonly list: () => Promise<string[]>;
  readonly add: (text: string) => Promise<number>;
}

const store = tx.use<Store>("store");

tx.command(async (invocation: Invocation): Promise<number> => {
  const text = invocation.args.join(" ");
  if (text === "") {
    for (const note of await store.list()) {
      invocation.out(`${note}\n`);
    }
    return 0;
  }
  invocation.out(`${await store.add(text)} notes\n`);
  return 0;
});
```

```json
{
  "tx": "^3.0.0",
  "plugins": [
    {
      "name": "store",
      "entry": "store/index.ts",
      "description": "Keeps notes for other plugins",
      "provides": { "version": "1.0.0" },
      "capabilities": { "storage": true }
    },
    {
      "name": "jot",
      "entry": "jot/index.ts",
      "description": "Writes notes through store",
      "uses": { "store": "^1.0.0" }
    }
  ]
}
```

`jot` declares no capability of its own: `store` stores under its own approval, and `jot` receives results and nothing else. Calling `tx.storage` from `jot` would be refused. Approving `jot` shows `store`, the marketplace it comes from, and that it can keep values.

The rules of a call:

- **Declared names only.** `tx.use` with a name the manifest's `uses` does not declare is refused with an error naming it. What it returns has a function for every name except `then`, which reads as `undefined` so the value can be awaited; a provider function named `then` cannot be called through `tx.use`. A call to a function the provider does not offer rejects, naming it.
- **A provider with no `entry`.** A plugin with only a [browser module](#browser-modules) may declare `provides`, and its version then describes what that module exports. It satisfies a `uses`, so your plugin runs, but every call rejects with `tx.use is refused: clock declares no entry, so it offers no functions here`, before any other reason, while the entry module evaluates and during a stop too.
- **Plain data, copied.** Arguments and results must be plain data — `null`, booleans, finite numbers, strings, and arrays and plain objects of these — and cross as copies. A function, a class instance, `undefined` as or inside an argument, negative zero, a structure that contains itself, or a string with an unpaired surrogate makes the call reject. A provider whose function returns nothing resolves the caller's promise with `undefined`. The arguments of one call, taken together, and its result are each at most 1 MiB as JSON text, and each argument and the result nest at most 64 levels of arrays and objects.
- **After the entry module.** A call made while the calling plugin's entry module is still evaluating is delivered once evaluation finishes, so start calls at the top level but await them in a command, a key, an event or a continuation. If the entry module awaits such a call and so cannot finish, every undelivered call rejects with `tx.use is answered only after the plugin's entry module has evaluated` and evaluation continues; an entry module that still cannot finish fails to load.
- **One instance, in order.** A provider that is not running is loaded when a call first reaches it, in its own isolate, and every caller reaches the same instance as the provider's own screen and command do. Calls are delivered in the order made, and a call lasts until the provider's returned value settles. A provider answering a call is not answering a key or showing a screen: the clipboard is refused to it, and so are `tx.select`, `tx.input` and `tx.grid.select`. It may return description nodes as data for the caller to place in its own screen.
- **Failures are contained.** A provider function that throws or rejects rejects the caller's promise with the provider's message; the caller keeps running. When the provider itself fails, every waiting call rejects, and the next call starts it afresh. Reloading a plugin with F8 also starts afresh the providers it uses, directly or through others, so an edited provider takes effect; until the stop that ends them is over, they go on answering calls.
- **Satisfied from manifests.** Who provides what is decided from manifests alone, without loading anything. A plugin does not run while something it uses cannot: no installed plugin owns the name, the owner declares no `provides`, its version is outside the range, it is withheld or refused, or the declarations form a cycle. The diagnostic names the plugin needed, the range asked for, what was found and the remedy. `tx` never installs, updates or approves anything to satisfy a `uses`, and `remove` reports the plugins left without their provider. A provider only the [browser module](#browser-modules) needs belongs in `webUses`, which `tx.use` does not read and which never keeps a plugin from running.

A provider's `version` is its promise to callers: release a change that breaks them as a new major version. The provider's type declarations are its author's to publish and its users' to copy; `tx` does not check that they match. A provider cannot push to callers: there are only calls and their results. `plugins/demo/words.ts` and `plugins/demo/wordcount.ts` are a working pair.

## Web faces

A *face* is a plugin's [browser module](#browser-modules) shown as a web page. The plugin `web` of the [standard marketplace](#the-standard-marketplace) serves faces, straight from the marketplaces you have installed. There is no build step. [Web Faces](../specs/web-faces/) has every rule.

### Serve faces

```sh
tx marketplace add fx/tx
tx web
```

`tx web` prints the address it serves, `http://127.0.0.1:7350/` unless you give another, and runs until you press Ctrl-C.

| Option | What it does |
|---|---|
| `--listen <ip:port>` | Serve on this address. Port 0 picks a free one. |
| `--host <name>` | Also answer requests for this host name. Give it once for each name. |

`tx web` has more commands: [`credential`](#credentials) and [`hook`](#update-on-a-push) set up a server, and [`types`](#type-check-a-face) prints declarations to check a face against.

- `/` leads to the first plugin with a face that declares `home`: the launcher of the standard marketplace, unless a plugin of a marketplace whose name sorts before it claims `home` too. With none, it lists the faces.
- `/photos` is the face of a plugin `photos`, and `/photos/album/2026` the same face with the arguments `album` and `2026`.
- Ctrl+K, or ⌘K on a Mac, opens a palette in every face. It lists the [commands](#plugins-and-commands) of the open face, and then all plugins with a face. Type to narrow both, move with Up and Down, press Enter or click to choose, and Escape to close it. It works in a face that failed too. A face that uses the key itself keeps it.
- An approval, a removal or an update counts within 2 seconds, with no restart. Only a new version of `web` itself needs `tx web` to be started again.
- The open page of a face goes on with the version it was loaded with. After an update of its plugin, or of a plugin whose face it uses, it shows a notice with a button that loads it again, and so it does when one of them is no longer served. It never loads itself again, so nothing you typed is lost. A hidden page shows the notice when you come back to it. Edits in a local directory are not announced.
- A plugin that is withheld, refused or asks for `sandbox` has a page that says so instead of its face. When the plugin cannot run because something in its `uses` is missing, too old, refused or not approved, the page gives the reason and the remedy. It names `tx marketplace approve` only where an approval is what is missing. A `tx` up to 3.10.0 does not give the reason, so there the page points to `tx marketplace list`.
- So has a plugin whose face alone is held back, because something in its [`webUses`](#share-components) is missing or not approved. The page says what is missing, or which `tx marketplace approve` to run, and that `tx <plugin>` is not affected when the plugin has an `entry`.

### Write a face

A face is a module that exports a React component by default. Start with a directory like this:

```text
my-faces/
  .tx/config.json
  counter/face.tsx
  counter/face.css
```

```json
{
  "plugins": [
    {
      "name": "counter",
      "description": "Counts what you press",
      "web": { "module": "counter/face.tsx", "styles": ["counter/face.css"] }
    }
  ]
}
```

```tsx
import { useState } from "react";

const Counter = ({ args }: { readonly args: readonly string[] }) => {
  const [count, setCount] = useState(0);
  const [name = "nothing"] = args;
  return (
    <main className="counter">
      <h1>Counting {name}</h1>
      <button type="button" onClick={() => setCount(count + 1)}>
        {count}
      </button>
    </main>
  );
};

export default Counter;
```

```css
.counter {
  padding: 2rem;
  color: var(--tx-foreground);
  background: var(--tx-background);
}
```

Add the directory and open <http://127.0.0.1:7350/counter/apples> with `tx web` running:

```sh
tx marketplace add ./my-faces
```

A local directory is served as it is on disk: edit a file and load the page again.

- **Arguments.** `args` holds the parts of the address after the plugin's name, decoded. Arguments prove nothing about who opened the page, so show what they name rather than act on it.
- **Imports.** A face may import `react`, `react/jsx-runtime`, `react-dom`, `react-dom/client`, `tx:web`, the [faces of plugins it names in `uses` or `webUses`](#share-components), and files of its own marketplace by relative path with their extension. Any other library has to be a file in your marketplace.
- **Styles.** The page links the sheets in `styles` before it shows the face. It adds no layout or reset. It sets the colours of the [default theme](#theming) as custom properties: `--tx-background`, `--tx-foreground` and one for each theme variable, such as `--tx-muted`. They are the colours `tx` uses off the cursor bar, chosen for the dark background. If your face draws a bar of its own, use `--tx-background` for the text on it; on any other light background, check yourself that they are legible.
- **Other files.** Pictures, fonts and JSON of your marketplace can be loaded too: `new URL("./logo.svg", import.meta.url).href` is the address of a file beside the module. Pictures from other origins need the [`images`](#pictures-from-the-network) capability. Scripts and requests can go to no other origin.
- **Exports.** Do not export the name `then`. The page loads the module with a dynamic import, which would take it for a promise.

When a face cannot be loaded or drawn, its page says why, with the file and line where they are known.

If a face imports a name that the running `web` does not offer, the page also says how to get a newer `web`: run `tx update`, then stop `tx web` and start it again. If that does not help, look for a misspelled name. Where the page can tell that a newer `web` is installed already, it says only to start `tx web` again. Safari does not say which module lacks the name, so there the advice also appears when it is one of your own files. A member that is missing only when it is used is not recognised, such as one of `import * as web from "tx:web"` or an option that an older `web` ignores.

### Links and pages

A plain `<a href>` is a link. A plain click on one to another address of the same plugin changes `args` with no page load, and the browser's back button works. A browser without the Navigation API loads the page instead. The module `tx:web` helps with addresses and the [state they keep](#keep-state-in-the-address), with [values that change elsewhere](#values-that-change-elsewhere), and with [plugins and commands](#plugins-and-commands):

| Export | What it does |
|---|---|
| `href(args, { plugin, query }?)` | Gives the address of these arguments, in this plugin or another, with a [query](#keep-state-in-the-address) if you give one. The name of the plugin alone will do too: `href(args, "photos")`. |
| `navigate(args, { plugin, query, replace, keepScroll }?)` | Goes there, as a followed link would. `replace` leaves no entry in the history. `keepScroll` leaves out the step that goes to the top, for an address of [the same plugin](#keep-state-in-the-address). |
| `useQuery()` | Gives the [query](#keep-state-in-the-address) of the address, and keeps it current. |
| `pages(routes)` | Makes a face of one component for each pattern. |
| `useLive(source, deps)` | Keeps a value [current](#values-that-change-elsewhere). |
| `events(stream, wanted?)` | Gives the [whole events](#values-that-change-elsewhere) of an event stream. `wanted` says which ones count. |
| `usePlugins()` | Lists the [installed plugins](#plugins-and-commands), and keeps the list current. Needs `plugins`. |
| `useCommands(commands)` | Offers [commands](#plugins-and-commands) in the palette. |

```tsx
import { href, navigate, pages } from "tx:web";

const List = () => (
  <ul>
    <li>
      <a href={href(["7"])}>Item 7</a>
    </li>
    <li>
      <a href={href(["new"])}>New item</a>
    </li>
  </ul>
);

const Item = ({ params }: { readonly params: Readonly<Record<string, string>> }) => (
  <p>
    This is item {params["id"]}. <a href={href([])}>Back</a>
  </p>
);

const Create = () => (
  <button type="button" onClick={() => navigate(["8"], { replace: true })}>
    Create item 8
  </button>
);

export default pages({ "": List, ":id": Item, "new": Create });
```

A pattern is parts joined by `/`. A part is fixed text, or `:name` for one argument, which the component gets in `params`. A fixed part wins over a named one, whatever the order you write them in. `""` matches no arguments. When no pattern matches, the page says there is no such page.

`href` gives an address that decodes to exactly its arguments. It throws for `.` and `..`, which browsers remove from an address, and for text that holds half of a surrogate pair.

### Keep state in the address

A filter, a sort order or an open tab kept in the query of the address is still there when the page is loaded again, and goes along with a link you send. `useQuery` reads the query, and `href` and `navigate` write one. This face narrows a list as you type, and keeps what you typed in the address, as in `/cities?find=ber`:

```tsx
import { useEffect, useState } from "react";
import { navigate, useQuery } from "tx:web";

const cities = ["Berlin", "Bern", "Bratislava", "Brno", "Bucharest"];

const Cities = () => {
  const query = useQuery();
  const written = query.get("find") ?? "";
  const [typed, setTyped] = useState({ text: written, over: query });
  const text = typed.over === query ? typed.text : written;

  useEffect(() => {
    if (text === written) {
      return undefined;
    }
    const timer = setTimeout(() => {
      const next = new URLSearchParams(query);
      if (text === "") {
        next.delete("find");
      } else {
        next.set("find", text);
      }
      navigate([], { query: next, replace: true, keepScroll: true });
    }, 300);
    return () => clearTimeout(timer);
  }, [text, written, query]);

  return (
    <main>
      <input
        aria-label="Find a city"
        value={text}
        onChange={({ target }) => setTyped({ text: target.value, over: query })}
      />
      <ul>
        {cities
          .filter((city) => city.toLowerCase().includes(text.toLowerCase()))
          .map((city) => (
            <li key={city}>{city}</li>
          ))}
      </ul>
    </main>
  );
};

export default Cities;
```

```json
{ "name": "cities", "web": "cities.tsx" }
```

- **Reading.** `useQuery` gives a [`URLSearchParams`](https://developer.mozilla.org/en-US/docs/Web/API/URLSearchParams) in any component of the face. The component is drawn again when the query changes, through `navigate`, a followed link, back or forward. The object is the component's own and stays the same until the query changes, so it can be one of the `deps` of an effect.
- **Writing.** `query` is a `URLSearchParams`, a `Map` or an array of pairs, such as `[["tag", "work/urgent"], ["tag", "home"]]`. It is the whole query of the new address, and without it the address has none. To change one part, copy the query you have with `new URLSearchParams(query)` and change the copy, as above. The order and repeated names are kept, and what you write is read back exactly. Half of a surrogate pair is refused, as in an argument.
- **Links.** `<a href={href([], { query: [["tag", "work/urgent"]] })}>` leads to `?tag=work/urgent`. A link written by hand, such as `<a href="?tag=home">`, changes only the query. Following a link starts at the top of the page.
- **Text that is typed.** Keep it in the component's own state and write the address when typing pauses. Browsers limit how often a page may change its address, and ignore or refuse what goes beyond that.
- **Back and forward** change the query while the field holds text of its own. In the example that text counts only over the query it was typed over: any other query replaces it, and ends the timer that would write it over the new address. If the page has arguments, pass them on to `navigate`, and give the component that holds the field a `key` made of them, so that text typed for one page is not written to the next.
- **Scroll and focus.** `keepScroll` leaves out the step that goes to the top, for an address of the same plugin. The browser itself may still move the page when the new content is too short for the position, as a list is that shows only "Loading". Keep the old content until the new has come. The field keeps the focus for as long as it stays mounted, so put it outside whatever is swapped for something else.
- **The address already shown.** With `keepScroll`, and if it is an address of the same plugin, `navigate` to it loads no page and adds no entry to the history, and draws the face only if the face changed the address through `history` by itself and was not drawn since. Without `keepScroll`, it loads the page again.
- **Another plugin's address.** `navigate` loads the page, and `keepScroll` has no effect.

### The global tx in a face

A face has a global `tx` with the members a plugin has, so a module shared with a screen can call it in both. These work in a page:

| Member | In a face |
|---|---|
| `tx.version` | The version of the `tx` that serves the page. |
| `tx.sleep(ms)` | [Waits](#waiting). |
| `tx.browse(url)` | Opens a new tab, for an address [links](#links) allow. Needs `browse`. |
| `tx.clipboard.write(text)` | Copies text, over plain HTTP too. Needs `clipboard`. |
| `tx.plugins.list()` | Lists the installed plugins. Needs `plugins`. [`usePlugins`](#plugins-and-commands) keeps the list current. |
| `tx.plugins.open(name)` | Goes to that plugin's face, with no arguments. Needs `plugins`. |
| `tx.fetch(request)` | Sends an HTTP request [through the server](#requests-and-stored-values). Needs `fetch`, declared by the plugin or by a provider it uses. |
| `tx.storage` | Keeps values [in this browser](#requests-and-stored-values). Needs `storage`. |

Declare what you call in `capabilities`, as for a screen. A call without the declaration is refused with the same error. `tx.browse` and `tx.clipboard.write` work while the user clicks or presses a key, as the browser judges it, and what the browser itself refuses is not reported.

Every other member is refused with an error that names it. `tx.use` says to import the other plugin's face instead.

```tsx
const Copy = () => (
  <button type="button" onClick={() => tx.clipboard.write(`made with tx ${tx.version}`)}>
    Copy
  </button>
);

export default Copy;
```

```json
{ "name": "copy", "web": "copy.tsx", "capabilities": { "clipboard": true } }
```

### Requests and stored values

`tx.fetch` and `tx.storage` are called as [in a screen](#fetch), and they refuse the same things in the same words.

```tsx
import { useEffect, useState } from "react";

const Titles = () => {
  const [titles, setTitles] = useState<readonly string[]>([]);
  const [problem, setProblem] = useState("");
  useEffect(() => {
    const load = async () => {
      setTitles(((await tx.storage.read("titles")) ?? []) as readonly string[]);
      const { status, text } = await tx.fetch({ url: "https://api.example.com/titles" });
      if (status === 200) {
        const latest = JSON.parse(text) as readonly string[];
        setTitles(latest);
        await tx.storage.write("titles", latest);
      }
    };
    load().catch((error: unknown) => setProblem(String(error)));
  }, []);
  return <>{problem}<ul>{titles.map((title) => <li key={title}>{title}</li>)}</ul></>;
};

export default Titles;
```

```json
{
  "name": "titles",
  "web": "titles.tsx",
  "capabilities": { "fetch": ["https://api.example.com"], "storage": true }
}
```

- A request goes through `tx web`, so the service need not allow the page, and the server can add a [credential](#credentials). It leaves out a `host` header.
- A request is rejected when its body is over 8 MiB, or its address and headers, or the headers of the response, are over 32 KiB. A response read whole has no bound: read a long one with `stream: true`. A response never has `set-cookie`.
- All uploads the server has in progress may be 64 MiB together. One that would pass that is rejected, and you can try it again.
- Redirects are followed as on the desktop, not refused as in the web target: up to ten, each only to an origin the face may reach, and to one in `origins` if you give it. A stored [credential](#credentials) never goes along to another origin.
- Close a [streamed response](#streamed-responses) you no longer need, for example in the clean-up of `useEffect`. The connection to the service closes too, also when the page goes away or the face fails.
- Chunks of a stream reach a face as they arrive: drawing does not hold them back.
- Stored values are in this browser's IndexedDB for the server's origin. Each browser has its own, no other plugin's `tx.storage` reads them, and they are not the values the plugin keeps where the server runs. How much fits, and how long it is kept, is up to the browser: clearing the site's data removes it. They are kept by the names of the marketplace and the plugin: removing the marketplace does not remove them, and one added later under the same name finds them.
- They are not encrypted, and the code of every face of this server can read them. So keep no secret there. A token belongs in a [credential](#credentials).

### Values that change elsewhere

The hook `useLive` of `tx:web` shows a value a service holds and loads it again when it may have changed:

```tsx
import { events, useLive } from "tx:web";

const at = "https://api.example.com/rooms";

const messages = async (room: string): Promise<readonly string[]> => {
  const { status, text } = await tx.fetch({ url: `${at}/${room}/messages` });
  if (status !== 200) {
    throw new Error(`the service answered with status ${status}`);
  }
  return JSON.parse(text) as readonly string[];
};

const changes = async (room: string) => {
  const stream = await tx.fetch({ url: `${at}/${room}/events`, stream: true });
  return events(stream, ({ type }) => type === "message");
};

const Room = ({ args }: { readonly args: readonly string[] }) => {
  const room = encodeURIComponent(args[0] ?? "lobby");
  const { value, error, watchError, reload } = useLive(
    { load: () => messages(room), watch: () => changes(room) },
    [room],
  );
  return (
    <main>
      {error !== undefined && <p>{String(error)}</p>}
      {watchError !== undefined && <p>Live updates are off: {String(watchError)}</p>}
      {value === undefined ? <p>Loading</p> : <ul>{value.map((text) => <li key={text}>{text}</li>)}</ul>}
      <button type="button" onClick={reload}>
        Load again
      </button>
    </main>
  );
};

export default Room;
```

```json
{ "name": "room", "web": "room.tsx", "capabilities": { "fetch": ["https://api.example.com"] } }
```

- `load` gives the value. It is called when the component appears, when you call `reload`, when `deps` change and when the page is shown again, unless `watchFirst` makes it wait. One load runs at a time for the current `deps`, and one more follows if anything asked meanwhile.
- `watch` is optional. It gives a stream, and each item of its `body` means "load again"; what it says is not looked at. `load` is also called once the stream has opened, so no change is missed. A component that appears therefore loads twice, which `watchFirst` can save. When `watch` fails, or the stream breaks or ends, `useLive` calls `watch` again after 1 second, then 2, up to 30.
- `watchFirst: true` saves the second load, which counts when `load` makes several requests. The first load then waits until the stream has opened or `watch` has failed, for at most 2 seconds. If the stream opens at the first try within that time, `load` is called once when the component appears, when `deps` change and when the page is shown again, and still no change is missed. If the first try fails or takes longer, `load` is called then, and again when a stream opens later, because changes in between were not seen. The first content comes later by the time of the wait. So leave it out for a server that sends no headers before its first event: its stream seems not to open, and the page waits the 2 seconds and may still load twice. `reload` loads at once and ends the wait. In a layout effect it may come before the hook has started, and is then part of the load that waits.
- `events` turns a [streamed response](#streamed-responses) that is an [event stream](https://html.spec.whatwg.org/multipage/server-sent-events.html) into one whose items are whole events, however they were cut into pieces. The second argument says which ones count, and without it all do. An event has a `type`, which is `"message"` when the server names none, and `data`. As in browsers, a comment is no event, and neither is one without a `data` line. When the status is not 200, `events` closes the stream and throws.
- `watch` can also give a streamed response as it is. Each piece that arrives is then an item, so a comment that only keeps the connection open loads everything again, and one change may load twice.
- For a stream of another kind, let `watch` give `{ body, close }`: `body` from an async generator that reads the response and yields only when to load again, and `close` of the response itself, which also ends a generator that waits for a silent server.
- Without `events`, look at the `status` of the response in `watch`, and close the stream and throw when it is not 200. `useLive` does not look at it: a service that refuses the stream would count as a stream that has opened, and `watchError` would not tell that it was refused.
- `value` stays while a later load runs or fails. `error` says why the last load failed, and is `undefined` after a success.
- `watchError` says why live updates are off, while `load` may still succeed. It is set when `watch` fails and when the stream breaks or ends, because changes are then missed until the next one has opened. It stays while that is tried and while the page is hidden, and is `undefined` once a stream has opened.
- `value`, `error` and `watchError` start again as `undefined` when `deps` change.
- List in `deps` every value `load` and `watch` use, as for `useEffect`. An array or object made anew in each render is a change every time, so list strings and numbers.
- `useLive` closes the stream when the page is hidden, the component goes or `deps` change. It calls `watch` again when the page is shown again and for the new `deps`. If you open streams yourself, call `close()` on each one you no longer read.
- A browser opens only six connections to a plain-HTTP server, over all its tabs. Each shown page holds one, and one more for each `watch`. With none left, pages wait and load nothing. A proxy that offers HTTP/2 lifts this.

Each call of `useLive` with a `watch` opens a stream of its own. When several components follow the same service, call it once, with a `load` that gives what all of them need, and pass the result down in a context. This `load` makes two requests, so `watchFirst` keeps them from being made twice when the stream opens at the first try within 2 seconds:

```tsx
import { createContext, use } from "react";
import { events, type Live, useLive } from "tx:web";

const at = "https://api.example.com";

interface Office {
  readonly rooms: readonly string[];
  readonly people: readonly string[];
}

const names = async (what: string): Promise<readonly string[]> => {
  const { status, text } = await tx.fetch({ url: `${at}/${what}` });
  if (status !== 200) {
    throw new Error(`the service answered with status ${status}`);
  }
  return JSON.parse(text) as readonly string[];
};

const load = async (): Promise<Office> => {
  const [rooms, people] = await Promise.all([names("rooms"), names("people")]);
  return { rooms, people };
};

const watch = async () => events(await tx.fetch({ url: `${at}/events`, stream: true }));

const Shared = createContext<Live<Office> | undefined>(undefined);

const Rooms = () => <p>Rooms: {use(Shared)?.value?.rooms.join(", ")}</p>;

const People = () => <p>People: {use(Shared)?.value?.people.join(", ")}</p>;

const Problem = () => {
  const live = use(Shared);
  const reason = live?.error ?? live?.watchError;
  return reason === undefined ? null : <p>{String(reason)}</p>;
};

const Board = () => {
  const live = useLive({ load, watch, watchFirst: true }, []);
  return (
    <Shared value={live}>
      <Problem />
      <Rooms />
      <People />
    </Shared>
  );
};

export default Board;
```

```json
{ "name": "office", "web": "office.tsx", "capabilities": { "fetch": ["https://api.example.com"] } }
```

### Plugins and commands

The hook `useCommands` of `tx:web` offers commands in the [palette](#serve-faces), and `usePlugins` gives what is installed:

```tsx
import { useState } from "react";
import { href, useCommands, usePlugins } from "tx:web";

const Overview = () => {
  const [all, setAll] = useState(false);
  const plugins = usePlugins();
  useCommands([
    { name: all ? "Show faces only" : "Show every plugin", run: () => setAll(!all) },
    { name: "Print", run: () => print() },
  ]);
  return (
    <ul>
      {plugins
        .filter(({ face }) => all || face)
        .map(({ name, face }) => (
          <li key={name}>{face ? <a href={href([], name)}>{name}</a> : name}</li>
        ))}
    </ul>
  );
};

export default Overview;
```

```json
{ "name": "overview", "web": "overview.tsx", "capabilities": { "plugins": true } }
```

- `usePlugins` gives what `tx.plugins.list()` gives, with `face`, which says whether the plugin has a face that is served. The list is there on the first render, and the component is drawn again when it changes. It stays the same array until then, so it can be one of the `deps` of an effect.
- `usePlugins` needs `plugins`. Without it, it throws the error `tx.plugins.list()` rejects with, and the page shows it. `useCommands` needs no capability.
- Commands are in the palette while the component that offers them is on the page. Commands of several components are listed together. `run` is always the one of the last render, so it can use the component's values.
- The palette closes before `run` is called, and the focus is back where it was.
- To keep Ctrl+K for your face, call `preventDefault()` on the key press. While the palette is open, the keys pressed in it do not reach your listeners, except those for the capture phase.

### Share components

A plugin can offer components to the faces of other plugins. It declares a browser module and `provides`, and may have no face of its own:

```json
{
  "name": "widgets",
  "web": {
    "module": "widgets/widgets.tsx",
    "styles": ["widgets/widgets.css"],
    "types": "widgets/widgets.d.ts"
  },
  "provides": { "version": "1.0.0" }
}
```

```tsx
export const Badge = ({ text }: { readonly text: string }) => <b className="badge">{text}</b>;
```

```css
.badge {
  color: var(--tx-positive);
}
```

A plugin names it in `webUses` when only its face needs it, and the face imports the module as `tx:widgets`:

```json
{
  "name": "board",
  "entry": "board/index.ts",
  "web": "board/face.tsx",
  "webUses": { "widgets": "^1.0.0" }
}
```

```tsx
import { Badge } from "tx:widgets";

const Board = () => <Badge text="shared" />;

export default Board;
```

The page has one React and one copy of each module, so hooks and context work across plugins. The style sheets of `widgets` apply before those of `board`. Both plugins' code runs in one page and shares everything in it.

While `widgets` is missing or not approved, the page of `board` says so, and `tx board`, if it offers a command or screen, is not affected. A need only the face has goes in `webUses` even when `board` has no `entry`: with `uses`, a plugin that uses `board` would wait for `widgets` as well. `uses` is for what the command or screen calls too. It is also the only one of the two that a `tx` up to 3.7.0 knows, at that price.

`widgets` is listed with the faces all the same. Since its module has no default export, its page says that `widgets` offers modules only, so it has no page to show.

The file `types` names is for authors of other marketplaces, who [check their faces](#type-check-a-face) against a copy of it:

```ts
import type { ReactNode } from "react";

export declare const Badge: (props: { readonly text: string }) => ReactNode;
```

It has to stand alone. Import only names a page offers, such as `react` and `tx:web`: a relative import leads nowhere where the copy is saved. Write it in UTF-8.

### Share code with a screen

A plugin with a screen and a face can keep what both need in one file, and import it from both by relative path:

```text
todo/
  tsconfig.json
  index.ts
  tasks.ts
  web/tsconfig.json
  web/face.tsx
```

```ts
export const tasks = async (): Promise<readonly string[]> => {
  const { status, text } = await tx.fetch({ url: "https://api.example.com/tasks" });
  if (status !== 200) {
    throw new Error(`the service answered with status ${status}`);
  }
  return JSON.parse(text) as readonly string[];
};
```

`index.ts` imports it from `"./tasks.ts"`, and `web/face.tsx` from `"../tasks.ts"`. The launcher of the standard marketplace shares `plugins/launcher/list.ts` this way.

- Shared code may use the language itself and the members of `tx` that [work in a face](#the-global-tx-in-a-face). They have the same signatures in both and refuse an undeclared capability with the same error. It can use neither the page nor React.
- `tx.storage` keeps the values of the screen and those of the face apart, so do not use it to pass something from one to the other.
- The screen and the face need a `tsconfig.json` each. Both sets of declarations declare the global `tx`, so one project cannot hold both, and only the face may have the DOM library. In the screen's project, `include` names the screen's files and the [plugin API](#type-check-a-plugin). In the face's, it names the face's files and the [declarations for faces](#type-check-a-face). Each checks the shared file too, because its files import it.

### A complete example

The plugin `notes` of the [standard marketplace](#the-standard-marketplace) is a small service with a face: a list, a form and a value that changes elsewhere. If you added the marketplace before it had `notes`, get and approve it first:

```sh
tx update
tx marketplace approve tx
```

Start its server and `tx web`, each in a terminal of its own:

```sh
tx notes serve
```

```sh
tx web
```

Open <http://127.0.0.1:7350/notes> in two windows and add a note in one. The other shows it at once. Stop `tx notes serve`, and the face says what to run. The notes are kept only while the server runs.

The plugin has three parts: the server `plugins/notes/index.ts`, its entry in `.tx/config.json`, and the face `plugins/notes/web/face.tsx` with its style sheet. The excerpts below are from these files.

**The server** is an ordinary [command](#commands) that calls [`tx.listen`](#listen):

```ts
tx.command(async ({ args, out, err }) => {
  if (args.length !== 1 || args[0] !== "serve") {
    err("usage: tx notes serve\n");
    return MISUSED;
  }
  const listener = await tx.listen({ address: ADDRESS, answer });
  out(`keeping notes on ${listener.address}; run tx web and open /notes; stop with Ctrl-C\n`);
  await listener.wait();
  return 0;
});
```

Each request passes these checks before anything else happens:

```ts
const answer = (request: Incoming): Answer | Promise<Answer> => {
  const { host, origin } = request.headers;
  if (host !== ADDRESS) {
    return said(STATUS.misdirected, `This server answers only to ${ADDRESS}.`);
  }
  if (origin !== undefined) {
    return said(STATUS.refused, "A web page may not ask this server.");
  }
  const route = ROUTES.get(request.url);
  if (route === undefined) {
    return said(STATUS.missing, "Nothing is at this address.");
  }
  if (request.method !== route.method) {
    return said(STATUS.method, `This address takes only ${route.method}.`, { allow: route.method });
  }
  return route.answer(request);
};
```

Every web page open in a browser on this machine can send requests to `127.0.0.1`, so the server has to tell its own face from a stranger's page. The checks do that together:

- `Host` must be the server's own address. A page of another site can point a name of its own at `127.0.0.1`, but its requests then carry that name.
- `Origin` must be missing. A browser adds it to every `POST` a page sends, and `tx web` does not add it to the requests it sends on for a face.
- A browser sends a plain `GET` for another site's page with no `Origin`. So a `GET` never changes anything here, and a note is added only by a `POST`.

These checks stop web pages. They do not stop other programs on the machine, which can send what they like.

`GET /changes` answers with a stream that says when to look again, not what changed:

```ts
const changes = (request: Incoming): Answer => {
  let change = Promise.withResolvers<void>();
  let left = false;
  const tell = (): void => change.resolve();
  watchers.add(tell);
  request.wait().then(() => {
    left = true;
    watchers.delete(tell);
    tell();
  });
  const next = async (): Promise<IteratorResult<string, undefined>> => {
    await change.promise;
    change = Promise.withResolvers();
    if (left) {
      return { done: true, value: undefined };
    }
    return { done: false, value: "changed\n" };
  };
  return {
    headers: { "content-type": "text/plain" },
    body: { [Symbol.asyncIterator]: () => ({ next }) },
  };
};
```

The watcher is added before the function returns, so no note added after the face has its answer is missed. An async generator would add it too late, because its body runs only when the first chunk is asked for. A slow reader costs nothing: many changes while it is busy become one item. `request.wait()` ends the stream as soon as the reader has gone.

**The manifest** declares the one address the server listens on and the one origin the face asks:

```json
{
  "name": "notes",
  "entry": "plugins/notes/index.ts",
  "web": { "module": "plugins/notes/web/face.tsx", "styles": ["plugins/notes/web/face.css"] },
  "description": "Keeps notes while its server runs",
  "capabilities": { "listen": ["127.0.0.1:7359"], "fetch": ["http://127.0.0.1:7359"] }
}
```

**The face** asks the server with `tx.fetch`:

```tsx
const ask = (request: FetchRequest): Promise<FetchResponse> =>
  tx.fetch({ ...request, stream: false }).catch((error: unknown) => {
    throw new Error(`${SILENT} (${reason(error)})`, { cause: error });
  });
```

The request goes [through `tx web`](#requests-and-stored-values), which sends it from the machine it runs on. So `127.0.0.1` is that machine, and the face works in a browser on any other machine that reaches `tx web`. `tx notes serve` has to run beside `tx web`. A request that fails brings no answer. Often the server is not running, so the message says how to start it, and gives the reason for any other case. An answer with another status than 200 is an error too, and its text says why.

The list is a value that [changes elsewhere](#values-that-change-elsewhere):

```tsx
const { value, error, reload } = useLive<readonly Note[]>(
  {
    load,
    watch: async () => {
      try {
        return await watch();
      } catch (failure) {
        reload();
        throw failure;
      }
    },
  },
  [],
);
```

`load` asks for the whole list. `watch` opens the stream, and `useLive` calls `load` for each item that arrives and once when the stream opens. When the server stops, the stream ends and `useLive` tries to open it again after a while. That fails, and `reload` then runs `load`, which fails as well, so `error` tells the user. When the server is back, the stream opens, `load` succeeds and the message goes. The button "Try again" calls `reload` for a user who does not want to wait.

The form keeps what was typed until the server has said that the note is added:

```tsx
const submitted = async (event: SubmitEvent): Promise<void> => {
  event.preventDefault();
  if (sending) {
    return;
  }
  setSending(true);
  setProblem("");
  try {
    const answer = await ask({ url: `${SERVER}/add`, method: "POST", body: text });
    if (answer.status === OK) {
      setText("");
    } else {
      setProblem(`${REFUSED} ${answer.text}`);
    }
  } catch (error) {
    setProblem(`${reason(error)} ${LOOK}`);
  }
  setSending(false);
  reload();
};
```

- Only an answer can say that a note was not added. When none came, the server may have added the note before the connection broke. So the message asks the user to look at the list, which `reload` brings up to date if it can.
- Pressing Enter twice does not send the note twice.
- Messages are in elements with `role="alert"`, so a screen reader reads them out. The elements are always on the page and only their text changes, since some screen readers miss an alert that appears with its text already in it.

### Type-check a face

`tx web types` prints the declarations of `tx:web`, a face's global `tx` and React as one file. Save it in your marketplace:

```sh
mkdir -p types
tx web types > types/face.d.ts
```

A face needs the DOM library and a screen must not have it, so give faces a `tsconfig.json` of their own:

```json
{
  "compilerOptions": {
    "target": "ES2025",
    "lib": ["ES2025", "DOM", "DOM.Iterable"],
    "jsx": "react-jsx",
    "types": [],
    "module": "Preserve",
    "moduleResolution": "Bundler",
    "moduleDetection": "force",
    "allowImportingTsExtensions": true,
    "noEmit": true,
    "strict": true,
    "paths": { "tx:widgets": ["./types/widgets.d.ts"] }
  },
  "include": ["**/*.ts", "**/*.mts", "**/*.tsx"]
}
```

Then run the TypeScript compiler, `tsc -p ./my-faces`, which writes nothing and fails on any error.

`paths` says where the declarations of each provider are. Leave it out if you use none. For a provider of another marketplace, print the file its `types` names:

```sh
tx web types widgets > types/widgets.d.ts
```

For a provider of your own marketplace, name its module instead, such as `"./widgets/widgets.tsx"`.

The declarations are those of what is installed. Print them again after an update of `web`, which may bring another React, or of the provider.

What `tx web types` prints is therefore what your own `web` offers. Somebody else's may be older, so say in your plugin's README which version of the [standard marketplace](#the-standard-marketplace) your face needs. `tx marketplace list` shows the one that is installed. From 1.5.0 on, the version rises whenever `web` gives a face something more. 1.4.0 stayed the same while `web` gained members, so it does not tell what is there.

When the marketplace has screens too, name only the files of faces and `types` in `include`.

### Credentials

A service often wants a token. Give it to the server once, and `tx web` adds it to every request it [sends on](#requests-and-stored-values) to that origin:

```sh
echo "Bearer $TOKEN" | tx web credential set https://api.example.com
```

| Command | What it does |
|---|---|
| `tx web credential set <origin> [--header <name>]` | Store what standard input holds as the credential of this origin, in place of an earlier one. |
| `tx web credential list` | Print each origin and its header, never a value. |
| `tx web credential remove <origin>` | Remove the credential of this origin. |

- The value is the whole header, such as `Bearer <token>`: one line of printable ASCII. The header is `authorization` unless `--header` names another. `host`, `content-length` and `transfer-encoding` are refused.
- It takes the place of a header of that name from the face. A change counts for the next request, with no restart.
- A credential never follows a redirect to another origin. One in `authorization`, `cookie` or `proxy-authorization` is dropped, and the redirect is followed without it. One in any other header makes such a redirect fail.
- `tx web` never sends a value to a page, and leaves `set-cookie` out of what it passes back. An origin that repeats what it was sent still shows it to the face.
- The values stay on the server, in the [storage](#storage) of `web`. They are not encrypted: any program that runs as you can read them. `tx marketplace remove tx` removes them too.

A credential can be used, for anything the token allows and without seeing it, by every face the server serves and by whoever can [reach the server](#run-tx-web-for-others), as long as some served face may reach its origin: its plugin, or a provider it uses, declares that origin or `true` for `fetch`. It does not matter which plugin the token was meant for. Give a token no more rights than your faces need.

### Update on a push

A server that others use can take an update as soon as it is pushed, with nobody running `tx update` on its machine. The sender of the push has to know a secret. Make one in a file only you can read, keep it to give to the sender, and store it on the server:

```sh
(umask 077 && openssl rand -hex 32 > hook-secret)
tx web hook set < hook-secret
```

| Command | What it does |
|---|---|
| `tx web hook set` | Store what standard input holds as the secret, in place of an earlier one. |
| `tx web hook remove` | Remove the secret. Nothing can then be updated this way. |

The secret is 16 to 256 characters of printable ASCII without a space. There is one for all marketplaces, and a change counts for the next request, with no restart. `tx web` never shows it. Like a [credential](#credentials), it is stored unencrypted, and `tx marketplace remove tx` removes it.

A `POST` to `/-/hook/<marketplace>` then updates that marketplace, under the name `tx marketplace list` shows. For a GitHub repository, add a webhook with these settings:

- **Payload URL:** `https://faces.example.com/-/hook/my-plugins`
- **Content type:** either
- **Secret:** the content of `hook-secret`
- **Events:** just the push event

GitHub signs each request with the secret. Any other sender can send the secret itself. Give it to `curl` on standard input, since other users of the machine can see the arguments of a program:

```sh
printf 'Authorization: Bearer %s\n' "$(cat hook-secret)" |
  curl --request POST --header @- https://faces.example.com/-/hook/my-plugins
```

The answer comes once the update has ended:

| Status | What it means |
|---|---|
| 200 | The marketplace is up to date. The answer is JSON: `commit` is what is installed now, `moved` whether that changed, and `detail`, when present, what to know about it, such as a plugin that is now withheld. |
| 403 | The secret is missing or wrong, or none is set. |
| 404 | No marketplace of that name is installed. |
| 409 | The marketplace is a local directory, which has nothing to update. |
| 413 | The body is over 1 MiB. |
| 502 | The update was blocked or failed, for the reason in the answer. |
| 503 | Too many pushes are being checked at once. Nothing was done; send it again. |

- What the request says does not matter: the marketplace moves to what `tx update` would move it to. Every push therefore causes an update, whatever its branch.
- It approves nothing. A plugin that now declares more is withheld until you run `tx marketplace approve` on the server.
- A sender may give up waiting before the update has ended. GitHub does so after 10 seconds. The update goes on.
- Open pages show their notice within a few seconds after the update.
- The sender has to reach the server. [Run tx web for others](#run-tx-web-for-others) says how to let it in.

### Run tx web for others

`tx web` has no sign-in. Whoever can reach its address can open every face, and can read the files of every marketplace that has one, the source of its other plugins included. They can also make requests to every origin a served face may reach, with the [credential](#credentials) you set for it. All faces share one origin, so each can do in the browser what any other can, reading [stored values](#requests-and-stored-values) included. Install a plugin with a face only if you trust it with that.

The default address, `127.0.0.1`, lets in only this machine. A request must also name an IP address, `localhost` or a name you gave with `--host`, or it is answered with status 421. This keeps a web page on another site from reading your faces under a name of its own.

To let others in, run one `tx web` with a data directory of its own, and put a proxy with TLS and a sign-in in front of it. For a proxy on the same machine that serves `https://faces.example.com`:

```sh
export XDG_DATA_HOME=/srv/faces
tx marketplace add fx/tx
tx marketplace add https://git.example.com/team/my-plugins.git
echo "Bearer $TOKEN" | tx web credential set https://api.example.com
tx web hook set < hook-secret
tx web --listen 127.0.0.1:7350 --host faces.example.com
```

- **Data directory.** `XDG_DATA_HOME` is an absolute path. It keeps the server's marketplaces, approvals, credentials and secret apart from [your own](#the-data-directory). Every `tx` command for this server needs it, `tx update` and `tx marketplace approve` included.
- **Marketplaces.** Only what you add and approve there is served. On a terminal `add` asks for your [approval](#approval); in a script, give `--approve`.
- **Address.** Let nothing but the proxy reach `tx web`, or the sign-in can be passed by. Listen on a loopback address, which every program on the machine can reach too, or on a network that nothing else is on.
- **Credentials and the secret.** Everyone who may sign in can use the [credentials](#credentials). The secret is only for [updates on a push](#update-on-a-push). Leave out what you do not need.
- **Servers of plugins.** Some plugins come with a server that their face asks at `127.0.0.1`, as `notes` does with `tx notes serve`. Run it on the machine of `tx web`, with the same `XDG_DATA_HOME`.

The proxy has to do this:

- Give `tx web` a host name of its own, and pass that name on in `Host`. Pass the path on unchanged too: `a%2Fb` in it is one argument.
- Ask for a sign-in at every address except those that begin with `/-/hook/`. A sender of pushes cannot sign in, and proves that it knows the secret instead.
- Pass each piece of an answer on as it arrives, without buffering. `/-/events` stays open as long as a page is shown and is silent for up to 20 seconds at a time. Answers to the requests of a face can be streams as well.
- Allow request bodies of 8 MiB, and a single header of 32 KiB in requests and in answers. Cookies and whatever the sign-in adds come on top, so a limit on all headers together has to be larger.
- Offer HTTP/2 to browsers, if it can. It lifts their limit of six connections.

Ctrl-C or SIGTERM stops `tx web`. Everything it keeps is in the data directory, and open pages connect again once it runs again.

Update with `tx update`, or on a push. New versions of faces need no restart. A new version of `web`, or of `tx` itself, counts once you start `tx web` again. An update that declares more waits for `tx marketplace approve`, and while `web` itself waits, `tx web` does not start.

## Web deployments

The web target runs the same plugins in a browser that provides WebGPU or WebGL 2. A deployment is the static files of the web bundle with the marketplaces you placed beside them; a browser cannot clone a repository, so it offers exactly those and nothing else, and cannot add, remove, update or pin one.

1. Download `tx-web.tar.gz` from a `tx` release and extract it into a directory you will serve.
2. Install the marketplaces you want to offer on the desktop, then export them into a `marketplaces` directory beside the bundle's `index.html`:

   ```sh
   tx marketplace export ./site/marketplaces
   tx marketplace export ./site/marketplaces tools notes --full
   ```

3. Serve the directory with any static file server. No cross-origin isolation headers are needed, and the deployment works from a path below the origin root.

`export` writes an index and one directory per marketplace with its `.tx/config.json` and the directories its plugins' `entry` files live in, for all installed marketplaces or the ones you name. The web target loads no [browser module](#browser-modules), so a plugin with no `entry` adds only its manifest element. `--full` writes every file of each marketplace except version control metadata, for plugins that import modules or show images outside their entry's directory; a marketplace installed with a partial checkout is completed first. Before writing, `export` warns that everything it writes is readable by anyone who can reach the deployment, so keep out anything that is not meant to be public. It refuses a directory that is not empty unless an earlier export produced it, and warns when an exported plugin uses a plugin you did not export.

The page opens the plugin named in its `plugin` query parameter, `index.html?plugin=demo`, as the web form of `tx demo`, and the home screen without one. An address gives the plugin arguments in `arg` parameters, one for each, in order: `index.html?plugin=notes&arg=open&arg=42` is the web form of `tx notes open 42`, and `open` receives `open` and `42`. Percent-encode what an address cannot hold as it stands, a space as `%20` or `+`. A plugin that needs approval asks for it first and then opens with the arguments, and a reload with F8 keeps them. They approve nothing and count as no key press, so `tx.clipboard.write`, `tx.browse` and `tx.plugins.open` are refused in `open`. Whoever wrote the link chose its arguments, so show what they name rather than act on them: open the note, but ask before deleting it. A name that no exported plugin owns is reported as unknown.

The browser validates each offered marketplace as the desktop does, its `tx` range included (with no override). Approval is asked in the page, and approvals are kept in the browser's local storage and stored values in its IndexedDB, per browser and per deployment, where a deployment is the origin and path the page is served from; they are never sent anywhere. A deployment that stops offering a marketplace leaves its plugins' values in the browser, and they are read again if it offers that marketplace again. A browser shares storage among all pages of an origin, so serve nothing else you do not trust from it. On the web there are no commands, `tx.exec`, `tx.spawn`, `tx.marketplaces` and `tx.grid.print` are refused, `tx.audio` plays only once the page has been clicked or a key pressed on it, `fetch` follows no redirect and is subject to the browser's cross-origin rules, memory is not bounded, and F10 does nothing.

## The demonstration marketplace

`plugins/demo` in a checkout of `tx` is a marketplace that exercises every node and capability:

```sh
tx marketplace add ./plugins/demo
tx demo
tx launcher
```

`demo` draws text, rows, columns, boxes, images sized by one axis, by the other and by neither beside one whose file is missing, dialogs and grids, answers the pointer and the wheel, opens links by click and by Enter, shows what you paste beside an input that takes a paste first, runs a timer with `tx.sleep` that Space starts and stops, writes, reads, lists and removes stored values, streams a response that `s` starts and `c` closes, and plays a short tone that `p` starts on its sound screen, or shows why it could not (Tab moves between its screens, F2 moves focus off the paste screen's input, and Up and Down scroll a paste longer than the screen), and `tx demo print fleet` prints a grid; `launcher` claims the home screen, so `tx` alone opens it; `words` and `wordcount` show one plugin using another; the storage screen's `n` adds a word to a draft it saves only when `tx` stops it and shows restored on its next start, and `words` keeps what you typed in `wordcount` and counts its own stops, so F8 on `wordcount` shows both notified; `request` declares `fetch` as `true`, requests any address you type or paste and press Enter on, and shows its status or why it was refused; `tx serve` serves a small page and an answer streamed second by second on `http://127.0.0.1:7358`; `installed` lists the installed marketplaces, their commits and what is withheld, Up and Down choose one and `u` updates it, `r` lists them again, and `m` shows the browser modules they declare one after another, with their imports and their JavaScript; `idle` polls with `tx.sleep` twenty times a second behind a screen of 640 cells and returns the same frozen description until you press a key, and `k` switches it to building a new one each time, so that you can [compare the two](#measure-it); `clock` declares only a [browser module](#browser-modules), so `tx clock` says it has nothing to run. `demo` declares `storage`, `fetch` to `http://127.0.0.1:7357` and `audio`, `words` declares `storage`, `request` declares `fetch` as `true`, `serve` declares `listen` for `127.0.0.1:7358`, `launcher` declares `plugins`, and `installed` declares `marketplaces`, so approve them when asked. The demo's stream screen streams text from that address, closes it with `c` even while it waits, and shows the request failing when nothing listens there: `mise run demo:stream` serves the source alone for the desktop, and `mise run demo:web` serves it beside the bundle, or says so and serves the bundle without it when the port is taken. On the web, export it into a bundle as [above](#web-deployments) and open `?plugin=demo`. The [README](../../README.md) has the commands for running it from a checkout.

## Develop a plugin

This section is for you while you write a plugin, and for an agent writing one for you: how to run it, see why it failed, check its types, read its screen without a window, and measure how fast it answers.

### Run and reload

A plugin needs no build step. `tx` reads its TypeScript, strips the types and runs it; there is nothing to compile, bundle or install. Keep the marketplace in a directory and add it once as a [local source](#sources), which `tx` reads in place:

```sh
tx marketplace add ./my-plugins
tx hello
```

`tx hello` opens the window on the plugin's screen, or runs its [command](#commands) when it offers one; `tx hello some arguments` hands it arguments. After you edit a file, press F8: the plugin on screen is [stopped](#stopping) and started afresh from what is on disk, without restarting `tx`, and every other plugin keeps running. A command reads what is on disk each time you run it. `tx marketplace add` asks you to [approve](#approval) what the manifest declares; off a terminal it asks nothing and approves only with `--approve`, which is what a script or an agent passes. When you edit the manifest to declare more, the plugin is withheld until you approve the addition with `tx marketplace approve <name>`, again with `--approve` off a terminal, or with `y` on its approval screen.

### When it fails

A plugin that fails to load, throws, exceeds a [bound](#bounds-and-failures) or describes an invalid screen does not take `tx` down. Its screen is replaced by the failure screen: the plugin's name, the message, the file and position when known, and the keys that reload, go home and quit. Add `throw new Error("enter broke");` to the [hello plugin](#write-a-plugin) on the line after `presses += 1;`, its line 16, press F8 to reload it and Enter to reach the new line, and the screen reads as follows, with the rows below it blank:

```text
hello failed
Error: enter broke
at hello/index.ts:16:15

F8 reload   F9 home   F10 quit
```

Fix the file and press F8. A command that fails writes `tx: <plugin> failed: <message>` to standard error and exits `1`. Failures while a plugin is being stopped are lines on standard error, as [Stopping](#stopping) lists, in the window as in a command. When `tx` will not run a plugin at all — withheld, refused as incompatible, or unknown — `tx <plugin>` says why and what to do on standard error and exits `1`, and one the application opens from its home screen shows its approval request or a screen saying why. A plugin has no `console`: show what you want to see on its screen, or in a command write it with `invocation.err`.

### Check its types

`tx` strips types without checking them, so a type error shows only as whatever it breaks when the plugin runs. Check before you run: put the declarations and the `tsconfig.json` that [Type-check a plugin](#type-check-a-plugin) shows at the marketplace's root and run the TypeScript compiler over it, `tsc -p ./my-plugins`, which writes nothing and fails on any error.

### Read the screen as text

[`tx drive serve`](#drive-tx-without-a-window) runs the same application with no window, and `tx drive send` presses keys and reads the screen back as text, so you can see a plugin from a script, over a remote shell, or as an agent with no display. With the [hello plugin](#write-a-plugin) in a marketplace you have added, these commands serve it, make the screen 40 by 8 cells, press Enter once and read the screen:

```sh
sock="$XDG_RUNTIME_DIR/tx-hello.sock"
tx drive serve "$sock" hello > serve.log 2>&1 &
until [ -S "$sock" ] || ! kill -0 "$!" 2>/dev/null; do sleep 0.1; done
tx drive send "$sock" size 40 8
tx drive send "$sock" key enter
tx drive send "$sock" wait
```

The `until` line waits for the socket to appear, and stops waiting if `tx drive serve` exits, when `serve.log` says why. A `tx drive serve` started in the background keeps the standard output and standard error it inherited open until it exits, so anything that reads them to their end — a tool that captures a command's output, or `$( … )` — waits for the server to quit. That is why both go to `serve.log` here: send both to a file or to `/dev/null`, not standard error alone. The last command prints:

```text
┌─hello────────────────────────────────┐
│Hello from tx 3.0.0                   │
│Enter pressed 1 times                 │
│40x8 cells                            │
│                                      │
│                                      │
│                                      │
└──────────────────────────────────────┘
```

`wait` answers once every key you sent has been answered and the screen has not changed for 250 milliseconds. A screen that animates, such as one with a spinner, keeps changing, so `wait` there replies `busy` with the screen when its bound passes; `wait 0` answers as soon as every key has been answered, and `screen` reads the screen at once. `serve.log` keeps what the plugins write to standard error, the lines [When it fails](#when-it-fails) describe. What the driver does not show — pictures, highlights, the pointer — is listed in [What the driver does not do](#what-the-driver-does-not-do).

### Measure it

Each key reaches a plugin only after the screen has answered the one before it, as [Keys](#keys) describes, so a slow `view` or a flood of redraws makes keys wait. A key `tx` finds waiting behind asynchronous results goes before the redraw they ask for, as [Screens](#screens) describes, but not before the results queued ahead of it. Two measures show where the time goes.

`tx drive send "$sock" stats` reports, since it was last read, the frames the application sent and the longest gap between two, the keys still waiting, and for each key answered how long it waited behind earlier keys, how long the application took to answer it once sent, and the sum; then the count, median and worst of those sums. Its format is fixed in [Sending](#sending), so a script or a test may read it, and reading it starts the count afresh, so you can measure one interaction at a time. Sent right after the commands in [Read the screen as text](#read-the-screen-as-text), it prints the following, with times that differ from run to run:

```text
updates 3 gap 38.8 pending 0
key key enter queued 0.0 answered 0.4 total 0.4
keys 1 median 0.4 worst 0.4
```

Keys you send one after another without a `wait` between them wait behind each other, so each one's `queued`, and with it its `total`, includes the time taken to answer the keys before it, and grows with the length of the queue. `answered` is what one key costs: read it, or send `wait` after each key, when you judge how fast a plugin answers.

`answered` runs from the key reaching the application to the frame that answers it. It covers your plugin's handler and `view`, laying out the screen, and the [`tx.use`](#provided-capabilities) calls the plugin makes on the way together with the providers' answers to them when those answers settle at once. A provider that waits — on `tx.sleep`, a request, or anything else that does not settle at once — answers after that frame, and what your plugin draws from its result arrives in a later redraw that `answered` does not count: time such a path with `Date.now()` on the screen, as described below, or with `wait` until the result shows. Arguments and results of a call cross as copies, as [Provided capabilities](#provided-capabilities) says under "Plain data, copied", so description nodes a provider returns for its caller's screen cost in proportion to their number, and so does laying them out. A description with fewer nodes answers sooner: one `text` node for each run of identically styled text, say, rather than one for each word or cell.

The first line also tells whether an idle plugin costs redraws. While a plugin polls and has nothing new to show, a [kept description](#screens) causes none, under the conditions listed there. With the [demonstration marketplace](#the-demonstration-marketplace) added, serve its `idle` plugin and read `stats` twice, a second apart:

```sh
sock="$XDG_RUNTIME_DIR/tx-idle.sock"
tx drive serve "$sock" idle > idle.log 2>&1 &
until [ -S "$sock" ] || ! kill -0 "$!" 2>/dev/null; do sleep 0.1; done
tx drive send "$sock" wait
tx drive send "$sock" stats
sleep 1
tx drive send "$sock" stats
```

The second answer says `updates 0`, although the plugin polled about twenty times in between. Send `key k` to have the plugin build a new description each time and read `stats` twice again: it counts an update for each poll. Do not send `wait` then, because the frames never pause long enough for it.

In the window, start `tx` with `TX_TRACE=1` and it writes one line to standard error for each second in which it drew, and nothing while it draws nothing: the frames drawn with the average and longest time preparing one, the updates received from the application, the keys answered with the average and longest time from each key reaching the window to the frame that showed its answer, and the keys still waiting. A line looks like this one, with the numbers of your own session:

```text
tx: trace: frames 42 (prepare avg 1.2 ms, max 3.4 ms), updates 40, keys 5 (to frame avg 8.1 ms, max 12.0 ms), waiting 0
```

The trace is for you to watch, not for a program to read: what follows `tx: trace:` may change in any release. Only exactly `TX_TRACE=1` turns it on, and a window without it takes no time stamps at all. It applies to the window only; the driver, commands and the web ignore it, and a program that measures `tx` reads `stats`.

Neither measure looks inside your plugin. To see where its own time goes, read `Date.now()` before and after the part in question and show the difference on its screen, in a status line, say; then read it with `screen` or `wait`. A plugin has no `console`, so its screen is where such a figure shows. Take it out when you are done.

### The loop an agent follows

An agent, or a script, writes a plugin in a loop of edit, reload, read. Serve once, in a directory only you can write, and keep the socket's path:

```sh
tx marketplace add --approve ./my-plugins
sock="$XDG_RUNTIME_DIR/tx-hello.sock"
tx drive serve "$sock" hello > serve.log 2>&1 &
until [ -S "$sock" ] || ! kill -0 "$!" 2>/dev/null; do sleep 0.1; done
tx drive send "$sock" wait
```

Send the server's standard output to `serve.log` as well as its standard error, as [Read the screen as text](#read-the-screen-as-text) explains, or whatever runs these commands and reads their output waits for the server to quit.

A driven `tx` uses the same [data directory](#the-data-directory) as your window: the same marketplaces, approvals and stored values. To keep an agent's session apart from yours, give it a directory of its own by setting `XDG_DATA_HOME` to an absolute path for both `tx marketplace add --approve` and `tx drive serve`, for example by running `export XDG_DATA_HOME="$HOME/.tx-agent"` first. What it then approves and stores stays there.

Then, for each change:

1. Edit the plugin's files.
2. Check the types with `tsc -p ./my-plugins`, and fix what it reports before going on.
3. Reload with `tx drive send "$sock" key f8`.
4. Read the screen with `tx drive send "$sock" wait`. A failure screen names the file and position to fix; `serve.log` holds anything written to standard output or standard error.
5. Exercise the change with `key`, `type` and `paste`, each followed by `wait`, and compare what the screen says with what it should say. A `tx drive send` that exits `1` says why on standard error.
6. When it is slow to answer, read `stats` around the keys that matter.

Finish with `tx drive send "$sock" quit`, which stops the plugins as quitting the window does and removes the socket. Where `$XDG_RUNTIME_DIR` is not set, make a directory of your own first, `mkdir -m 700 "$HOME/.tx-drive"`, and put the socket there.

## Drive tx without a window

`tx drive serve` runs the application with no window and takes commands on a Unix socket, so you, a script or an agent can read a plugin's screen as text and press keys in it on a machine with no display. `tx drive send` sends one command and prints the reply. This is the desktop executable only; the web has no command line.

```sh
tx drive serve "$XDG_RUNTIME_DIR/tx.sock" hello > serve.log 2>&1 &
until [ -S "$XDG_RUNTIME_DIR/tx.sock" ] || ! kill -0 "$!" 2>/dev/null; do sleep 0.1; done
tx drive send "$XDG_RUNTIME_DIR/tx.sock" wait
tx drive send "$XDG_RUNTIME_DIR/tx.sock" key enter
tx drive send "$XDG_RUNTIME_DIR/tx.sock" wait
tx drive send "$XDG_RUNTIME_DIR/tx.sock" quit
```

### Serving

`tx drive serve <socket> [<plugin> [arguments...]]` takes the same arguments as `tx [<plugin> [arguments...]]` and opens what that would open: the home screen with no plugin, a plugin's screen with its arguments, the approval screen for a plugin that is withheld, a refusal for one that cannot run. A plugin command that does not open its screen runs as it would in your shell and exits with its status, and nothing is left at the socket. Everything after the screen opens is the application as the window runs it: the same sessions, plugins, approval screen, failure screen, reserved keys F8, F9 and F10, data directory and stored values, the [stop](#stopping) on quitting and on SIGINT or SIGTERM, and the [exit codes](#exit-codes). It starts at 80 columns by 24 rows and serves until the application exits.

The socket is created before any plugin runs, so a path that is refused fails before anything starts. These rules keep the socket yours alone:

- The directory the path names must be owned by you and writable by neither its group nor others. `$XDG_RUNTIME_DIR` is such a directory; `/tmp` is not, and is refused. `tx` opens the directory once and does everything later through what it opened, so renaming or relinking the directory while it serves redirects nothing.
- When nothing is at the name, the socket is created there. When something is, it is left exactly as it was and `tx` exits `1` naming the path, unless it is a socket you own that nothing answers on, left by a `tx` that was killed; that one is replaced. A file, a directory, a symbolic link and a socket another `tx` serves are never touched.
- The socket can be read and written by you only, from the moment it exists.
- Only a process running as you is served; any other connection is closed unread.
- At exit, after a quit, a signal, a plugin command or a failure, the socket is removed, and only while the name still names the socket this `tx` created.

### Sending

`tx drive send <socket> <command> [arguments...]` joins its arguments with single spaces, escapes each argument's backslashes, line feeds, carriage returns and tabs as `\\`, `\n`, `\r` and `\t`, sends the line, and writes the lines of the reply after its status line to standard output. It exits `0` when the reply is `ok` and `1` otherwise, saying why on standard error: the reply was `busy` or `error`, nothing answers at the path, the socket is served by another user, or the connection ended without a whole reply. It gives up after 10 seconds without a whole reply, or for `wait` after its `<most>` and 10 seconds more. It keeps the default effect of SIGINT and SIGTERM.

A connection carries one command: one line of UTF-8 ending in a line feed, of at most 4 MiB. The reply is a status line, `ok`, `busy`, or `error` and a message, then its lines, and then the connection is closed. Arguments are unescaped as above, and any other backslash is refused. A refused command is answered with `error` and changes nothing. Each connection is served on its own: a client that is slow to send, to read or to leave holds up no other, a client that has not sent its line within 10 seconds is closed without a reply, a reply not read within 10 seconds is abandoned, and at most 64 connections are open at once. Commands take effect in the order they arrive, so successive `tx drive send` invocations take effect in the order you run them.

| Command | What it does | Reply |
|---|---|---|
| `key <name> [ctrl] [alt] [shift] [meta]` | Presses the key a plugin would receive as `<name>` under [Keys](#keys): a single character, `enter`, `escape`, `tab`, `backspace`, `delete`, `insert`, `space`, an arrow, `home`, `end`, `pageup`, `pagedown`, or `f1` to `f24`, with each modifier named at most once. A character pressed with neither `ctrl`, `alt` nor `meta` types itself, in upper case with `shift`. F8, F9 and F10 act as in the window. | `ok` at once |
| `type <text>` | Presses one key for each character, in order: a letter as its lower-case key with `shift` when it is upper case, a space as `space`, a line feed as `enter`, a tab as `tab`. Any other control character refuses the whole text. | `ok` at once |
| `paste <text>` | Pastes the text, as [Paste](#paste) delivers a paste. | `ok` at once |
| `size <columns> <rows>` | Resizes the screen, each from 1 to 1,000. | `ok` at once |
| `screen` | Reads the screen: one line per row, the characters of its cells with trailing blanks removed, and nothing of images, styles or highlights. | `ok` and the screen, or `busy` before the first frame |
| `wait [<quiet> [<most>]]` | Waits until a frame has arrived, no key is waiting or being answered, and no frame has arrived for `<quiet>` milliseconds, 250 unless given; at most `<most>` milliseconds, 10,000 unless given, each up to 600,000. It holds up no other command. | `ok` and the screen, or `busy` and the screen when `<most>` passed first |
| `stats` | Reads, since the last `stats`: `updates <count> gap <ms> pending <count>`, then `key <command> queued <ms> answered <ms> total <ms>` for each key answered, then `keys <count> median <ms> worst <ms>` when any was; then starts counting afresh. | `ok` and the counts |
| `effects` | Reads, in order since the last `effects`, `clipboard <text>` for each text a plugin copied and `open <address>` for each address that would have opened; then forgets them. | `ok` and the effects |
| `quit` | Closes the application as closing the window does, once the reply is sent. | `ok`, before the stop begins |

Keys, pastes and typed text reach the plugin one at a time, each after the screen that answered the one before, exactly as in the window. A `wait` after a key therefore shows the plugin's answer to it, and a `wait` after F8 shows the reloaded plugin.

### What the driver does not do

A driven `tx` draws nothing, opens no window and needs no display. It never reads or writes the system clipboard and never hands an address to your browser or mail client: a permitted `tx.clipboard.write`, a permitted `tx.browse` and a link opened by Enter are recorded for `effects` instead, under every rule that decides whether they are permitted, and they return to the plugin as honoured ones do. A paste shortcut pastes nothing; use `paste`. Ctrl+Shift+C copies nothing. It loads, requests and decodes no picture, local or remote, so every image is laid out as one whose proportions are not known: a square one row tall on each axis it does not size itself. There is no pointer, so nothing is clicked, hovered, scrolled or selected. `fetch`, `exec`, `storage` and `plugins` act as they do with a window. It listens on no network address.

## Exit codes

| Status | When |
|---|---|
| `0` | A host command succeeded, including a `tx drive send` answered `ok`; `tx --help` or `tx --version`; an application session you ended normally; a plugin command that returned nothing. |
| `0`–`255` | A plugin command returned that number: it becomes the exit status. |
| `1` | A host failure: an unknown command or plugin, a usage error, a failed `marketplace` command, a plugin that is withheld, refused or fails to load, a failing `tx update`, a window that could not open, a socket `tx drive serve` refused, or a `tx drive send` that was answered `busy` or `error`, reached nothing, or had no whole reply in time. Also a plugin command that throws, rejects, or returns anything but a whole number from 0 to 255. |
| `130` | SIGINT stopped the application or a plugin command, once the [stop](#stopping) has finished. A host command keeps the default effect of SIGINT. |
| `143` | SIGTERM stopped the application or a plugin command, once the stop has finished. |

A driven application exits as the application does. `tx update` exits `0` when nothing failed to gather, every name matched, and every item applied or had nothing to apply, and `1` otherwise; a dry run exits by the first two alone. `tx marketplace install` exits `1` when any entry failed, after trying the rest. `tx marketplace add` exits `0` when the marketplace was installed, even if you declined to approve it.

## Migrating from tx 2

`tx` 3 replaces the Bun runtime, the React and Ink rendering and the trusted, unsandboxed plugin model of `tx` 2. Every `tx` 2 plugin has to be rewritten. This section maps each `tx` 2 facility to its `tx` 3 replacement, or says plainly that there is none.

### Before you cross

The executable asset names did not change, so **`tx update` on a 2.x installation installs 3.0.0**, and from then on no `tx` 2 plugin runs. Check that the marketplaces you depend on have a `tx` 3 version before you update.

`tx` 3 keeps what `tx` 2 left in the data directory. It lists the marketplaces in `marketplaces/`, checkouts and local references alike; it reads the configured list in `config.json`'s `marketplace` property; and it honours the pins `tx` 2 recorded as `tx.pin` in each checkout. Values `tx` 2 plugins wrote through the config capability, which `tx` 2 kept as top-level properties of `config.json`, are preserved untouched but are not visible to any `tx` 3 plugin; to carry one over, write it by hand into its own file, `storage/<marketplace>/<plugin>/<key>.json` with the key escaped as [Storage](#storage) describes. A `plugins` property a development build of `tx` 3 wrote into `config.json` is likewise kept and read by nothing. Dependencies `tx` 2 installed into a checkout are left where they are and never read. Nothing a `tx` 2 marketplace declares needs approval, since `tx` 2 had no capabilities; a rewritten one that declares some is withheld until you approve it.

No `tx` 2 plugin runs under `tx` 3 with any access, and none fails silently. Each ends in a diagnostic by one of these routes:

- its marketplace declares a `tx` range that excludes 3, and is refused before any of its code is read, naming the range;
- its manifest element carries `package`, and the marketplace is refused, saying the plugin targets an earlier major version;
- it imports a value from `@fx/tx` or a subpath of it, and fails to load, saying it targets an earlier major version;
- otherwise it fails with whatever stops it first: an import of a package name or a `node:` module refused as not relative, or "the plugin offers nothing", because a default export offers nothing.

Only the first three name the earlier major version, which is why a marketplace should declare its range.

### Keep tx 2 users working

If you maintain a marketplace, do this on its `tx` 2 line **before `tx` 3 ships**:

1. Declare `"tx": "^2.0.0"` (or any range that excludes 3) on the default branch, in a release commit with a `version`.
2. Record that release in the `versions` history of a later commit on the default branch, as [Take part as a marketplace publisher](#take-part-as-a-marketplace-publisher) describes.

`tx` 3 then refuses the marketplace with a diagnostic naming `^2.0.0` instead of failing obscurely, and adding it under `tx` 3 fails with the same reason, installing nothing. When the rewrite lands, raise the range on the default branch to `^3.0.0` and keep the `tx` 2 releases in the history:

```json
{
  "version": "2.0.0",
  "tx": "^3.0.0",
  "versions": [
    { "version": "1.5.0", "ref": "9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a0b", "tx": "^2.0.0" }
  ],
  "plugins": [{ "name": "notes", "entry": "plugins/notes/index.ts" }]
}
```

`tx` 2 installations, which read the same fields, keep a `tx` 2 release: adding the marketplace installs `1.5.0`, and an existing installation is held on the `tx` 2 line. `tx` 3 installs and updates to the rewrite, and a `tx` 3 user whose checkout is still on an earlier commit of the same branch moves forward to it on the next `tx update`.

### The plugin entry and the initialization API

A `tx` 2 entry default-exported a `Plugin` function that received an initialization API. A `tx` 3 entry is a module that calls `tx.mount`, `tx.command` or `tx.provide` at its top level. A default export is ignored.

| tx 2 | tx 3 |
|---|---|
| `export default` a `Plugin` | Top-level calls to `tx.mount`, `tx.command`, `tx.provide`. |
| `import type { Plugin } from "@fx/tx/plugin"` | No import: the declarations are global. See [Type-check a plugin](#type-check-a-plugin). |
| `identity` (`name`, `parent`) | None. A plugin's name is its manifest `name`; it cannot read it. A provider learns who calls it from `call.caller`. |
| `env` | None. A plugin has no environment variables. A program run through `exec` gets yours. |
| `context.cwd` | `invocation.cwd`, in a command. `exec` defaults to the same directory. |
| `context.stdin`, `stdout`, `stderr` | `invocation.read()`, `invocation.out()`, `invocation.err()`, and `invocation.terminal` for whether each is a terminal and the width. |
| `context.env` | None. |
| `context.plugin` | None. |
| `dependencies.tx.version` | `tx.version`. |
| `dependencies.react`, `dependencies.ink` | None. A screen is a [described tree of nodes](#the-description). |
| `dependencies.commander` | None. A command receives its arguments unparsed. |
| `dependencies.versions` | None. There are no shared libraries to version. |
| `command(build)` with a commander namespace, subcommands, arguments, options and generated help | `tx.command(run)`, once: `run` receives `invocation.args` exactly as typed and parses them itself, subcommands included. There is no generated help; root usage lists the plugin's manifest `description`. |
| `plugin(definition)` for child plugins | None. Each plugin is an element of the manifest; a marketplace declares as many as it needs. |
| `register(key, value)`, `registrations(key)` | [Provided capabilities](#provided-capabilities): `provides` and `uses` in the manifest, `tx.provide(functions)` and `tx.use(name)`. A provider is a plugin name, not a key; there is one per name; calls are asynchronous and carry plain data, never live objects; and using one is approved. |
| `update(participant)`, `updaters()` | None. `tx update` updates installed marketplaces and the executable only; a plugin cannot add an item. |

A `tx` 2 greeting command, `tx greet hello [name] --loud`, becomes:

```ts
const hello = (invocation: Invocation, rest: readonly string[]): number => {
  const name = rest.find((argument) => !argument.startsWith("--")) ?? "world";
  const greeting = `Hello, ${name}!`;
  invocation.out(`${rest.includes("--loud") ? greeting.toUpperCase() : greeting}\n`);
  return 0;
};

tx.command((invocation: Invocation): number => {
  const [subcommand, ...rest] = invocation.args;
  if (subcommand === "hello") {
    return hello(invocation, rest);
  }
  invocation.err("usage: tx greet hello [name] [--loud]\n");
  return 1;
});
```

### Published specifiers

`@fx/tx/plugin` and the five capability contracts `@fx/tx/config`, `@fx/tx/dialogs`, `@fx/tx/theme`, `@fx/tx/theme-override` and `@fx/tx/grid` are gone. The `@fx/tx` package now carries only the global declarations of the `tx` 3 API. An import from `@fx/tx` or any subpath of it that survives type removal is refused when the plugin loads, with a diagnostic saying the plugin targets an earlier major version of `tx`; a type-only import is removed with the other types, so delete it.

### Rendering

`tx` 2 plugins rendered with the host's React and Ink, in your terminal. `tx` 3 draws its own window of monospace cells, and a plugin returns a plain description from `view(size)` each time `tx` asks. There are no components, hooks, effects or render sessions: keep state in module variables, change it in `key`, `event` and continuations, and describe it in `view`. Ink's `useInput` becomes `key`; `useWindowSize` becomes the `size` given to `view`; `<Box>` and `<Text>` become `row`, `col`, `box` and `text`. A command that needs the user calls `invocation.open` to hand over to the screen instead of drawing in the terminal.

### Config

| tx 2 | tx 3 |
|---|---|
| `registrations<Config>("@fx/tx/config")` | `tx.storage`, after declaring `"storage": true` and its approval. |
| `define(key, isValid)` | None. Validate what you read in your own code. |
| `read(key)`, `write(key, value)` | `tx.storage.read(key)`, `tx.storage.write(key, value)`, plus `tx.storage.remove(key)` and `tx.storage.list(prefix?)`. Values are JSON plain data, one file per key. |
| One document shared by every plugin's keys, at the top level | One file per key under `storage/<marketplace>/<plugin>` in the data directory, and a plugin can reach only its own; `config.json` holds only what `tx` keeps. 4 MiB per value and 64 MiB per plugin by default, with approved bounds up to 128 MiB and 512 MiB respectively. |

### Theme and theme overrides

| tx 2 | tx 3 |
|---|---|
| `registrations<Theming>("@fx/tx/theme")`, `theme(stream)`, `appearance(variable)` | Name the variable in a node's `variable` or a grid cell's. There is no theme API; a plugin cannot read an appearance. The same nine variables exist. See [Theming](#theming). |
| The colour decision for a stream | Made by `tx` for text printed by `tx.grid.print`, from the request's `colour`, `NO_COLOR`, `FORCE_COLOR`, `TERM` and whether standard output is a terminal. In the window colour is always on. |
| `ThemeOverride` registered under `@fx/tx/theme-override` | None. Theme overrides are removed in `tx` 3.0.0, and a plugin cannot change the theme. Set `fg`, `bg` and `bold` on your own nodes where you need a specific look. |

### Dialogs

| tx 2 | tx 3 |
|---|---|
| `dialogs.select(request)`, `dialogs.input(request)` in a command | `tx.select(request)`, `tx.input(request)`, from a screen only. A command calls `invocation.open` and asks from the screen. |
| `dialogs.Select`, `dialogs.Input` embedded with `EmbeddedProps` | `select` and `input` nodes: `request` as before; `id` names the dialog; `focus` replaces `isActive`; sizing `width` and `height` replace the props; `keyHints` as before; `onSubmit` and `onCancel` become `submit` and `cancel` events delivered to `event`. Mount a new component becomes describe a new `id`. |
| Request: `message`, `options`, `label`, `cells`, `headers`, `filter`, `expand`, `multiple`, `selected`, `fields`, `dialog` | The same members and meanings. |
| Result: `value`, `values`, `selected` | The same, except that values cross as copies: plain data only, equal rather than identical. |
| Escape or Ctrl-C cancels | Escape only. Ctrl-C is an ordinary key. |
| Required interactive standard input and error | Drawn in the `tx` window; there are no streams involved. |

### Grid

| tx 2 | tx 3 |
|---|---|
| `grid.print(request)` with a `stream` | `tx.grid.print(request)` in a command, always to standard output, against the terminal's width or 80 columns. A `colour` member replaces the `colour` option. |
| `grid.select(request)` | `tx.grid.select(request)` from a screen, or a `grid-select` node. Rows, values, actions and the `"action" in selection` test are unchanged. |
| `grid.Grid` component with `GridProps` | A `grid` node; `width` is its sizing. |
| `grid.SelectGrid` component with `SelectGridProps` | A `grid-select` node with `id`, `focus`, `keyHints` and sizing, reporting through `event`. |
| Starting a process after a selection with Bun | `tx.exec`, for a declared program; `attach: true` in a command hands it the terminal. |

### Commands and namespaces

A `tx` 2 plugin claimed one commander namespace, and `tx` dispatched its subcommands, options and help. A `tx` 3 plugin offers at most one command, named by its manifest `name`, and receives every argument after that name unchanged, `--help` and `--version` included. Two marketplaces declaring one name no longer collide at load: the marketplace whose name sorts first owns it, and the other's plugin is reported as hidden. `tx` with no arguments now opens the application instead of printing usage.

### Dependencies, manifests and access

| tx 2 | tx 3 |
|---|---|
| npm dependencies, `bun install`, lifecycle scripts, the manifest `package` member | None. A `package` member makes the manifest invalid with the earlier-major diagnostic. Vendor library source and import it by relative path. |
| Bare imports resolved through `node_modules` and `exports` maps | Relative imports inside the marketplace only, with the file extension spelled. |
| `tx.marketplace.json` at the root as a legacy manifest | Not read. Only `.tx/config.json` counts; a marketplace without it fails to add, and an installed one is listed as broken. |
| Unrestricted files, network, processes, environment and timers through Node and Bun APIs | Nothing ambient. Declare `fetch` origins, `exec` programs, `storage`, `clipboard` or `plugins`, and the user approves them. There is no file access or environment at all, and no timer globals: wait with `tx.sleep`, which needs no declaration. |
| `process.exit` and exit codes from dispatch | A command returns its exit status. See [Exit codes](#exit-codes). |

### Updates

`tx` 2 updated through participants contributed by its bundled marketplace and executable plugins, and let any plugin add more. `tx` 3 updates the same two kinds of item as host code, with the same `--dry-run`, names and exit codes; plugins contribute nothing. Pins, the `@<ref>` suffix, the `tx` and `versions` manifest fields, and the selection of a compatible release behave as they did, and `tx update` additionally reports plugins an update leaves withheld.
