# Web Faces

## Overview

A *face* is a plugin's [browser module](../plugin-system/index.md#browser-modules) shown as a web page. The plugin `web` serves faces: `tx web` starts the *server*, and the *shell* is the code around a face in its page. The server is not the [web target](../architecture/index.md#web-target), which runs `tx` itself in a browser.

`web` is part of the *standard marketplace*, which this repository is: a few ordinary plugins that make a new installation useful, among them a launcher. This spec owns that marketplace, the server, its addresses and pages, and what a face can count on. Plugin System owns the manifest's `web` and `webUses` and the capabilities the server uses.

**Status.** [Change 0095](../../changes/0095-ship-a-standard-marketplace.md) implemented the marketplace and its launcher, without its face, and [Change 0096](../../changes/0096-vendor-react.md) the React it carries. [Change 0097](../../changes/0097-serve-web-faces.md) implemented the server, its addresses and pages, `tx:web`, the global `tx` and what is shown when a face fails, and put `web` in the manifest. [Change 0098](../../changes/0098-relay-requests-of-web-faces.md) implemented the relay, credentials, and `tx.fetch` and `tx.storage` in a face. [Change 0099](../../changes/0099-keep-open-pages-current.md) implemented what keeps an open page current, `useLive` and updating on a push. [Change 0100](../../changes/0100-find-and-write-faces.md) implemented the launcher's face, the palette, `usePlugins` and `useCommands`, the example `notes`, and `tx web types`. [Change 0103](../../changes/0103-say-why-live-updates-are-off.md) implemented `watchError` of `useLive`, and `events`. [Change 0104](../../changes/0104-let-a-face-declare-its-own-uses.md) implemented what holds back a face alone, for what only it uses. [Change 0105](../../changes/0105-load-once-when-a-watch-opens.md) implemented `watchFirst` of `useLive`. [Change 0108](../../changes/0108-keep-state-in-a-faces-address.md) implemented `useQuery`, the `query` of `href` and `navigate`, and `keepScroll`. [Change 0109](../../changes/0109-name-a-web-that-is-too-old.md) implemented what a page says about an import the running `web` does not offer, and what holds the marketplace's `version` to it. [Change 0110](../../changes/0110-say-why-a-face-is-held-back.md) implemented what a page says about a plugin that cannot run.

## Background

The host has no screens beyond approval and diagnostics, so a fresh installation opens on a notice that nothing claims the home screen.

A manifest can name a browser module, and a plugin can read installed marketplaces and accept requests, but nothing yet serves such a module, and its author cannot know what a page would give it. The browser behaviour this design relies on was tried in Chromium 161 and Firefox 162. Safari was not tried.

Related specs: [Plugin System](../plugin-system/) owns the manifest, capabilities and approval. [Updates](../updates/) owns which commit of a marketplace is installed. [Theming](../theming/) owns the theme whose colours a page is given. [Config](../config/) owns `tx.storage`.

## Requirements

### The Standard Marketplace

- The repository `fx/tx` MUST be a marketplace: its manifest is `.tx/config.json` at the repository's root, and each plugin's files are under `plugins/<name>/`. `tx marketplace add fx/tx` installs it.
- Its plugins MUST be ordinary ones. They are installed, approved, withheld and removed like any other, use only the published plugin API, and get nothing from the host that another marketplace's plugin could not declare. `tx` MUST NOT install the marketplace by itself.
- The manifest MUST declare a `version` and a `tx` range. The lowest version the range admits MUST be a released one, and every plugin MUST work on it. The range MUST admit the version the repository's own build reports.
- A host change a plugin needs MUST therefore be released before the plugin uses it. The pull request that begins to use it MUST raise the range and the `version`, and MUST add to `versions` the last commit of the default branch that supports the earlier range, so an earlier `tx` is still offered that commit under [Updates: Compatible Marketplace Versions](../updates/index.md#compatible-marketplace-versions).
- A `tx` up to 3.5.0 that does not know a capability the newest manifest declares refuses that manifest before it reads `versions`. It is therefore not offered the earlier commit, and an installation it already has stays at the commit it is at. A later `tx` reads the range and `versions` first and is offered it.
- An unpinned installation follows the default branch, so every merge publishes. A plugin MUST enter the manifest only once it is usable, and every later merge MUST leave it so.
- A pull request with which `web` gives a face something it did not have MUST raise the manifest's `version`: a member or an option of `tx:web` or of the global `tx`, a newer React, or a key of a plugin's `web` that it acts on. Validation MUST hold the `version` to the declarations [`tx web types`](#declarations-for-authors) prints, so that they cannot change unnoticed. Such a pull request adds an entry to `versions` only if it also raises the range: an entry with the newest manifest's own range would serve no `tx`.
- The demonstration marketplace, `plugins/demo`, is a marketplace of its own and MUST NOT be listed in this manifest.

#### Scenario: An earlier tx stays served

- **GIVEN** a running `tx` that the range on the default branch no longer admits, and that an entry of `versions` does, and which is later than 3.5.0 or knows every capability the manifest there declares
- **WHEN** the user adds the marketplace
- **THEN** the commit that entry names is installed, and its plugins run

### The Launcher

- The plugin `launcher` MUST claim the home screen and declare `plugins` and no other capability.
- It MUST list every other plugin `tx.plugins.list` reports with an `entry`, in the order given, with its description. Typing MUST narrow the list by name and description, as [Dialogs: Filtering](../dialogs/index.md#filtering) states, and Enter MUST open the chosen one.
- It MUST say so when there is nothing to list and when nothing matches.
- It MUST also have [a face](#the-page), which does the same for the plugins that have a served face, itself left out. Whether `/` leads to it is decided under [Addresses](#addresses).

### React

[Browser modules](../plugin-system/index.md#browser-modules) written in JSX import `react/jsx-runtime`, which a browser cannot find by itself. The marketplace carries React so that a page can offer it.

- The marketplace MUST carry React as ES modules a browser loads with no build step: `react`, `react/jsx-runtime`, `react-dom` and `react-dom/client`. They MUST share one instance of React.
- They MUST be React's production builds. The code inside each MUST be the file npm publishes, byte for byte. What is added around it MUST only turn it into an ES module: before it, imports and the names CommonJS code expects; after it, exports.
- The marketplace MUST record, for each file, the package, its version, the integrity npm states for the package, the digest of the file and the names it exports. The record and the files MUST agree, and validation MUST check that without a network.
- The marketplace MUST carry the type declarations of the same modules in one file generated from npm's, with their licences kept. Its record MUST hold the integrity npm states for each package and the digest of the generated file, checked in the same way.

### The Server

- The plugin `web` MUST offer the command `tx web [--listen <ip:port>] [--host <name>]...`, which serves faces over HTTP until it is stopped. It MUST listen on `127.0.0.1:7350` unless told otherwise, and MUST print the address it serves once it accepts connections.
- `--listen` takes an address as [Plugin System: Accepting Requests](../plugin-system/index.md#accepting-requests) defines one. An unknown option and a malformed value MUST be reported on standard error with status 2, and an address that cannot be used with status 1.
- A request whose `Host` is not an IP address, `localhost`, or a name given with `--host` MUST be answered with status 421 and a text naming `--host`. Ports are not compared. Behind a proxy that passes on the public name, that name is the one to give.
- Only `GET` and `HEAD` are answered, except where an address in the table below says otherwise; any other method MUST be answered with status 405.
- Every answer `web` gives MUST carry `cross-origin-resource-policy: same-origin`, `x-content-type-options: nosniff`, `referrer-policy: no-referrer` and a content policy, and none MAY carry a CORS header. The policy of a face's page is the one below, and that of every other answer `default-src 'none'; frame-ancestors 'none'`.

```text
default-src 'none'; script-src 'self' 'sha256-<import map>'; style-src 'self' 'unsafe-inline';
img-src 'self' data: blob: <the images origins the face and its providers declare>;
font-src 'self' data:; media-src 'self' blob:; connect-src 'self';
form-action 'self'; base-uri 'none'; frame-ancestors 'none'
```

- An `images` origin that is an IPv6 address is left out, because a content policy has no form for one.
- What is installed MAY be up to 2 seconds old: an approval, a removal or an update made elsewhere MUST be honoured within that time, with no restart.

#### Scenario: A name that was not given is refused

- **GIVEN** `tx web` running with no options, and a page on `attacker.example.com`, a name made to resolve to `127.0.0.1`
- **WHEN** that page requests `http://attacker.example.com:7350/notes`
- **THEN** the answer is status 421, and nothing about any plugin is in it

### Addresses

| Address | What it answers |
|---|---|
| `/` | A redirect to the start face, or a page listing the faces |
| `/<plugin>[/<argument>...]` | The page of that plugin's face |
| `/-/m/<marketplace>/<commit>/<path>` | A file of a cloned marketplace, as committed |
| `/-/m/<marketplace>/live/<path>` | A file of a live marketplace, as it is now |
| `/-/shell/<commit or live>/<path>` | The shell's files and [React](#react)'s |
| `/-/check/<plugin>` | The first problem in a face's modules, for [the page to show](#when-a-face-fails) |
| `POST /-/fetch/<plugin>` | A face's [request to another origin](#requests-to-other-origins) |
| `/-/events` | A stream that tells [a shown page](#keeping-a-page-current) what is installed |
| `POST /-/hook/<marketplace>` | [An update](#updating-on-a-push) of that marketplace |

- Each part of the path after the plugin's name is one argument, percent-decoded, in order, empty ones included, except that one `/` at the end MUST be dropped: `/notes` and `/notes/` give none, and `/notes//` gives one empty argument. In `/notes/tag/a%2Fb/` they are `tag` and `a/b`. A part that does not decode to text MUST be answered with status 400.
- `.` and `..` cannot be arguments, because browsers remove them from an address.
- The server MUST NOT interpret arguments, a query or a fragment. Arguments approve nothing. A face SHOULD show what they name rather than act on it, for the reason [Architecture: Why an Address May Carry Arguments](../architecture/index.md#why-an-address-may-carry-arguments) gives.
- `/` MUST redirect to the first plugin with a face that declares `home`, in the order [Plugin System: Home Screen](../plugin-system/index.md#home-screen) sets, whether or not it has an `entry`. With none, it MUST answer with a page that lists every face with its description and a link. Neither answer MAY be stored.
- A `.ts`, `.mts`, `.tsx`, `.js` or `.mjs` file MUST be served as the JavaScript [Plugin System: Reading Marketplaces](../plugin-system/index.md#reading-marketplaces) makes of it, its specifiers unchanged. A `.css`, `.json`, `.svg`, `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.avif`, `.ico`, `.woff` or `.woff2` file MUST be served as it is. Any other extension, a path with a part that begins with `.` or holds a `\`, and a marketplace none of whose faces is served MUST be answered with status 404.
- `.` and `..` in a path the manifest gives are resolved as text, as a browser resolves them in an address, and not through symbolic links, and an empty part, as in `a//b`, is dropped, as a file system drops it.
- A file at a commit MUST be served as immutable and private to the browser. One of an earlier commit is served for as long as the host still reads it and the marketplace has a face that is served; after that, an open page that asks for one has to be loaded again. A live file MUST NOT be stored, so an edit shows when the page is loaded again.
- A file that cannot be read MUST be answered with status 404 and the host's reason, and a module that does not parse with status 422 and its problem. Neither answer MAY be stored.
- The shell and React MUST be served as they were when the command started. A new version of `web` therefore takes effect when `tx web` is started again; an update of a face needs no restart.

#### Scenario: A page outlives an update

- **GIVEN** an open face that imports a module only when a button is pressed, and an update that has moved its marketplace since, a face of which is still served
- **WHEN** the button is pressed
- **THEN** the module comes from the commit the page was loaded at

### Which Faces Are Served

A plugin has a face when it owns its name and declares `web`. The first row that applies decides what its address answers. Every page but a served one MUST mount nothing and say why.

A face *uses* the plugins in its own plugin's `uses` and then those in its `webUses`, which [Plugin System: Provided Capabilities](../plugin-system/index.md#provided-capabilities) defines, and in turn those in the `uses` and `webUses` of each of them. All of these are the *providers* of the face in this spec.

| State | Status | The page names |
|---|---|---|
| No plugin of that name, or one with no `web` | 404 | The name |
| Its marketplace has a `problem` | 503 | The host's reason |
| The plugin is `withheld`, and `blocked`, under [Plugin System: Reading Marketplaces](../plugin-system/index.md#reading-marketplaces), names it | 403 | That it cannot run, and the `problem` given there |
| The plugin is `withheld`, and `blocked` is given but does not name it | 403 | `tx marketplace list`, which says why, and `tx marketplace approve <marketplace>` |
| The plugin is `withheld`, and the running `tx` gives no `blocked` | 403 | `tx marketplace list`, which says why and what to do |
| `withheldWeb`, under [Plugin System: Reading Marketplaces](../plugin-system/index.md#reading-marketplaces), names the plugin | 403 | The `problem` given there, or without one `tx marketplace list` and `tx marketplace approve <marketplace>`; and, when the plugin has an `entry`, that this does not affect `tx <plugin>` |
| It, or a provider it uses directly or in turn, declares `sandbox: true` | 501 | The plugin that asks to be kept apart |
| It, or a provider it uses directly or in turn, declares `webUses`, and the running `tx` gives no `withheldWeb` | 501 | The plugin that declares it, and that a `tx` later than the running one is needed |
| Its content policy, with the `images` origins it and those providers declare, would be over 16 KiB | 500 | The plugin, and that too many image origins are declared |
| Otherwise | 200 | The face is served |

- `sandbox: true` asks that a module be kept apart from others. The server cannot do that yet, so it MUST NOT serve such a plugin's face, nor offer it as a provider.

#### Scenario: Only the face waits for a provider

- **GIVEN** a plugin `notes`, approved together with its browser module, with a command, a face and `"webUses": { "widgets": "^1.0.0" }`, and an installed plugin `widgets` that is not approved
- **WHEN** the user opens `/notes`, approves what the page names, and opens it again
- **THEN** the first page says how to approve and loads nothing of `widgets`, the second is the face with `tx:widgets` offered, and `tx notes` runs throughout

#### Scenario: A provider is too old

- **GIVEN** an approved plugin `notes` with a face and `"uses": { "widgets": "^2.0.0" }`, and an installed plugin `widgets` whose `provides` gives version 1.0.0
- **WHEN** the user opens `/notes`
- **THEN** the page says that `notes` cannot run, which version was found and which marketplace to update, and names no `tx marketplace approve`

### The Page

- Each plugin's face MUST have a document of its own, never stored, with the plugin's name as its title. Opening another plugin loads another document; moving inside a plugin does not.
- An import map MUST offer `react`, `react/jsx-runtime`, `react-dom`, `react-dom/client` and `tx:web`, and `tx:<plugin>` for every plugin with a face that this face uses, directly or in turn. No other bare name is offered. `tx:web` is always the shell's module: the plugin that owns the name `web` is the one serving the page, and it has no face, so no provider can be meant. `tx:<plugin>` and a relative import of the same file MUST be the same module, provided the import writes the file's name with no more percent-encoding than it needs, since a browser takes two spellings of an address for two modules.
- A module SHOULD import only the providers its own plugin's `uses` or `webUses` names. A provider's module may be only a library.
- Style sheets MUST apply in this order: the shell's, those of the providers, each once and a provider's before those of the plugins that use it, and the face's own. The face MUST NOT be mounted before all have loaded, and one that cannot be loaded is [a problem](#when-a-face-fails).
- The face MUST be given an empty root and the whole page. The shell MUST add no bar, reset or layout, and MUST style only its own elements, by classes that begin with `tx-`.
- The shell MUST set `color-scheme: dark` and these custom properties on the root element, with the values of the [default theme](../theming/index.md#default-theme-colours):

| Property | Value |
|---|---|
| `--tx-background`, `--tx-foreground` | The canvas |
| `--tx-<variable>`, for each of the [theme variables](../theming/index.md#theme-variables) | The colour text of that variable is drawn in off the cursor bar, `strong` without its weight; for `cursor`, the colour of the bar |

- A provider's style sheet SHOULD NOT set these on the root element.

#### Scenario: A face uses a provider's component

- **GIVEN** a face `notes` whose plugin uses `widgets`, a plugin with only a browser module and a style sheet
- **WHEN** `notes` imports a component from `tx:widgets` that calls a React hook
- **THEN** it renders, with one React in the page, and a rule in the style sheet of `notes` wins over an equal one of `widgets`

### Writing a Face

- A face's module MUST export a React component by default, and MUST NOT export the name `then`: the page loads it with a dynamic import, and JavaScript takes a module with that export for a promise. It is rendered with `args`, the arguments of the address, and again with new ones when the address changes within the plugin. For a module with no default export, the page MUST say that the plugin offers modules only. Anything else is given to React as the component, and an error it throws is shown [like any other](#when-a-face-fails).
- The module `tx:web` MUST offer:

```ts
type Args = readonly string[];
type Routed = { readonly args: Args; readonly params: Readonly<Record<string, string>> };
type Query = Iterable<readonly [name: string, value: string]>;

/** The address of these arguments, in this plugin or another. A string is the plugin's name. */
export function href(args: Args, to?: string | { plugin?: string; query?: Query }): string;
/** Go there, as following a link would. */
export function navigate(
  args: Args,
  options?: { plugin?: string; query?: Query; replace?: boolean; keepScroll?: boolean },
): void;
/** The query of the address. */
export function useQuery(): URLSearchParams;
/** A face made of one component for each pattern. */
export function pages(routes: Readonly<Record<string, ComponentType<Routed>>>): ComponentType<{ readonly args: Args }>;
```

- `href` MUST give an address that decodes to exactly its arguments, and `href` and `navigate` MUST throw for an argument no address can carry.
- `query` is the whole query of the address: any iterable of pairs of a name and a value, such as a `URLSearchParams`, a `Map` or an array. `useQuery` at that address, and after loading it, MUST give exactly those pairs, in their order, repeated names and empty names and values included. With no pairs, or without `query`, the address MUST have no `?`. Half of a surrogate pair in a name or a value MUST make `href` and `navigate` throw, as in an argument, and nothing moves then.
- An address with a query MUST stay readable. Each pair is written `name=value`, with the `=` also when one of them is empty, and pairs are joined by `&`. A space is written `+`. ASCII letters and digits, `- . _ ~ ! $ ( ) * , / : ; ? @` and, in a value, `=` MUST be written as they are. Everything else MUST be percent-encoded as UTF-8.
- `useQuery` MUST work in any component below the face's own, whatever is between them, a `memo` and `pages` included. When the query changes within the plugin, by `navigate`, a followed link, back or forward, the component MUST be rendered again, with the new query in the same render as the new `args`. Each use of the hook MUST have an object of its own, and MUST get the same one until the query changes.
- With `keepScroll: true` and an address of the same plugin, `navigate` MUST leave out the step that goes to the top, with `replace` and without. The browser itself may still move the page when the new content is too short for the position. For the address already shown, if it is one of the same plugin, `navigate` MUST then neither load a page nor add an entry to the history, and MUST render the face only if the face has changed the address through `history` by itself and was not rendered since. Without `keepScroll`, `navigate` to the address already shown loads the page. For an address of another plugin, `navigate` MUST load the page, also when the face has already put that address in place through `history`, and `keepScroll` has no effect.
- A pattern of `pages` is parts joined by `/`, each fixed text or `:name`, which stands for exactly one argument and gives it in `params`; `""` matches no arguments. Compared from the left, a fixed part MUST win over a named one, whatever the order they are written in. Two patterns that match the same arguments and differ only in names, or one that uses a name twice, MUST make `pages` throw, naming the patterns. When none matches, the page MUST say there is no such page.
- A plain `<a href>` is a link. The shell MUST handle an unmodified primary click that nothing has prevented, on a link with no `target` or `download`, to another path or query of the same plugin, without loading a page. Every other link is the browser's, as is one in a closed shadow root or drawn in SVG. The shell does this when the browser is about to leave the page, through the Navigation API, so a face may stop or prevent the click first; a browser without that API loads the page. A new page MUST start at the top, and going back is left to the browser.

#### Scenario: A fixed part wins

- **GIVEN** a face made with `pages({ ":id": Item, "new": Create })`
- **WHEN** the user follows `<a href={href(["new"])}>`
- **THEN** `Create` is shown without a page load, and the browser's back button returns to what was shown

#### Scenario: A filter in the address

- **GIVEN** a face at `/plugin/list` whose component below a `memo` shows what `useQuery` gives
- **WHEN** it calls `navigate(["list"], { query: [["tag", "work/urgent"], ["tag", "a&b"]] })`
- **THEN** the address is `/plugin/list?tag=work/urgent&tag=a%26b`, the component shows both tags with no page load, and it shows them again when that address is loaded

#### Scenario: Typing in a field that rewrites the address

- **GIVEN** a face that is scrolled down and keeps its height, with a field whose every change calls `navigate` with a new `query`, `replace: true` and `keepScroll: true`
- **WHEN** the user types in the middle of the field
- **THEN** the address follows, the page stays where it was, and the focus and the caret stay in the field

### The Global `tx` in a Face

- A face MUST have a global `tx` with the members of the [plugin API](../plugin-system/index.md#plugin-api), so code shared with a screen runs in both. Each member below MUST have the signature it has there and MUST refuse with the same error when the face's own plugin does not declare its capability, except `fetch`, for which a provider's declaration counts too.

| Member | In a face |
|---|---|
| `version` | The version of the `tx` that serves the page |
| `sleep` | Waits |
| `browse` | Opens a new tab that cannot reach this page, for an address [UI: Links](../ui/index.md#links) allows |
| `clipboard.write` | Writes to the browser's clipboard, over plain HTTP too |
| `plugins.list` | Lists as on the desktop |
| `plugins.open` | Goes to that plugin's address with no arguments |
| `fetch` | Sends a [request to another origin](#requests-to-other-origins) |
| `storage` | Keeps the plugin's values in this browser, by the rules of [Config: Reading and Writing](../config/index.md#reading-and-writing), apart from those of any other marketplace or plugin. They are not the values the plugin keeps where the server runs, and the browser sets the bounds. They are kept by the names of the marketplace and the plugin, and removing the marketplace does not remove them from browsers |

- `browse` and `clipboard.write` work while the user is clicking or pressing a key, as the browser judges it. What the browser itself refuses is not reported. `plugins.open` works at any time, unlike on the desktop: a page can always lead elsewhere by itself, so a check would stop nothing.
- `tx.use` MUST refuse, saying to import `tx:<plugin>` instead. Every other member MUST refuse, saying that a browser does not provide it.

### When a Face Fails

- A failure MUST stay in its own page, which shows it in place of the face. Loading the page again is the way to try again.
- When rendering throws, the page MUST show the message and the components it came through.
- When a module cannot be loaded, the page MUST show the browser's own message and the first problem found by following the face's static imports, with file, line and column where known: a file that does not parse, JSON included, or is missing, a specifier the page does not offer, a `tx:<plugin>` its plugin does not declare in `uses` or `webUses`, or a provider with no face. The search reads what is installed when it runs, so after an update or an edit it may find something else, or nothing. It follows relative specifiers and the ones the page offers, reads at most 1,000 files, and finds nothing beyond them.
- When a page fails and the `web` installed is no longer the one that is running, the page MUST also say that `web` was updated and that `tx web` has to be started again.
- When a face imports a name that a module does not export, and the browser's message says that the module is `tx:web` or one of React's, the page MUST also say that the running `web` does not offer the name, that a newer one may, that `tx update` and starting `tx web` again get it, and that the name may be misspelled. This MUST be shown as well when the message does not say which module it is, as WebKit's does not. The text therefore begins with the condition that the import is from `tx:web` or React: a module of the face's own may lack a name that React does have. It MUST come only once it is known whether `web` was updated, or that this cannot be found out, and MUST give way to the sentence that it was.
- The browser's message is recognised by its wording, so another wording is shown without that advice. A member that is missing only when it is used, such as one of `import * as web from "tx:web"` or an option an older `web` ignores, is not recognised.

#### Scenario: A face is newer than web

- **GIVEN** a face that imports from `tx:web` a name the running `web` does not offer, with no newer `web` installed
- **WHEN** its page is opened
- **THEN** the page shows the browser's message, and says to run `tx update` and start `tx web` again
- **WHEN** a newer `web` is then installed, the page is loaded again, and the server answers whether `web` was updated
- **THEN** the page shows the browser's message, and says only that `web` was updated and that `tx web` has to be started again

### Requests to Other Origins

A page may connect only to its own server. The server sends a face's requests on for it, which makes it a *relay*.

- `tx.fetch` in a face MUST behave as [Plugin System: Capabilities](../plugin-system/index.md#capabilities) and [Streamed Responses](../plugin-system/index.md#streamed-responses) state for the desktop, except that a response read whole has no bound. A request MUST be rejected, saying why, when its body is over 8 MiB or would take the bodies the server holds at once past 64 MiB, and when its address and headers, or the headers of its response, are over 32 KiB.
- A request MUST reach only the origins that the face's plugin and the providers it uses, directly or in turn, declare for `fetch`, a redirect included. That is what approving the plugin and its browser module showed. `origins` on the request narrows this further, as it does on the desktop.
- A request in the name of a plugin whose face is not served MUST be refused, also from a page opened earlier.
- The relay MUST NOT send on a request that a page of another site could have made, nor a `host` header from the face: the request names the host of the address that was checked.
- When a face closes a response or its page goes away, the connection to the origin MUST be closed, at the latest when the final response, redirects followed, begins or the request fails by itself.

### Credentials

- `tx web credential set <origin> [--header <name>]` MUST store the value it reads from standard input, without a line break at its end, as the credential of that origin, in place of an earlier one. The header is `authorization` unless one is named, so the value is then all of it, such as `Bearer <token>`; `host`, `content-length` or `transfer-encoding` MUST be refused, and so MUST a value that is empty or not one line of printable ASCII. `tx web credential list` MUST print each origin and its header and never a value, and `tx web credential remove <origin>` MUST remove one. Origins MUST be compared as those declared for `fetch` are, so `https://API.example.com:443` and `https://api.example.com` are one.
- The relay MUST add the credential to every request a face makes for an address on its origin, in place of a header of that name from the face. A change MUST count for the next request, with no restart.
- A credential MUST NOT reach another origin by a redirect: the redirect is followed without it, and without a credential of the origin it leads to, or not at all.
- `web` MUST NOT put a credential in any answer or output of its own. The relay MUST leave `set-cookie` out of what it passes back, since a cookie given for a credential can be one itself. An origin that repeats what it was sent in any other way still shows it to the face.
- Credentials are values in the plugin storage of `web`, [unencrypted](../config/index.md#plugin-storage).

#### Scenario: A token the browser never has

- **GIVEN** a face whose plugin declares `https://api.example.com` for `fetch`, and a credential set for that origin
- **WHEN** the face calls `tx.fetch` for an address there, and then for one on `https://other.example.com`
- **THEN** the first request arrives with the credential, which is nowhere in the page, and the second is refused with nothing sent

### Showing What Changes Elsewhere

- `tx:web` MUST offer the hook `useLive`, and `events`, which makes a `watch` of an event stream:

```ts
/** What tx.fetch with stream: true resolves with is one. */
type Watched = { readonly body: AsyncIterable<unknown>; close(): void };
type Live<T> = {
  readonly value: T | undefined;
  readonly error: unknown;
  readonly watchError: unknown;
  readonly reload: () => void;
};
type ServerEvent = { readonly type: string; readonly data: string };
type Events = Watched & { readonly body: AsyncIterable<ServerEvent> };

export function useLive<T>(
  source: { load: () => Promise<T>; watch?: () => Promise<Watched>; watchFirst?: boolean },
  deps: readonly unknown[],
): Live<T>;

/** An event `wanted` is false for is not given; without it, all are. */
export function events(stream: FetchStream, wanted?: (event: ServerEvent) => boolean): Events;
```

- `load` MUST be called when the component mounts, when `reload` is called, when `deps` change, when the page is shown again, when `watch` has opened, and for each item of its `body`, whose content is not looked at. `watchFirst` changes when some of these load, as stated below. One load MUST run at a time for the current `deps`, and one more after it when anything asked meanwhile.
- `value` MUST stay while a later load runs or fails. `error` is why the last load failed, and `undefined` once one succeeds. When `deps` change, both and `watchError` MUST start again as `undefined`, and what was asked with the earlier ones MUST be dropped.
- When `watch` is given, then whenever the component is mounted and the page is shown, one MUST be open, opening or waiting to be tried again for the current `deps`, so it is called again when the page is shown again or `deps` change; otherwise there MUST be none. One that is no longer wanted MUST be closed at once, or as soon as it has opened. When a wanted one ends or fails, `watch` MUST be called again after 1 second, doubling to 30 seconds and starting over once one has stayed open that long.
- `watchError` MUST be `undefined` until a wanted `watch` rejects or throws, or what it gave breaks or ends, and then the reason, or an `Error` that says the watch ended when there is none. It MUST stay, through each try and while the page or an `Activity` hides the component, until a later failure of a wanted one replaces it, a wanted one has opened, or `deps` change. One that is no longer wanted MUST NOT change it, whether it opens, fails or is closed. A change of `watchError` MUST NOT itself cause or prevent a load, and `error` and `watchError` MUST NOT affect each other; that a failure of `watch` ends the wait of `watchFirst` with a load is the one exception.
- With `watchFirst: true` and a `watch`, the load that is due because the component mounts, `deps` change, or the page or an `Activity` shows the component again MUST wait until `watch` has opened or failed, and at most 2 seconds:
  - When `watch` opens, during the wait or later, `load` MUST be called as for any `watch` that opens. During the wait, that call takes the place of the one that waited.
  - When `watch` fails during the wait, or the 2 seconds pass, `load` MUST be called at once. A failure after the wait MUST NOT cause a load.
  - `reload` during the wait MUST call `load` at once and end the wait. One called before the hook has started, as in a layout effect of the first render, is part of the load that waits.
  - When the page or an `Activity` hides the component, the component goes or `deps` change, the wait MUST end without a load. For a component that mounts while the page is hidden, the wait MUST begin when the page is shown, with no load before unless `reload` is called.
  - A load that something else asked for, such as one still due from before the page was hidden, MUST NOT wait.
- Without a `watch`, `watchFirst` MUST have no effect.
- `events` MUST give the events of the stream as the HTML standard [interprets an event stream](https://html.spec.whatwg.org/multipage/server-sent-events.html#event-stream-interpretation), wherever the stream is cut into pieces, and each as soon as the line that finishes it has ended. Comments, events with no `data` line, one unfinished at the end, and the fields `id` and `retry` are not given. When the status is not 200, it MUST close the stream and throw an error that names the status, also when closing fails. When `wanted` throws, the `body` of `events` MUST fail with that. `close`, and a reader that leaves, also before it has read anything, MUST close the stream, once however often it is closed, and leave the iteration of the stream's own `body` if it has begun, so that one that wraps another can clean up. After that the `body` of `events` MUST be at its end, a read that was waiting included, also when closing the stream fails, and `wanted` MUST NOT be called again.

#### Scenario: A service that refuses the stream

- **GIVEN** a face whose `load` succeeds and whose `watch` gives `events` of a response with status 429
- **WHEN** the face is open
- **THEN** `value` is what `load` gave, `watchError` names the status, and it is `undefined` again once a later try has opened

#### Scenario: One load for a page that opens

- **GIVEN** a face that calls `useLive` with a `watch` and `watchFirst: true`
- **WHEN** the face is opened, and later hidden and shown again, and each time the first try of `watch` opens within 2 seconds
- **THEN** `load` is called once each time, after `watch` has opened, and a change after that calls it again

### Keeping a Page Current

This is for the page of a face, once its shell runs. The list of faces, and a page that says why a face is not served, are plain documents, current when loaded.

- A shown page MUST learn of a change in what is installed without asking again. `tx.plugins.list` in a face answers from the same knowledge.
- A page MUST know what is installed from the moment it is loaded, without asking. A hidden page MUST hold no connection for this, one opened hidden included, and MUST learn what is installed now when it is shown.
- When the module or a style sheet of the open face or of a provider in its page has moved to another commit, or the face or such a provider is no longer served, the page MUST show a notice with a button that loads it again. It MUST NOT load itself again, since the user may be typing.

#### Scenario: An update while a page is open

- **GIVEN** an open face with a half-filled form
- **WHEN** its marketplace is updated on the server
- **THEN** the page shows the notice, and the form is as it was until the user presses the button

### Updating on a Push

- `POST /-/hook/<marketplace>` MUST update that marketplace as [Plugin System: Reading Marketplaces](../plugin-system/index.md#reading-marketplaces) defines `update`, so it approves nothing. The body's content MUST NOT decide anything.
- `tx web hook set` MUST store the secret it reads from standard input, without a line break at its end, in the storage of `web`. A secret that is not 16 to 256 characters, all printable ASCII and none a space, MUST be refused. `tx web hook remove` MUST remove it. There is one, so a proof counts for every marketplace, and a change counts for the next request.
- A request MUST prove that it knows the secret, with `authorization: Bearer <secret>`, or with `x-hub-signature-256`, the HMAC-SHA256 of the body as [GitHub](https://docs.github.com/en/webhooks/using-webhooks/validating-webhook-deliveries) sends it. For a body within the bound, without proof or with no secret set, the answer MUST be status 403, whether or not the marketplace exists, and nothing is done. The comparison MUST take as long whatever the first difference is.
- A body over 1 MiB MUST be answered with status 413 before any proof is looked at. While 16 MiB of bodies wait to be checked, a request MAY be answered with status 503 before its proof is looked at, and nothing is done.
- After the proof, the answer MUST come once the update has ended, and an update MUST go on when the client stops waiting:

| Status | Answer |
|---|---|
| 200 | `{"commit", "moved", "detail"}` as JSON, as `update` resolved |
| 404 | No marketplace of that name is installed |
| 409 | The marketplace is a live one, which has nothing to update |
| 502 | The host's reason why the update was blocked or failed |

### The Palette

- Ctrl+K, or ⌘K, MUST open a dialog in the page of every served face, one that failed or offers modules only included, unless the face has prevented that key press or stopped it on its way to the window. With Alt or Shift the key is the face's.
- It MUST list the commands the open face offers and then the plugins with a served face, in the order of `tx.plugins.list` and with their descriptions, whatever the open plugin declares. Typing MUST narrow both by name and description, as [Dialogs: Filtering](../dialogs/index.md#filtering) states for cells. It MUST say so when nothing matches. Here and in [the launcher](#the-launcher)'s face, the row Enter would choose MUST be exposed to assistive technology.
- Enter, or a click, MUST close it and then open the plugin or run the command, if it is still offered. Escape MUST close it. Either way the focus and the selection MUST first be again what they were. While it is open, key presses in it MUST NOT reach the face's own listeners, except those the face has set for the capture phase. What follows the key press that closed it, its repeats and its release, MUST be kept from all of the face's listeners and have no other effect in the page, until the key is released or pressed anew.
- `tx:web` MUST offer the hooks behind it. The commands of a component are offered while it is mounted, and the `run` of its last render is the one called. `usePlugins` MUST have the whole list on the first render, MUST return the same frozen array until something in it changes, and MUST refuse while rendering, with the error of `tx.plugins.list`, when the face's plugin does not declare `plugins`.

```ts
type Plugin = PluginInfo & { readonly face: boolean };
type Command = { readonly name: string; readonly run: () => void };

/** What tx.plugins.list gives, with whether a face is served, and kept current. */
export function usePlugins(): readonly Plugin[];
export function useCommands(commands: readonly Command[]): void;
```

### Declarations for Authors

- `tx web types` MUST print, as one file of TypeScript declarations, the global `tx` of a face, `tx:web`, and [React](#react). With the DOM library and JSX set to `react-jsx`, a face that imports nothing else MUST type-check with that file alone.
- `tx web types <plugin>` MUST print the file the plugin's `types` names, unchanged. Such a file SHOULD stand alone, importing only names [a page offers](#the-page), because a relative import does not resolve where the output is saved. A plugin that is not installed or names none MUST be reported on standard error with status 1.

### The Example

- The plugin `notes` MUST be a complete small example: `tx notes serve` offers a list of notes on `127.0.0.1:7359`, kept while it runs, and a face shows them, adds one, and shows at once what another page added. It uses nothing but this API and React, and needs no network.
- `tx notes serve` MUST refuse a request whose `Host` is not its own address, and one with an `Origin` header, which the relay does not send. A note is added by a `POST` and a `GET` changes nothing, since a browser sends a plain `GET` for another site's page with no `Origin`. No web page can therefore write to it directly.
- When nothing answers at that address, the face MUST say to run `tx notes serve`.

## Design

### Why the Range Names Released Versions

A build made between two releases reports the version released last, so a range cannot tell it from that release. If the default branch used something not yet released, its range would either admit a `tx` that lacks it or admit no `tx` at all. Stamping the range when a release is made does not help: until then the default branch would promise what no release has.

### Why React Is Vendored

A marketplace has no package manager and no build step, under [Plugin System: Why There Are No Package Dependencies](../plugin-system/index.md#why-there-are-no-package-dependencies). A content delivery network would need the internet for a page served on the same machine, and would put a third party in it. A bundler would put a build between the source and what runs, and its output could not be compared with what npm publishes.

### Why One Document for Each Plugin

The global `tx`, the import map, the style sheets and the content policy of a page are then exactly one plugin's, for as long as the document lives. A new version is taken when the page is opened, and nothing ever has to be unloaded. The cost is a page load between plugins, measured in a prototype at about 50 ms with the files cached, and 140 ms over a connection with 40 ms of latency.

### Why Arguments Are the Path

The [web target](../architecture/index.md#web-target) carries arguments in `arg` parameters because its page is one static file. Here a server answers every path, so an address can read as `/notes/42`. That leaves the query free for the state of a face, such as a filter. The server passes over it, and `href`, `navigate` and `useQuery` write and read it in the page.

### Why the Host Name Is Checked

A web page may send requests to any address, a loopback one included, but the browser keeps the answers from it unless the server allows it, which this one never does. That protection goes by name, so a page on a name its author makes resolve to this machine would count as the server's own. The browser still sends that name in `Host`, so checking it closes that way in.

### Why a Hidden Page Holds No Connection

A browser counts its six connections to a plain-HTTP server over all its tabs. In a prototype with two streams in each page, the fourth tab showed nothing. With hidden pages holding none, ten tabs loaded in Chromium and held one stream among them. Firefox was tried with the hidden state simulated. A script shared by all tabs would hold one stream too, but it is a second program to serve and to keep fitting the pages that are open.

### Why a Face Does Not Declare Which `web` It Needs

A declared version would be compared with the `web` that is installed, but a page runs the one that was started, and after an update the two differ. Naming `web` among the providers would not do either: it would give the face the reach of `web`, which declares `fetch` as `true`, and the user would have to approve that. A `tx` up to 3.7.0 does not know `webUses` at all. An author who forgets the declaration, or gives too low a version, would still leave the reader with the browser's message, so the page has to explain that message in any case.

### Trust

Modules in one page share everything, as [Plugin System: Constraints](../plugin-system/index.md#constraints) states. A page holds one face and the providers its plugin uses, so together they are what the user approved for that plugin. All pages share one origin, though, and with it the browser's storage, and any of them can ask the relay in any plugin's name. The plugin named says what a request may reach, not who really asks. The checks of declared capabilities help an author notice a missing declaration; they are not a wall. Installing a plugin with a face, which asks for no approval when `web` is all it declares, is therefore trusting it with everything any served face can reach, with the stored credentials.

Files belong to the marketplace, not to a plugin. A face runs whatever of its own marketplace it imports by relative path, with its own reach, as a plugin on the desktop does. Withholding a plugin or its face, or refusing it for `sandbox: true`, therefore withholds its page and its `tx:` name, not its files.

There is no sign-in. Whoever can reach the address can open every face and read files of every marketplace that has one, the source of plugins that run on the server included. They can also send requests to every origin a served face may reach, with the stored credentials; where one declares `true`, that is any address the server's machine can reach. That is why the default is a loopback address. To let others in, put a proxy with a sign-in and TLS in front, and let nothing but the proxy reach the server, or the sign-in can be passed by.

## Constraints

- The standard marketplace is not a catalog. It lists no other marketplace and recommends none, under [Architecture: Trust Posture](../architecture/index.md#trust-posture).
- A page offers one version of React, and one of `tx:web`: those the running `web` carries.
- Browsers open at most six connections to one plain-HTTP server, over all tabs. A shown page holds one, a hidden one none, and each `watch` one more, which a page hidden while it opens keeps until it has opened, so a few windows side by side can leave none for anything else. A proxy that offers HTTP/2 lifts this.
- A change to a live marketplace's files is not announced, since their addresses stay the same.
- The relay offers no cookies, no WebSockets and no streamed request bodies.
- A `tx` up to 3.7.0 does not know `webUses`, so nothing there says whether the providers it names are installed and approved. `web` still works on every `tx` its marketplace's range admits: there it refuses the faces that need `webUses` and serves all others.
- The server speaks plain HTTP. TLS and signing in belong to a proxy.

## Open Questions

- How should a module that declares `sandbox: true` be served?

## References

- [Architecture](../architecture/)
- [Plugin System](../plugin-system/)
- [Updates](../updates/)
- [Theming](../theming/)
- [Config](../config/)
- [UI](../ui/)
- [Change 0095: Ship a Standard Marketplace](../../changes/0095-ship-a-standard-marketplace.md)
- [Change 0096: Vendor React](../../changes/0096-vendor-react.md)
- [Change 0097: Serve Web Faces](../../changes/0097-serve-web-faces.md)
- [Change 0098: Relay Requests of Web Faces](../../changes/0098-relay-requests-of-web-faces.md)
- [Change 0099: Keep Open Pages Current](../../changes/0099-keep-open-pages-current.md)
- [Change 0100: Find and Write Faces](../../changes/0100-find-and-write-faces.md)
- [Change 0101: Select Past Unknown Capabilities](../../changes/0101-select-past-unknown-capabilities.md)
- [Change 0103: Say Why Live Updates Are Off](../../changes/0103-say-why-live-updates-are-off.md)
- [Change 0104: Let a Face Declare Its Own Uses](../../changes/0104-let-a-face-declare-its-own-uses.md)
- [Change 0105: Load Once When a Watch Opens](../../changes/0105-load-once-when-a-watch-opens.md)
- [Change 0108: Keep State in a Face's Address](../../changes/0108-keep-state-in-a-faces-address.md)
- [Change 0109: Name a web That Is Too Old](../../changes/0109-name-a-web-that-is-too-old.md)
- [Change 0110: Say Why a Face Is Held Back](../../changes/0110-say-why-a-face-is-held-back.md)
- [React](https://react.dev/)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-25 | Initial spec: the standard marketplace and its launcher | [0095-ship-a-standard-marketplace](../../changes/0095-ship-a-standard-marketplace.md) |
| 2026-12-25 | The marketplace carries React as ES modules, its type declarations in a generated file, and a record of both | [0096-vendor-react](../../changes/0096-vendor-react.md) |
| 2026-12-25 | The server, its addresses, the page, the face contract with `tx:web` and the global `tx`, and trust | [0097-serve-web-faces](../../changes/0097-serve-web-faces.md) |
| 2026-12-25 | `tx.fetch` in a face goes through the server, held to the declared origins, with credentials the server keeps; `tx.storage` in a face keeps values in the browser | [0098-relay-requests-of-web-faces](../../changes/0098-relay-requests-of-web-faces.md) |
| 2026-12-25 | A shown page learns what is installed and offers to load again after an update; `useLive`; a push can update a marketplace | [0099-keep-open-pages-current](../../changes/0099-keep-open-pages-current.md) |
| 2026-12-25 | The launcher's face, a palette with commands from the open face, declarations for authors, and the example `notes` | [0100-find-and-write-faces](../../changes/0100-find-and-write-faces.md) |
| 2026-12-25 | A `tx` later than 3.5.0 is offered the earlier commit even if the newest manifest declares a capability it does not know | [0101-select-past-unknown-capabilities](../../changes/0101-select-past-unknown-capabilities.md) |
| 2026-12-26 | A face also has the providers its plugin's `webUses` names, and is held back alone, with the reason and the remedy, while one of them is missing or not approved | [0104-let-a-face-declare-its-own-uses](../../changes/0104-let-a-face-declare-its-own-uses.md) |
| 2026-12-26 | `useLive` says why its watch is off, and `events` gives the whole events of an event stream | [0103-say-why-live-updates-are-off](../../changes/0103-say-why-live-updates-are-off.md) |
| 2026-12-26 | With `watchFirst`, the first load of `useLive` waits until its watch has opened or failed, for at most 2 seconds | [0105-load-once-when-a-watch-opens](../../changes/0105-load-once-when-a-watch-opens.md) |
| 2026-12-26 | The custom properties of the theme variables are their colours off the cursor bar | — |
| 2026-12-26 | A face reads the query of its address with `useQuery` and writes one with `href` and `navigate`, which can keep the scroll position | [0108-keep-state-in-a-faces-address](../../changes/0108-keep-state-in-a-faces-address.md) |
| 2026-12-26 | A page whose face imports what the running `web` does not offer says how to get a newer one; the marketplace's `version` rises with what `web` gives a face | [0109-name-a-web-that-is-too-old](../../changes/0109-name-a-web-that-is-too-old.md) |
| 2026-12-26 | The page of a plugin that cannot run gives the reason, and names an approval only where one helps | [0110-say-why-a-face-is-held-back](../../changes/0110-say-why-a-face-is-held-back.md) |
