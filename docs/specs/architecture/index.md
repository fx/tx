# Architecture

## Overview

`tx` is an extensible toolbox that looks and feels like a terminal application and is not one. It is an application that draws a grid of monospace cells itself, driven primarily from the keyboard, and it runs as a desktop window and as a web page from one codebase. Features are supplied by plugins written in TypeScript that the host runs in isolation, and plugins build on each other through the host; the host owns rendering, input, plugin isolation, approval, marketplaces, updates, and the command line. The host has no screens of its own beyond approval and diagnostics: it is a surface, and even the screen it opens on belongs to a plugin.

On the desktop the same executable is also a command-line tool: host commands manage marketplaces and updates without opening a window, and a plugin MAY offer a headless command that reads arguments and standard input, writes standard output, and sets an exit code.

**Status.** This spec describes `tx` 3.0.0, which is not yet implemented. Changes [0047](../../changes/0047-bootstrap-the-v3-host.md), [0050](../../changes/0050-add-the-web-target.md), [0052](../../changes/0052-add-the-launch-surface.md) and [0059](../../changes/0059-release-3-0-0.md) plan the work; [Change 0075](../../changes/0075-drive-tx-without-a-window.md) plans driving `tx` without a window, tracing the window, the driven tests and release check, and the site's `llms.txt`, and [Change 0088](../../changes/0088-carry-arguments-in-a-web-address.md) plans arguments in a web address.

## Background

The design rests on four decisions, each exercised by a prototype built outside this repository:

- A Rust host renders with a GPU-accelerated UI framework that targets Linux, macOS, Windows and the web from one codebase.
- Plugins are TypeScript, have their types stripped by the host, and run in an embedded JavaScript engine on the desktop and in a dedicated worker on the web.
- A plugin never touches the renderer. It returns a plain description of its screen — a tree of text, rows, columns, boxes and images measured in character cells — and the host draws it.
- The code of a plugin that the host runs starts with no access to files, the network, processes or the clipboard, and receives only what the host hands it.

The prototype was run on Linux (Wayland) and in Chromium with WebGPU. It rendered the same plugin on both, delivered keys, reloaded an edited plugin without restarting, showed a plugin's exception without taking the host down, stopped a plugin that never returned, copied text to the clipboard, and drew vector and raster images. It did not cover touch input, any browser other than Chromium, Android, iOS, macOS or Windows.

Related specs: [Plugin System](../plugin-system/) owns plugins, marketplaces and capabilities. [UI](../ui/) owns the screen description and input. [Dialogs](../dialogs/), [Grid](../grid/) and [Theming](../theming/) own the interactive and tabular nodes and their appearance. [Config](../config/) owns persisted values. [Updates](../updates/) owns `tx update`. [Web Faces](../web-faces/) owns the standard marketplace this repository publishes, and the serving of plugins' browser modules as pages.

## Requirements

### Product Shape

- `tx` MUST be an application that renders its own interface as a grid of monospace cells. It MUST NOT require a terminal emulator to display that interface.
- The host's own screens MUST be only the approval screen and its diagnostics: the screens that approve or report on plugins, which no plugin may do. Every other screen, the home screen included, MUST be supplied by a plugin through the contract [Plugin System](../plugin-system/) and [UI](../ui/) define.
- The interface MUST be fully operable from the keyboard on the desktop and on the web. Pointer input is additional: the host's own screens and every node whose spec says it answers keys MUST work without it, and a plugin is asked to keep a key for whatever it offers a click for, under [UI: Pointer Input](../ui/index.md#pointer-input).
- The same plugin source, the file its `entry` names and what that imports, MUST run unmodified on every supported platform. A browser module, under [Plugin System: Browser Modules](../plugin-system/index.md#browser-modules), is for pages `tx` does not draw and is not part of this rule. Where a platform cannot provide something a plugin asks for, the difference MUST surface as a refused capability under [Plugin System: Capabilities](../plugin-system/index.md#capabilities), never as a second plugin API.
- A failure in one plugin MUST NOT terminate the application, corrupt another plugin's screen, or prevent another plugin from running.

#### Scenario: One plugin, two platforms

- **GIVEN** a plugin installed on a Linux desktop and published with a web deployment
- **WHEN** it is opened in the desktop window and in a browser
- **THEN** both show the same screen and answer the same keys, with no platform-specific code in the plugin

#### Scenario: A failing plugin stays contained

- **GIVEN** two installed plugins, one of which throws while describing its screen
- **WHEN** the user opens the failing plugin and then the other
- **THEN** the first shows a diagnostic in place of its screen, the second works normally, and the application keeps running

### Command Line

This section applies to the desktop executable. The web target has no command line; see [Web Target](#web-target).

- `tx` with no arguments MUST open the application on the home screen, as [Application Shell](#application-shell) defines it.
- The host MUST recognise exactly two root options, `--help` (`-h`) and `--version` (`-V`), and only as the first argument.
- `--version` MUST print the version and exit successfully without reading any marketplace or running any plugin.
- `--help` MUST print root usage to standard output and exit successfully. Root usage MUST list the host commands and the name of every installed plugin, with the description its manifest declares when it declares one.
- The host MUST reserve the names `marketplace`, `update` and `drive` for its own commands, owned by [Plugin System](../plugin-system/), [Updates](../updates/) and [Driving Without a Window](#driving-without-a-window). Host commands MUST run without opening a window and MUST NOT require a display.
- Any other first argument MUST name an installed plugin. Every argument after the name belongs to that plugin, including arguments that look like options; the host MUST NOT interpret them.
- When the named plugin offers a command, `tx <plugin> [arguments]` MUST run that command headless under [Plugin System: Plugin Commands](../plugin-system/index.md#plugin-commands). When it offers only a screen, the same invocation MUST open the application on that screen and hand it the arguments. A plugin that offers neither, one that declares only a browser module included, MUST be reported as an error.
- A first argument that is neither a root option, a host command, nor an installed plugin MUST be reported as an unknown command on standard error, naming it and `tx --help`, and MUST exit non-zero.
- Resolving a name MUST read only what is installed. It MUST NOT contact a remote, and it MUST NOT run any plugin other than the one named and, when that plugin calls them, the plugins it declares it uses under [Plugin System: Provided Capabilities](../plugin-system/index.md#provided-capabilities).
- A headless invocation MUST write results to standard output and diagnostics to standard error, and MUST NOT open a window unless the command asks to open its screen.
- Exit codes: a host command or headless plugin command that succeeds MUST exit 0. A host failure MUST exit 1. A plugin command's own exit status MUST become the process exit status. An application session the user ends normally MUST exit 0. Failing to open a window MUST exit 1 with a diagnostic on standard error. A run that SIGINT or SIGTERM ends exits as the next rule states.
- While the application or a plugin command runs, the application driven by `tx drive serve` included, SIGINT and SIGTERM MUST NOT end the process at once. Each MUST begin a stop of every running plugin under [Plugin System: Stopping](../plugin-system/index.md#stopping), and once that stop has finished — ended, and its storage work done, in Plugin System: Stopping's term — the process MUST exit with status 130 for SIGINT and 143 for SIGTERM, whatever a command returns meanwhile. A repeated signal ends the wait as Plugin System: Stopping states. Host commands keep the signals' default effect.

#### Scenario: Bare invocation opens the application

- **GIVEN** a desktop session with a display
- **WHEN** the user runs `tx`
- **THEN** a window opens on the home screen, and the process exits 0 when the user quits

#### Scenario: Arguments belong to the plugin

- **GIVEN** an installed plugin `notes` that offers a command
- **WHEN** the user runs `tx notes --help list -V`
- **THEN** the command receives `--help`, `list` and `-V` unchanged, and the host prints neither its own help nor its version

#### Scenario: A screen-only plugin opens the application

- **GIVEN** an installed plugin `board` that offers a screen and no command
- **WHEN** the user runs `tx board sprint-12`
- **THEN** the application opens directly on that plugin's screen, which receives `sprint-12`

#### Scenario: Host commands need no display

- **GIVEN** a session with no display server
- **WHEN** the user runs `tx marketplace list` or `tx --version`
- **THEN** the command completes normally and no window is attempted

#### Scenario: Only the named plugin runs

- **GIVEN** three installed plugins, one of which fails whenever it is loaded
- **WHEN** the user runs a command offered by one of the other two, which uses nothing from the failing one
- **THEN** the failing plugin is never loaded, nothing about it is reported, and the exit status is the command's own

#### Scenario: Ctrl+C stops plugins before exiting

- **GIVEN** a plugin command that waits on standard input, run from a terminal, and a provider it has called, each with a stop handler
- **WHEN** the user presses Ctrl+C in the terminal
- **THEN** both handlers are called, and the process exits with status 130 once both have settled

### Application Shell

- The host MUST NOT have a home screen of its own. The home screen MUST be the screen of the plugin that claims it under [Plugin System: Home Screen](../plugin-system/index.md#home-screen), and the application MUST open on it whenever it is started without naming a plugin.
- When no installed plugin claims the home screen, also when the only ones that declare `home` have no `entry`, the application MUST show, wherever the home screen would be shown, a diagnostic that says so and says how to open a plugin by name. On the desktop it MUST also name `tx marketplace add fx/tx`, the command that installs a launcher from the [standard marketplace](../web-faces/index.md#the-standard-marketplace).
- Opening a plugin MUST replace what is shown with that plugin's screen. Exactly one plugin's screen is shown at a time.
- The host MUST reserve a small, fixed, documented set of keys for itself — quitting, returning to the home screen, reloading the plugin on screen, and copying the selection — and MUST NOT deliver a reserved key to a plugin. Every other key MUST be delivered as [UI: Keys](../ui/index.md#keys) defines.
- The reserved keys MUST be the same on every target: F9 returns to the home screen, F8 reloads the plugin on screen, and F10 quits, each pressed with no modifier; and Ctrl+Shift+C copies the selection wherever the host receives it, as [UI: Selection and Copying](../ui/index.md#selection-and-copying) defines, including on the web, where a browser may take the key for itself before the page receives it. F10 MUST do nothing on the web, where closing the page belongs to the browser.
- Root usage and every diagnostic the host shows MUST name the keys that return to the home screen, reload and quit.
- Returning to the home screen MUST NOT discard the state of the plugin being left; reopening it during the same session MUST show it as it was left. Neither that nor opening another plugin stops the plugin being left, so it is given no stop notice.
- Reloading MUST stop the plugin on screen under [Plugin System: Stopping](../plugin-system/index.md#stopping) and discard its state, and only once that stop has finished read its source again and start it afresh, without restarting the application. It MUST NOT disturb any other plugin, except the running providers the reloaded plugin uses, which stop with it, as [Plugin System: Provided Capabilities](../plugin-system/index.md#provided-capabilities) states, and except that a call another plugin makes before the stop has finished to a provider that is not running is refused, as [Plugin System: Stopping](../plugin-system/index.md#stopping) states.
- A plugin that is refused — incompatible, unapproved, invalid, or failing — MUST be shown as a diagnostic screen that states the reason and the remedy, and MUST leave the reserved keys working. A plugin that fails while a stop that ends it is in progress is the exception: it is shown no diagnostic, and [Plugin System: Stopping](../plugin-system/index.md#stopping) reports its failure.
- Quitting — F10, or a request to close the window — MUST stop every running plugin under [Plugin System: Stopping](../plugin-system/index.md#stopping), and the application MUST exit, closing its window, once that stop has finished, not before.
- From the moment a stop is asked for until it has finished, whether for a quit or a reload, the window MUST stay open showing what it showed, MUST draw nothing of its own, and MUST deliver no key, pointer event or paste to any plugin. One the user made before the stop was asked for and that is still waiting to be delivered then MUST be dropped, not delivered to the plugin a reload starts afresh; one made after the stop has finished is delivered as usual. F10, a request to close the window and F8 end or widen the wait as Plugin System: Stopping states; every other key is ignored until the stop has finished.

#### Scenario: Edit, reload, see the change

- **GIVEN** a plugin from a local marketplace source open in the application
- **WHEN** its author edits the source and presses the reload key
- **THEN** the edited plugin is on screen without the application having restarted

#### Scenario: Reserved keys never reach a plugin

- **GIVEN** a plugin that records every key it receives
- **WHEN** the user presses the key that returns to the home screen
- **THEN** the home screen is shown and the plugin recorded nothing

#### Scenario: Nothing claims the home screen

- **GIVEN** installed marketplaces none of whose plugins claims the home screen
- **WHEN** the user runs `tx` with no arguments
- **THEN** the application opens on a diagnostic that says no plugin claims the home screen, names the reserved keys, and says how to open a plugin by name and how to add the standard marketplace

#### Scenario: Keys wait while plugins stop

- **GIVEN** a plugin that records every key it receives, whose stop handler awaits `tx.sleep(1500)`
- **WHEN** the user presses F10, then `a`, then F10 again before the sleep has resolved
- **THEN** the window keeps showing the plugin's last screen, the plugin recorded no `a`, and the application exits 0 at the second F10

### Driving Without a Window

This section applies to the desktop executable. The web target has no command line; its end-to-end tests drive the built bundle in a browser engine, under [Development Conventions](#development-conventions).

- `tx drive serve <socket> [<plugin> [arguments...]]` MUST resolve its arguments and first screen exactly as `tx [<plugin> [arguments...]]` does under [Command Line](#command-line) and run what that resolves to, with the differences this section states; wherever that would open the window it MUST run the application with no window, take no connection to a display server and need none, and serve the commands below on a Unix socket at `<socket>` until the application exits. The socket MUST be created before any plugin runs, so a path that is refused fails before anything starts. When the invocation ends without opening the application — a plugin command that does not open its screen, or a refusal — it MUST exit as `tx` would, and nothing it created may be left at `<socket>`.
- The driven application MUST be the application: the same first screen, sessions, plugins, approval screen, diagnostics, reserved keys, data directory, stop on quitting and on SIGINT or SIGTERM, and exit statuses. Every key, paste and piece of typed text the driver is given MUST reach the application through the same one-at-a-time pacing the window applies under [UI: Keys](../ui/index.md#keys) and [UI: Paste](../ui/index.md#paste), and a description paced by drawing under [UI: Screens](../ui/index.md#screens) MUST count as drawn as soon as the driver has it. What a plugin is given MUST differ from a window's only as the next bullet lists: a paste shortcut delivers no text, no pointer event arrives, and no description is asked for because a picture arrived. A recorded clipboard write or address returns to the plugin as an honoured one does; a plugin that writes the clipboard and then expects a paste shortcut to paste it back can tell the difference.
- A driven application MUST NOT read or write the system clipboard, hand an address to the user's browser or mail client, draw anything, or load, request or decode a picture. Each place a spec would do one of these says what a driven application does instead, and that is the one rule that applies to a driven run: a permitted `tx.clipboard.write` and a permitted `tx.browse` under [Plugin System: Capabilities](../plugin-system/index.md#capabilities), and a link opened by Enter under [UI: Links](../ui/index.md#links), are recorded for `effects`, in the order they happened, and are subject to every rule that decides whether they are permitted; a paste shortcut reads no clipboard and pastes nothing, under [UI: Paste](../ui/index.md#paste), and text is pasted with `paste`; the screen is composed into cells and not drawn, under [UI: Drawing](../ui/index.md#drawing); and no picture is loaded, local or remote, so every image is laid out as one whose proportions are not known, never drawn and never shown as a placeholder, under [UI: Images](../ui/index.md#images) and [UI: Remote Images](../ui/index.md#remote-images). There is no pointer, so nothing is clicked, hovered or selected, and Ctrl+Shift+C copies nothing. `fetch`, `exec`, `storage` and `plugins` act as they do with a window.
- The driven application MUST start at 80 columns by 24 rows, with the cell shape the window assumes for the bundled font at its default size until it measures its own.
- `tx drive send <socket> <command> [arguments...]` MUST send one command, made of its arguments joined by single spaces with each argument's backslashes, line feeds, carriage returns and tabs escaped as `\\`, `\n`, `\r` and `\t`; MUST write the lines that follow the reply's status line to standard output; and MUST exit 0 when the reply is `ok`, and 1 when it is `busy` or `error`, when nothing answers at the path, when the socket is refused, or when the connection ends without a whole reply, saying why on standard error. It MUST give up, exiting 1, when no whole reply has arrived within 10 seconds of sending, or for `wait` within its `<most>` and 10 seconds more. It keeps the default effect of SIGINT and SIGTERM, as host commands do.

The protocol:

- A connection MUST carry one command: one line of UTF-8 ending in a line feed, of at most 4 MiB. The reply MUST be a status line — `ok`, `busy`, or `error` followed by a space and a message — then the reply's lines, each ending in a line feed, and then the connection MUST be closed. A line past the bound, or that is not UTF-8, MUST be answered with `error`.
- A command is a verb and its arguments, separated by single spaces; a text argument is the rest of the line after the verb and one space. Every argument MUST be decoded: `\\` is a backslash, `\n` a line feed, `\r` a carriage return and `\t` a tab, and any other backslash, or one that ends the line, MUST be refused.
- A command that is refused MUST be answered with `error` and MUST change nothing: no press is queued, the size is unchanged, and nothing is reset.
- Each connection MUST be served on its own, so that no connection, whatever its client does or fails to do, delays the driven application while it runs, another connection's reply, or the acceptance of a new connection. Every command MUST take effect as soon as the driver receives it, once its connection has read its whole line, and commands MUST take effect in the order the driver receives them; commands of connections that overlap in time have no order beyond that, so which of two lines sent at about the same time takes effect first is not defined. Taking effect waits for no other command and no reply: what each command does when it takes effect, and when its reply is sent, are the table's two columns. Every reply but `wait`'s MUST be sent as soon as its command has taken effect, and `quit`'s before the application acts on it. A `wait` takes effect by starting to wait; its reply MUST be sent when its condition holds or its `<most>` has passed, and until then it MUST delay no other command and no other reply. The driver MUST hold any number of waits at once, within the bound on connections, each answered on its own. A client that waits for each reply before sending its next command therefore has its commands take effect in the order it sent them, as successive `tx drive send` invocations do.
- A client that has not sent its whole line within 10 seconds of connecting MUST have its connection closed without a reply, and nothing it sent takes effect. A reply that the client has not taken in full within 10 seconds of its being ready MUST be abandoned and the connection closed; what the command did stands. When the application exits, `tx` MUST first finish sending the replies that are ready, so a command that took effect gets its whole reply even when it made the application exit; a client that does not read can delay the exit by at most those 10 seconds. A client that closes its connection before its reply is ready, during a `wait` included, MUST have its reply dropped and nothing else changed.
- At most 64 connections MUST be open at once; a connection beyond them MUST be closed at once without a reply, and the ones open are unaffected.

| Command | Takes effect, when the driver receives it | Reply |
|---|---|---|
| `key <name> [ctrl] [alt] [shift] [meta]` | Queues one press of the key a plugin would receive as `<name>` under [UI: Keys](../ui/index.md#keys) — a single character, or `enter`, `escape`, `tab`, `backspace`, `delete`, `insert`, `space`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`, or `f1` to `f24` — with the modifiers named, each at most once, in any order. A single character pressed with neither `ctrl`, `alt` nor `meta` types that character, in upper case when `shift` is held. F8, F9 and F10 act as they do in the window, Ctrl+Shift+C copies nothing, and a paste shortcut pastes nothing, as above. | `ok`, at once. |
| `type <text>` | Queues one press for each character of the text, in order: a letter as its lower-case key, with `shift` held when it is upper case, typing itself; a space as `space`, a line feed as `enter` and a tab as `tab`; any other character as the key it names, typing itself. A text holding any other control character is refused whole. | `ok`, at once. |
| `paste <text>` | Queues one paste of the text, delivered under [UI: Paste](../ui/index.md#paste), normalised and bounded there. | `ok`, at once. |
| `size <columns> <rows>` | Changes the space available, each a whole number from 1 to 1,000, as resizing the window does. | `ok`, at once. |
| `screen` | Reads the current screen: one line for each row, holding the characters its cells hold as [UI: Drawing](../ui/index.md#drawing) says anything that reads the screen as cells reads them, with trailing blanks removed. Nothing of an image, an address line, a highlight or a style is included. Changes nothing. | `ok` and the screen, at once; before the first frame, `busy` with no lines. |
| `wait [<quiet> [<most>]]` | Starts waiting, with `<quiet>` 250 and `<most>` 10,000 unless given, each a whole number of milliseconds from 0 to 600,000. Changes nothing else, and holds no other command or reply. | `ok` and the screen as soon as the first frame has arrived, no press is waiting or being answered, no stop is in progress, a frame made after the last stop finished has arrived, and no frame has arrived for `<quiet>` milliseconds; or `busy` and the screen once `<most>` milliseconds have passed first, counted from its taking effect. |
| `stats` | Reads, for the time since `stats` last took effect or the driver started: `updates <count> gap <ms> pending <count>`, the frames received, the longest time between two, and the presses queued or being answered; then for each press answered, in order, `key <command> queued <ms> answered <ms> total <ms>`, the command that queued it, the time it waited behind earlier presses, the time from its being sent to the frame that answered it, and their sum; and, when any was answered, `keys <count> median <ms> worst <ms>` over those sums. Milliseconds have one decimal. Then starts counting afresh. | `ok` and what it read, at once. |
| `effects` | Reads, in the order they happened since `effects` last took effect, `clipboard <text>` for each text a plugin copied, escaped as arguments are, and `open <address>` for each address that would have been opened. Then forgets them. | `ok` and what it read, at once. |
| `quit` | Acts as a request to close the window under [Application Shell](#application-shell), once its reply is sent. | `ok`, at once, before the application acts on it. |

The socket:

- The socket MUST be a Unix domain socket bound to the path given, resolved against the working directory when relative. The driver MUST NOT listen on any network address or in the abstract socket namespace.
- `tx` MUST open the directory the path names once, resolving every component before the last as the operating system does, and MUST refuse the path, exiting 1 and creating nothing, unless that directory is owned by the user running `tx` and is writable by neither its group nor others. Every later use of the path by the server — inspecting what is there, removing a stale socket, binding, setting the socket's mode, checking it, and removing it at exit — MUST go through that open directory, never through the path again, and MUST NOT follow a symbolic link at the last component. A directory renamed, replaced or linked elsewhere after it was opened therefore cannot redirect any of them.
- When nothing exists at the name in that directory, `tx` MUST create the socket there. When something does, `tx` MUST NOT remove, replace or follow it, and MUST exit 1 naming the path, unless it is a socket — not a symbolic link to one — owned by the user running `tx`, to which a connection is refused; that one `tx` MUST remove and replace. When the socket cannot be created — the directory missing, the name too long for a socket, or the bind refused — `tx` MUST exit 1 naming the path.
- The socket MUST be readable and writable by its owner only from the moment it exists. `tx` MUST NOT change the directory that holds it.
- `tx` MUST serve only a connection from a process running as the same user, as the operating system reports the connecting process, and MUST close any other without reading or answering it. `tx drive send` connects through the path as given, and MUST refuse to send to a socket served by a process running as another user, whatever led it there; it needs no rule on the directory, because a socket another user's process serves is refused for that reason, and one the user's own processes placed is the user's.
- When `tx` exits after creating the socket — by a quit, a signal, a plugin command ending, or a failure — it MUST remove the socket, and only while the name in the open directory still names the socket it created, compared by device and inode.

#### Scenario: Read a plugin's screen without a window

- **GIVEN** a session with no display server and an approved plugin `hello` whose screen says `Enter pressed 0 times` and counts presses of Enter
- **WHEN** the user runs `tx drive serve "$XDG_RUNTIME_DIR/tx.sock" hello`, then `tx drive send "$XDG_RUNTIME_DIR/tx.sock" key enter` and `tx drive send "$XDG_RUNTIME_DIR/tx.sock" wait`
- **THEN** no window is attempted, the wait exits 0 and prints 24 lines, one of which reads `Enter pressed 1 times`, and `stats` then reports one answered key

#### Scenario: Keys are answered one at a time

- **GIVEN** a driven plugin whose key handler records each key and takes a while to answer
- **WHEN** the user sends `type abc` and, once it is answered, `wait`
- **THEN** the plugin recorded `a`, `b` and `c` in that order, each delivered only after the description that answered the one before it, and `stats` reports three keys, the later ones queued behind the earlier

#### Scenario: A file in the way is left alone

- **GIVEN** a regular file at `notes.sock`, a symbolic link at `link.sock`, and a socket at `live.sock` that another driven `tx` serves
- **WHEN** the user runs `tx drive serve` on each path in turn
- **THEN** each exits 1 naming its path, starts no plugin, and leaves the file, the link, its target and the live socket exactly as they were

#### Scenario: A directory others can change is refused

- **GIVEN** `/tmp`, writable by every user, and a directory `shared` the user owns that its group can write
- **WHEN** the user runs `tx drive serve /tmp/tx.sock` and then `tx drive serve shared/tx.sock`
- **THEN** each exits 1 naming the directory and why, no plugin starts, and nothing is created in either

#### Scenario: A directory moved while serving does not redirect the removal

- **GIVEN** a link `run` to a directory `real` the user owns and only the user can write, and an application served at `run/tx.sock`
- **WHEN** `run` is changed to point at another directory of the user's that holds a stale socket named `tx.sock`, and the user then quits through the socket in `real`
- **THEN** the socket in `real` is removed at exit, and the other directory's `tx.sock` is left as it was

#### Scenario: A stale socket is replaced

- **GIVEN** a socket the user owns at `tx.sock` that a killed `tx drive serve` left behind and nothing answers on
- **WHEN** the user runs `tx drive serve tx.sock`
- **THEN** the old socket is replaced, the application is served, and the new socket is readable and writable by its owner only

#### Scenario: Quitting removes the socket

- **GIVEN** an application served at `tx.sock` whose plugin registered a stop handler
- **WHEN** the user sends `quit`
- **THEN** the reply is `ok`, the stop handler runs, the process exits 0, and nothing is left at `tx.sock`

#### Scenario: A refused command changes nothing

- **GIVEN** an application served at `tx.sock`
- **WHEN** the lines `key enter hyper`, `size 0 24` and `paste a\qb` are sent over the socket, one connection each
- **THEN** each reply is `error` with a message naming what was refused, no key or paste reaches the plugin, and the size is unchanged

#### Scenario: A stalled client stalls nothing

- **GIVEN** an application served at `tx.sock`, one client that has connected and sent `scr` with no line feed, and another that sent `screen` on a 1,000 by 1,000 screen and reads none of the reply
- **WHEN** a third client sends `key enter`, then `wait`, then `quit`
- **THEN** each of the third client's commands is answered as it would be with no other client, the `wait` as soon as the screen settles, the first connection is closed after 10 seconds with no reply and nothing taken from it, and the second is abandoned after 10 seconds

#### Scenario: A client that leaves during a wait

- **GIVEN** an application served at `tx.sock` whose plugin keeps a spinner turning, and a client waiting on `wait 600000 60000`
- **WHEN** that client disconnects
- **THEN** its wait is dropped, the application and every other connection are unaffected, and a new `screen` is answered at once

#### Scenario: A wait holds no other command

- **GIVEN** an application served at `tx.sock` whose plugin keeps a spinner turning, and a client waiting on `wait 600000 600000`
- **WHEN** a second client sends `screen`, then `key enter`, then `effects`, and a third sends `wait 600000 1000`
- **THEN** each of the second client's commands is answered at once while the first wait is still pending, the key reaches the plugin, and the third client's wait is answered `busy` with the screen while the first's is still pending

#### Scenario: Effects are recorded, not performed

- **GIVEN** a driven plugin approved for the clipboard and for browsing, which on Enter copies `hello` and opens `https://example.com/`
- **WHEN** the user sends `key enter`, `wait` and `effects`
- **THEN** `effects` replies `clipboard hello` and `open https://example.com/`, the system clipboard is unchanged, no browser is started, and a second `effects` replies nothing

### Tracing the Window

- When the environment variable `TX_TRACE` is exactly `1` as the application opens its window, the window MUST write to standard error at most one line a second, and only for a second in which it drew a frame, beginning `tx: trace:` and giving for that second the frames drawn with the average and longest time spent preparing one, the updates received from the application, the keys answered with the average and longest time from each key reaching the window to the frame that showed its answer, and the keys still waiting.
- Any other value, including an empty one, and an unset variable MUST write nothing, and the window MUST then take no time stamp and keep no count for tracing.
- What follows `tx: trace:` is diagnostics for a person, not an interface: its wording and fields MAY change in any release. A program that measures `tx` reads [the driver's `stats`](#driving-without-a-window), whose format this spec fixes.
- Tracing applies to the window only. The driver, host commands, plugin commands and the web target ignore `TX_TRACE`.

#### Scenario: A traced window reports while it draws

- **GIVEN** a plugin open in the window with `TX_TRACE=1`
- **WHEN** the user presses keys for three seconds and then stops
- **THEN** standard error carries one `tx: trace:` line for each of those seconds with the frames, updates and keys of that second, and nothing more while the window draws nothing; the same session with `TX_TRACE` unset or `0` writes no such line

### Platforms and Distribution

- `tx` 3.0.0 MUST support two targets: Linux desktop, on x64 and arm64 with glibc, under both Wayland and X11; and the web, in a browser that provides WebGPU or WebGL 2.
- Android, iOS, macOS and Windows are planned and MUST NOT be claimed as supported until a release is tested on them.
- The desktop executable MUST start without a separately installed language runtime. It MAY depend on the graphics and windowing libraries of a desktop Linux installation, and the commands that open no window MUST NOT require them to be usable.
- Every release MUST publish, under one version: `tx-linux-x64`, `tx-linux-arm64`, a web bundle `tx-web.tar.gz` holding the static files of the web target, and one `SHA256SUMS` covering all three.
- The package `@fx/tx` MUST be published with each release, carrying the x64 executable and the type declarations of the plugin API that release implements.
- No arm64 package is published: arm64 installations take the `tx-linux-arm64` asset.
- The project's site describes `tx` and links its releases; it does not host the web bundle.
- The site MUST serve, at its root, `llms.txt` in the llms.txt format and `llms-full.txt` beside it, both generated whenever the site is built: `llms.txt` with the site's own title as its heading and its description as its summary, followed by links to the plugin guide as Markdown, to each of the guide's sections, to `llms-full.txt`, and to each spec; and `llms-full.txt` holding the plugin guide's whole text. Neither MUST be kept as a hand-written copy, so neither can say anything the guide and the specs do not, and the site MUST be rebuilt when the guide or a spec changes.
- The executable, the web bundle, the package, and the plugin API declarations MUST report the same version.
- The web bundle MUST be servable as static files by any web server, MUST NOT require cross-origin isolation headers, and MUST work when served from a path other than the origin root.
- The interface MUST be drawn in a monospace font shipped with `tx`, so a cell has the same proportions on every platform and no plugin depends on a font the user has installed.

#### Scenario: Standalone executable

- **GIVEN** a supported Linux desktop with no language runtime or toolchain installed
- **WHEN** the user runs the released executable
- **THEN** it starts and reports the release version

#### Scenario: Static web deployment

- **GIVEN** the extracted web bundle served by a plain static file server under `/tools/tx/`
- **WHEN** a supported browser opens that address
- **THEN** the application starts and shows the home screen

### Web Target

- The web target MUST present the same application shell and run the same plugins as the desktop.
- The web target MUST open the plugin a page address names in the query parameter `plugin`, as the web equivalent of `tx <plugin>`; an address without one opens the home screen. A value that is not the name of an installed plugin MUST be reported as an unknown plugin and MUST NOT be used to locate a file.
- An address that names a plugin MAY give it arguments, one in each query parameter `arg`: `?plugin=notes&arg=open&arg=42` is the web form of `tx notes open 42`. They MUST be decoded as the plugin's name is, kept in order, empty ones included, and handed to the plugin's screen exactly as arguments of the command line are, on a reload of the plugin too. The host MUST NOT interpret them. An `arg` in an address that names no plugin MUST be ignored.
- Arguments from an address MUST approve nothing and count as no key press. A withheld plugin MUST show its approval request first, and open with the arguments once approved. A plugin SHOULD show what such arguments name rather than act on them, because whoever wrote the link chose them.
- The web target MUST NOT offer host commands, headless plugin commands, marketplace management, or `tx update`. Which marketplaces a deployment offers is decided by whoever publishes it, under [Plugin System: Web Deployments](../plugin-system/index.md#web-deployments).
- A plugin on the web MUST be subject to the same isolation and the same capability rules as on the desktop. A capability the browser cannot provide MUST be refused, per [Plugin System: Capabilities](../plugin-system/index.md#capabilities).
- State the web target persists MUST stay in the browser that created it; see [State Ownership](#state-ownership).
- Closing, reloading or leaving the page stops its plugins only as [Plugin System: Stopping](../plugin-system/index.md#stopping) allows the web: the notice is sent and not waited for.

#### Scenario: Address names a plugin

- **GIVEN** a web deployment offering a plugin `board`
- **WHEN** a browser opens the application with an address naming `board`
- **THEN** the application opens directly on that plugin's screen

#### Scenario: Address carries arguments

- **GIVEN** a web deployment offering a plugin `notes` that the user has not approved
- **WHEN** a browser opens the application with the query `?plugin=notes&arg=open&arg=a%20b&arg=`, and the user approves the plugin
- **THEN** the approval request is shown first, and the plugin's `open` is then called with `open`, `a b` and an empty string

### State Ownership

- Mutable state MUST live outside the executable and outside the web bundle.
- On the desktop, everything `tx` persists MUST live under the per-user data directory [Config: Storage and Persistence](../config/index.md#storage-and-persistence) defines. The host MUST NOT require a database.
- The host owns installed marketplaces, capability approvals, the persisted document, and the storage in which plugin values are kept. A plugin owns only the values it stores through [Config](../config/), and MUST NOT be able to read or change another plugin's values or any host state. The one exception is a plugin approved for `marketplaces`, which reads installed marketplaces and may have one updated, under [Plugin System: Reading Marketplaces](../plugin-system/index.md#reading-marketplaces).
- Removing state that references a directory the user owns MUST remove only the reference.
- On the web, persisted state — stored values and approvals — MUST be kept in browser storage, MUST be kept apart per deployment, and MUST NOT be sent anywhere by the host. A deployment is identified by the address its application is served from: the origin and path, without query or fragment. Two deployments on one origin therefore share no state, and a deployment updated at the same address keeps its state.
- The host itself MUST contact a remote only while running a marketplace or update command the user invoked, while performing the same update of one marketplace for a plugin approved for it, under [Plugin System: Reading Marketplaces](../plugin-system/index.md#reading-marketplaces), or while fetching the files of a web deployment from its own origin. It MUST NOT collect or transmit usage data. Handing an address to the user's browser or mail client, under [UI: Links](../ui/index.md#links), is not the host contacting a remote: whatever that program sends, it sends on the user's behalf. Nor is a request the host makes for a plugin within what the user approved — a `fetch` request, or a picture requested for an approved `images` origin under [UI: Remote Images](../ui/index.md#remote-images): it is the plugin's request, made through the host. The host MUST NOT listen on a network address of its own accord: a listener opened for a plugin approved for `listen`, under [Plugin System: Accepting Requests](../plugin-system/index.md#accepting-requests), and the requests it accepts, are the plugin's.

#### Scenario: Fresh state

- **GIVEN** a user with no `tx` data directory
- **WHEN** they run `tx --help`
- **THEN** usage is printed, no plugin is listed, and nothing is created on disk

### Development Conventions

- The host MUST be written in Rust. Plugins, including the ones `tx` ships, MUST be written in TypeScript against the published plugin API.
- Every tool the build, the tests and the checks need MUST be pinned in the repository's `mise` configuration, and one `mise` task MUST run the complete local validation that CI runs.
- The plugin API declarations and every plugin shipped with `tx` MUST pass the TypeScript compiler in strict mode. Formatting, linting and the ban on comments are owned by [Linting and Comments](#linting-and-comments). A declaration that the host does not implement, or a host behavior the declarations omit, is a defect.
- New observable behavior MUST have automated tests. Behavior that differs between the desktop and web targets MUST be tested on both.
- The web target MUST have automated tests that run the built bundle in a real browser engine.
- The desktop target MUST have automated tests that run the built executable through the driver under [Driving Without a Window](#driving-without-a-window), with a data directory of their own, so that the launch path, the desktop runtime and its pacing are tested end to end without a display. They MUST NOT open a window, touch the system clipboard or start a browser, and MUST assert what the screen says, never how long anything took.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser: the plugin runtime, the screen description, layout, the command line, marketplaces, capabilities, persisted state, and updates. Rendering and platform glue MAY be excluded; every exclusion MUST be listed in configuration with its reason.
- Committed tests MUST NOT be focused. A committed test MUST NOT be ignored unless the ignore states its reason in a form the test tool records, which is never a comment.
- Dependencies MUST be locked by committed lockfiles. A dependency that carries a known critical advisory MUST fail validation until it is explicitly accepted in configuration with a reason.
- A demonstration plugin exercising every node and capability MUST be kept in the repository, MUST be type checked with the rest, and MUST be runnable on both targets with one documented command each.

#### Scenario: Local quality checks

- **GIVEN** a clean checkout with `mise` installed
- **WHEN** a contributor runs the validation task
- **THEN** formatting, linting, the comment check, plugin type checking, tests on both targets, coverage thresholds, dependency checks, and both production builds run, and any failure fails the task

### Linting and Comments

Comments:

- Source code MUST NOT contain comments: no line, block or documentation comment in any language, and no documentation written as an attribute. This applies to product code, tests, fixtures, build scripts and tooling alike, including the plugin API declarations and the plugins shipped with `tx`. What names, types and tests cannot say belongs in a spec, a change document or the manual. Plugins kept outside this repository are not bound by this section.
- The only text permitted in comment syntax is a directive that a tool requires inside the file and reads as an instruction, not as prose. Every permitted directive MUST be listed in the check's configuration with the tool that requires it. A directive that suppresses a diagnostic MUST NOT be permitted.
- The validation task MUST enforce the comment rule with a check that parses each file, so that comment markers inside a string are not findings and no comment form escapes. The check MUST have a fixture for every comment form of every language it covers and for every permitted directive, and nothing written in a file MUST be able to switch the check off for that file.
- Every tracked file MUST be classified in configuration as source, rejected fixture, configuration or data, documentation, or asset, and validation MUST fail on a file that is not classified. Configuration, data and documentation are outside the comment rule; configuration is where the reason for an exception is recorded.
- A rejected fixture is a file that exists to be rejected by one check: a comment for the comment check, a suppression directive, a violation of a lint rule, a program that has to fail to compile. It is outside the rules of this section that it exists to break. It MUST live with the check it tests, MUST be read only by that check's test, which fails unless the expected diagnostic is reported for it, and MUST NOT be imported, built or shipped by anything else.
- A file MAY be excluded from the checks of this section only when it is not written as part of this codebase: it is generated, vendored, or awaiting removal. Each excluded file MUST be listed in configuration by name with its reason, and an exclusion MUST NOT name a directory in which source is written.

Linting:

- Every source file MUST be formatted by its language's formatter and MUST pass its language's linter. A language MUST NOT be used for source until the validation task formats it, lints it and checks it for comments.
- Each language's lint configuration MUST start from the strictest rule set its linter publishes for general use, and the TypeScript compiler MUST run with its strictness options on, not only strict mode. A rule or option left out MUST be listed in configuration with its reason. A rule that demands a comment MUST be left out.
- Every diagnostic a compiler, formatter or linter reports for source MUST fail validation. There is no warning level.
- Lint configuration MUST be declared once per language for the whole repository. Every crate and package MUST inherit it, and validation MUST fail for one that does not or that weakens it. TypeScript that runs in a web page, under [Web Faces](../web-faces/), MAY have a second compiler configuration, which extends the first and adds only the browser's declarations, JSX and the declarations of the modules a page offers.
- Unsafe Rust MUST be reported as a diagnostic like any other.
- A diagnostic MUST NOT be suppressed by a comment or without a stated reason. An exception MUST cover the smallest scope that can be expressed without a comment: one item that contains no other item, where the language has a form for that, and otherwise one rule in one file, named in the linter's configuration. Validation MUST fail on an exception that covers more. It MUST state its reason where the tool records it, and MUST fail validation once it no longer suppresses anything, where the tool can tell.
- A pull request that removes a rule, lowers its level or adds an exception MUST say so in its description, with the reason. Weakening the configuration to land a change is a defect in the change.

Review:

- When a review, by a person or by an automated reviewer, reports something a lint rule could have reported, the pull request that fixes it MUST add or tighten that rule and MUST fix every instance the rule then reports. Fixing only the reported instance does not close the finding.
- The rule MUST be an existing rule of the compiler or of the language's linter where one fits, and otherwise a project rule. Project rules MUST live in one place in the repository, run in the validation task, and each have a fixture it rejects and a fixture it accepts. A finding that no rule can express is closed by its fix alone, and the reply to the finding says that no rule fits.
- A review MUST NOT ask for a comment. It asks for a clearer name, a narrower type, a smaller unit, a test, or a change to a spec.
- The repository's instructions for contributors and for reviewers, automated ones included, MUST state the rules of this section, so that they are followed without being asked for. They MUST be in place before the first source file of the host is merged.

#### Scenario: A comment fails validation

- **GIVEN** a source file in which a public function carries a documentation comment
- **WHEN** the validation task runs
- **THEN** it fails and names the file and the line of the comment

#### Scenario: A comment marker inside a string is not a comment

- **GIVEN** a source file whose only `//` is inside a string holding an address
- **WHEN** the validation task runs
- **THEN** the comment check reports nothing for that file

#### Scenario: A suppression written as a comment fails validation

- **GIVEN** a source file containing a linter's suppression directive in a comment
- **WHEN** the validation task runs
- **THEN** it fails on the directive, whether or not the suppressed diagnostic would have been reported

#### Scenario: An exception that no longer applies fails validation

- **GIVEN** an exception with a stated reason on one function, written in a form the tool checks, and a later change after which the diagnostic no longer occurs there
- **WHEN** the validation task runs
- **THEN** it fails and names the exception

#### Scenario: A file in an unclassified language fails validation

- **GIVEN** a pull request that adds a script in a language the configuration does not classify
- **WHEN** the validation task runs
- **THEN** it fails and names the file

#### Scenario: A review finding becomes a rule

- **GIVEN** a review that reports, in one function, a pattern that no existing rule covers and a project rule can describe
- **WHEN** the finding is fixed
- **THEN** the same pull request adds the project rule with a fixture it rejects and a fixture it accepts, the validation task passes, and no other instance of the pattern is left in the repository

### Continuous Integration

- Continuous integration MUST use GitHub Actions and MUST run for every pull request and every push to the default branch.
- CI MUST install tools and dependencies from the committed `mise` configuration and lockfiles without updating them, and MUST run the same validation task contributors run.
- A run whose changed files are limited to documentation — paths under `docs/` and files named `*.md` — MUST report success without running the validation task. Every other run MUST run it in full, including a run that changes documentation alongside anything else.
- Documentation-only detection MUST fail safe. When the changed files cannot be determined, the run MUST execute the full validation.
- Skipping MUST NOT change what reports. The required `CI` check MUST still be produced for a documentation-only run.
- Required checks MUST NOT use failure suppression.
- CI MUST also support explicit `workflow_dispatch` without changing the required `CI` job name.
- Releases MUST be driven by Release Please from conventional commits, and release pull requests MUST be merged manually.
- Release orchestration MUST run after successful push-to-default-branch CI, dispatch CI for each release pull request head, and verify the dispatched run used the exact head commit. It MUST also dispatch the release build for each release pull request head, without waiting for or gating on that run.
- A release MUST publish only release candidates that one run of the release build made from the released commit's tree and passed through the pre-publication checks below: those of a successful earlier run dispatched in this repository on a commit whose tree, also recorded with the candidates, is the released commit's, such as the run dispatched on the release pull request, or else those of a run the release workflow starts itself. A run started by a pull request event MUST NOT be reused, since it executes the workflow of the pull request's merge with its base branch rather than the one in the tree it built. A dispatched release build MUST restore and save no cache, since a branch writer could seed the caches of the branch it runs on, so its candidates depend only on the built tree and the pinned toolchain. The validation task MUST have passed on the released commit in the push-to-default-branch CI run that started release orchestration.
- Before anything is published, each executable MUST be run natively on its own architecture and MUST report the release version, print root usage, and, driven with no display under [Driving Without a Window](#driving-without-a-window), show the demonstration plugin's opening screen and exit 0 on `quit`; and the web bundle MUST be started in a browser engine and MUST draw its opening screen. If any of these fails, the workflow MUST NOT publish the package or upload any asset for that release.
- Release automation MUST use `GITHUB_TOKEN`, MUST NOT rely on token-created tag or release events to trigger publication, and MUST NOT use `pull_request_target` or weaken required CI.
- Publishing MUST be idempotent: an existing package version MUST NOT be overwritten, while release assets MAY be replaced safely on retry.

#### Scenario: Documentation-only pull request

- **GIVEN** a pull request changing only files under `docs/`
- **WHEN** CI runs
- **THEN** the required `CI` check reports success without running the validation task

#### Scenario: A broken target blocks the release

- **GIVEN** a release whose arm64 executable fails to start or, driven, to show the demonstration's opening screen, or whose web bundle fails to draw its opening screen
- **WHEN** the release workflow reaches its pre-publication checks
- **THEN** no package is published and no asset is uploaded for that release

## Design

### Components

The host has six responsibilities and nothing else:

1. **Shell** — the window or page, or on the desktop the driver that stands in for the window, the approval screen, the reserved keys, and the diagnostic screens.
2. **Renderer** — turning a screen description into drawn cells, input events into keys and pointer events, and a link the user follows into an address handed to the platform. It is the only component that knows the UI framework.
3. **Plugin runtime** — stripping types, running each plugin in its own isolate, enforcing its budgets, exposing the plugin API, and carrying calls between plugins.
4. **Capabilities** — the clipboard, storage, network, picture and process access a plugin may be granted, the opening of web and mail addresses, and the record of what the user approved.
5. **Marketplaces and updates** — installing, validating, listing, pinning, and updating marketplaces and the executable.
6. **Command line** — resolving the first argument, running host commands, and running plugin commands headless.

Components 3 to 6 do not depend on the renderer, which is what lets the command line run with no display and lets most of the host be tested without a window. No daemon, registry service, signing system, or database is part of the design.

### Why a Described Screen Rather Than a Renderer API

A plugin that returns a description cannot hold a reference into the renderer, so the renderer can change, be replaced, or differ per platform without breaking any plugin. A description is also something a program can write as easily as a person, which is what makes it practical for a plugin to be generated or modified while the application is running. The cost is that a plugin can only draw what the description vocabulary allows; [UI](../ui/) owns that vocabulary and how it grows.

### Why There Is a Command Line

A screen cannot be piped. Scripts, and programs that launch other programs, need arguments, standard streams and an exit code. Rather than a second tool, a plugin offers a screen, a command, or both, through one API in one isolate with one set of capabilities. A command that needs the user hands over to its screen instead of drawing in the terminal, so there is one way to draw.

### Why Only the Named Plugin Runs

The host finds a plugin, and everything it uses, from manifests alone. It therefore runs only the plugin that was asked for, and starts a plugin it uses only when it is first called. Startup cost does not grow with the number of installed plugins, and a broken plugin is silent until something asks for it.

### Project Shape

```text
crates/         Rust host: runtime, capabilities, marketplaces, command line, renderer, shell
.tx/            Manifest of the standard marketplace
plugins/        TypeScript: plugin API declarations, the standard marketplace's plugins, the demonstration marketplace
web/            Page shell and worker bootstrap for the web target
assets/         Bundled font and its licence
lint/           Project lint rules and their fixtures
docs/           Specs, changes, manual
```

The split inside `crates/` follows the components above; the one firm rule is that only the renderer and shell depend on the UI framework.

### Why No Comments, and Why Lint First

A comment is the one part of a source file that nothing checks. It is not compiled, typed, tested or run, so it drifts from the code beside it and a reader cannot tell when it has. Generated code makes this worse: a comment is the cheapest thing to produce and the most expensive to keep true. The ban moves explanation to where something holds it to account: a name the compiler resolves, a type, a test, or a spec that review holds the code to.

Documentation comments are included. An exception for them would have to be policed by review, which is the cost the rule removes, and a checker that allows one comment form has to judge prose. The price is that an editor shows a plugin author no description for a member of the plugin API; the [Plugin System](../plugin-system/) spec and the manual carry that instead, and the open question below records it.

Linting comes first because a lint rule is the cheapest review there is. It runs before any reviewer sees the change, on every change, and it does not forget. A review finding fixed by hand is paid for again the next time the pattern is written; the same finding turned into a rule is paid for once. So the configuration starts strict, while there is no code to fix, and grows from what reviews find.

### Why a Driver

A window is the one part of `tx` a program cannot read. A plugin author debugging over a remote shell, an agent writing a plugin, and a test in CI all need to press keys and read what the screen says, and none of them has a display. The driver replaces only the window: the launch path, the runtime, the sessions and the plugins are the ones a window would show, and keys are paced by the same rule, so the cells it reads are the cells the window would compose, with three differences: no picture is loaded, so an image whose size depends on its picture keeps the size it has before the picture is known; a paste shortcut pastes nothing, since there is no clipboard to read; and nothing the pointer or drawing alone adds — highlights, address lines, pictures — exists.

It is a host command rather than an environment variable because host commands are how the command line grows, are listed in root usage, and are not inherited by every program the process starts. The client ships in the same executable so that whoever has `tx` can drive it. The protocol is one line in and a status line and text out, one command per connection, so a reply is framed by the connection's end and a client that dies leaves nothing behind.

### Why the Socket Is Guarded as It Is

The socket is a keyboard for an application whose plugins the user approved, so it answers only the user who started it: the file is owner-only, every connection's user is checked, and the client checks the server's. Checking peers guards connections, not the file system: removing a stale socket, binding, and removing the socket at exit each look at a name and then act on it, and another user who could change a directory on the way could turn the action onto something else between the two. So the directory must be the user's alone, and the server opens it once and does everything through that open directory, never through the path again; no other user can then change what any step reaches, and only the user's own processes could, which can already read and write the application's memory. No line narrower than the user is drawn, under [Trust Posture](#trust-posture). Within that directory `tx` never follows a link and never removes anything but a stale socket of the user's that nothing answers on, the leftover of a `tx` that was killed, and at exit it removes the socket only if the name still names it.

Each connection is served on its own and bounded in time, because a driver that tests and agents depend on must not be stopped by one client that connects and never finishes, never reads, or goes away. Every command takes effect as soon as the driver receives it, in the order it receives them, and is answered once it has; a `wait` takes effect by starting to wait and is answered later, without holding anything else, so a client watching for the screen to settle never stops another from reading it, pressing a key or quitting. A client that sends one command at a time and waits for its reply, as successive `tx drive send` invocations do, sees them take effect in the order it sent them. Serving connections apart leaves only commands that overlap in time unordered, and no order between them is promised, because with a reader for each connection nothing observes which line was sent first.

### Why the Trace Is Not an Interface

The trace is for a person watching a window while they work on a plugin, and what is worth measuring there is still being learned, so its wording is free to change. Measurements a program depends on come from the driver's `stats`, which is part of the protocol. Tracing costs nothing unless it is asked for, because a window that is not traced takes no time stamps.

### Trust Posture

This is the maintainer's decision, and the rest of the specs are read in its light.

`tx` is primarily a tool for building and running your own plugins. The user decides which marketplaces and plugins to install, and is responsible for that choice and for whether what they install is trustworthy. `tx` does not aim to be a secure marketplace, and it does not hand-hold users: there is no curated catalog, no review, no signing, and no warning that second-guesses a plugin the user chose.

Security work in `tx` is limited to not doing anything extremely stupid. The host runs no program through a shell, sends no cookie or stored credential the plugin did not put in a request, writes nothing into a marketplace or anywhere but its data directory and a directory the user named, keeps credentials out of what it records and reports, lets no link approve anything or stand in for a key press, and keeps a failing plugin from taking the host or another plugin down.

The capability declaration and approval model stays. The code `tx` runs for a plugin starts with no access beyond describing its screen, its manifest declares what more it reaches, the user sees that and approves it, and the host enforces exactly what was approved. That is how the user knows what they agreed to, and it is what lets one plugin source run unchanged on every target. Beyond it, the host does not treat a plugin as an adversary it must protect the user from: what an approved plugin does with what it was approved for — keeping a credential in its storage, sending it to the service it declared — is between the user and the plugin.

### Why an Address May Carry Arguments

The same plugin source gets the same arguments on both targets: a plugin that opens on a note from the command line opens on it from a bookmark. A link is written by whoever sends it, which is a reason for care in the plugin, not for a rule in the host. A link can already open any plugin, what a plugin may do is what the user approved, and what needs a key press still needs one. Only the plugin knows whether an argument means "show this" or "delete this", so it is the one to decide what a link may ask for, as every web application does with its own addresses. A plugin that serves pages of its own, under [Plugin System: Accepting Requests](../plugin-system/index.md#accepting-requests), decides the same for theirs.

### Reserved Keys

The prototype used Ctrl+Q to quit and Ctrl+R to reload on the desktop. Browsers keep both for themselves, along with most other Ctrl combinations: Ctrl+R reloads the page and Ctrl+Q and Ctrl+W close things. Function keys are bound instead, the same on every target, so that documentation, diagnostics and habit carry over, and because a row of function keys is what the Norton Commander look already implies. F8, F9 and F10 were chosen as keys browsers do not act on or let a page take; [Change 0050](../../changes/0050-add-the-web-target.md) confirms that in each tested browser, and a key a browser withholds is rebound here, for every target.

Ctrl+Shift+C is the copy key of terminals on Linux and leaves Ctrl+C to plugins; [UI: Design](../ui/index.md#why-ctrlshiftc) gives the reasons. A browser may bind it to a command of its own, so [Change 0063](../../changes/0063-select-and-copy-text.md) asked the maintainer to confirm by hand that each tested browser lets the page take it. On 2026-12-14 a Chromium-based browser did not: it took Ctrl+Shift+C for its own copy-link command and showed "Link Copied", so the page never received the key and the selection was not what reached the clipboard. The maintainer decided on a documented exception on the web rather than another key. Ctrl+Shift+C stays reserved on every target, so it never reaches a plugin, and copies the selection wherever the host receives it; where a browser claims it first, releasing a selection is how the user copies. This amends the earlier position here that copying on release does not stand in for the key: on the web it does. Unlike F8, F9 and F10, whose actions have no other way in and so are rebound when a browser withholds them, copying already has a way that needs no key, so no browser shortcut stands in its way, while another key would give up the terminal convention on the desktop. Root usage and diagnostics name only the keys that reload, return home and quit, because copying is learned from selecting, not from a list of keys.

## Constraints

- The code `tx` runs for a plugin has no authority beyond rendering its own screen until the user approves a capability the plugin declares. A browser module runs in someone's page, not in `tx`, and [Plugin System: Browser Modules](../plugin-system/index.md#browser-modules) states what that means. The user is responsible for which plugins they install and whether those are trustworthy, under [Trust Posture](#trust-posture). A secure marketplace — signing, provenance, review, rollback, and hosted catalogs — is out of scope.
- Isolation on the web relies on the browser's worker boundary and is weaker than on the desktop, where the plugin engine has no platform APIs to begin with. [Plugin System: Isolation](../plugin-system/index.md#isolation) states what is guaranteed on each.
- The UI framework is pre-1.0 and its Android backend is unofficial. Its version is pinned exactly, and platform support follows what it supports.
- No performance budget is specified yet. The product intent is that input-to-paint is imperceptible and startup is immediate; numbers are an open question. The driver's `stats` and the window's trace measure frames and the time from a key to its answer, which is what a budget would be stated in.
- Touch input is not specified for 3.0.0, and pointer input reaches only the nodes that ask for it. See [UI: Pointer Input](../ui/index.md#pointer-input) and [UI: Open Questions](../ui/index.md#open-questions).

## Open Questions

- What are the startup and input-latency budgets, and are they enforced in CI?
- Which platform comes after Linux and the web: Android (unofficial backend), or macOS and Windows (official backends, untested here)?
- When several plugins claim the home screen, the first wins. Should the user be able to choose?
- Should a plugin left for the home screen keep running indefinitely, or be suspended after some time or under memory pressure?
- Should the plugin API declarations be allowed documentation comments, so that an editor shows a plugin author a description of each member? For now they are banned like every other comment; see [Linting and Comments](#linting-and-comments).
- Automatic update checking is prohibited outright, not deferred; see [Updates: Never Automatic](../updates/index.md#never-automatic).

## References

- [Plugin System](../plugin-system/)
- [UI](../ui/)
- [Dialogs](../dialogs/)
- [Grid](../grid/)
- [Theming](../theming/)
- [Config](../config/)
- [Updates](../updates/)
- [Web Faces](../web-faces/)
- [Change 0047: Bootstrap the v3 Host](../../changes/0047-bootstrap-the-v3-host.md)
- [Change 0050: Add the Web Target](../../changes/0050-add-the-web-target.md)
- [Change 0052: Add the Launch Surface](../../changes/0052-add-the-launch-surface.md)
- [Change 0059: Release 3.0.0](../../changes/0059-release-3-0-0.md)
- [Change 0062: Deliver Pointer Events](../../changes/0062-deliver-pointer-events.md)
- [Change 0063: Select and Copy Text](../../changes/0063-select-and-copy-text.md)
- [Change 0064: Move Plugin Storage Out of the Document](../../changes/0064-move-plugin-storage-out-of-the-document.md)
- [Change 0069: Open Links on Nodes](../../changes/0069-open-links-on-nodes.md)
- [Change 0070: Let Plugins Open Addresses](../../changes/0070-let-plugins-open-addresses.md)
- [Change 0072: Show Remote Images](../../changes/0072-show-remote-images.md)
- [Change 0074: Give Plugins a Stop Notice](../../changes/0074-give-plugins-a-stop-notice.md)
- [Change 0075: Drive tx Without a Window](../../changes/0075-drive-tx-without-a-window.md)
- [Change 0085: Let Plugins Accept HTTP Requests](../../changes/0085-let-plugins-accept-http-requests.md)
- [Change 0086: Let a Plugin Declare a Browser Module](../../changes/0086-let-a-plugin-declare-a-browser-module.md)
- [Change 0087: Read Installed Marketplaces](../../changes/0087-read-installed-marketplaces.md)
- [Change 0088: Carry Arguments in a Web Address](../../changes/0088-carry-arguments-in-a-web-address.md)
- [Change 0089: Update a Marketplace From a Plugin](../../changes/0089-update-a-marketplace-from-a-plugin.md)
- [Change 0095: Ship a Standard Marketplace](../../changes/0095-ship-a-standard-marketplace.md)
- [Change 0097: Serve Web Faces](../../changes/0097-serve-web-faces.md)
- [The /llms.txt file](https://llmstxt.org/)
- [GPUI](https://gpui.rs/)
- [mise](https://mise.jdx.dev/)

## Changelog

| Date | Change | Document |
|------|--------|----------|
| 2026-12-12 | Initial spec for `tx` 3 | [0047-bootstrap-the-v3-host](../../changes/0047-bootstrap-the-v3-host.md) |
| 2026-12-12 | No comments in source, strict linting, and review findings turned into lint rules | [0047-bootstrap-the-v3-host](../../changes/0047-bootstrap-the-v3-host.md) |
| 2026-12-12 | Dependency licences are no longer checked; known critical advisories still fail validation | [0047-bootstrap-the-v3-host](../../changes/0047-bootstrap-the-v3-host.md) |
| 2026-12-13 | No arm64 package; the site describes `tx` and hosts no web bundle | [0059-release-3-0-0](../../changes/0059-release-3-0-0.md) |
| 2026-12-13 | Pointer input is additional to the keyboard | [0062-deliver-pointer-events](../../changes/0062-deliver-pointer-events.md) |
| 2026-12-13 | Reserve Ctrl+Shift+C for copying the selection on every target | [0063-select-and-copy-text](../../changes/0063-select-and-copy-text.md) |
| 2026-12-14 | By the maintainer's decision, a documented exception on the web: a browser may take Ctrl+Shift+C before the page receives it, and releasing a selection is how the user copies there; the key stays reserved on every target | [0063-select-and-copy-text](../../changes/0063-select-and-copy-text.md) |
| 2026-12-14 | By the maintainer's decision, record the trust posture: `tx` is primarily for building and running your own plugins, the user is responsible for what they install, there is no secure marketplace and no hand-holding, security work is limited to not doing anything extremely stupid, and declaration and approval stay; the host also owns the storage in which plugin values are kept | [0064-move-plugin-storage-out-of-the-document](../../changes/0064-move-plugin-storage-out-of-the-document.md) |
| 2026-12-14 | The renderer hands the address of a link the user follows to the platform; doing so is not the host contacting a remote | [0069-open-links-on-nodes](../../changes/0069-open-links-on-nodes.md) |
| 2026-12-14 | Capabilities include opening a web address in the user's browser or a mail address in their mail client | [0070-let-plugins-open-addresses](../../changes/0070-let-plugins-open-addresses.md) |
| 2026-12-14 | Capabilities include showing pictures from the network; a request the host makes for a plugin within its approved `fetch` or `images` is the plugin's, not the host contacting a remote | [0072-show-remote-images](../../changes/0072-show-remote-images.md) |
| 2026-12-15 | Quitting, a request to close the window, and SIGINT or SIGTERM while the application or a plugin command runs stop every running plugin under Plugin System: Stopping before the process exits, and reloading stops the plugin on screen first; until a stop has finished the window keeps its last screen, delivers no input, and F10, a close request or F8 end the wait; a run ended by a signal exits 130 or 143; leaving a screen stops nothing; a plugin that fails while it is being stopped is shown no diagnostic; on the web the notice at page close is not waited for | [0074-give-plugins-a-stop-notice](../../changes/0074-give-plugins-a-stop-notice.md) |
| 2026-12-15 | `tx drive serve` runs the application with no window and takes commands — keys, typed text, pastes, the size, the screen as text, waiting, timings, recorded effects and quitting — on an owner-only Unix socket in a directory only the user can change, opened once and acted through, never put over anything but a stale socket of the user's, with each connection served on its own within time bounds, and `tx drive send` sends them; a driven run draws nothing, loads no picture and lays every image out as one whose proportions are not known, records clipboard writes and opened addresses, and pastes nothing from a paste shortcut; `drive` is reserved; `TX_TRACE=1` makes the window write an unstable diagnostic line a second; the desktop is tested through the driver, and the release check drives each executable to the demonstration's opening screen; the site serves an `llms.txt` and an `llms-full.txt` generated from the plugin guide | [0075-drive-tx-without-a-window](../../changes/0075-drive-tx-without-a-window.md) |
| 2026-12-24 | A plugin approved for `listen` may accept requests on a network address, and they are the plugin's; the host still opens no listener of its own, and the driver only its Unix socket | [0085-let-plugins-accept-http-requests](../../changes/0085-let-plugins-accept-http-requests.md) |
| 2026-12-24 | The rule that one plugin source runs on every platform is about a plugin's `entry`; a browser module is for pages `tx` does not draw | [0086-let-a-plugin-declare-a-browser-module](../../changes/0086-let-a-plugin-declare-a-browser-module.md) |
| 2026-12-24 | A plugin approved for `marketplaces` may read the installed marketplaces | [0087-read-installed-marketplaces](../../changes/0087-read-installed-marketplaces.md) |
| 2026-12-24 | A web address may carry arguments for the plugin it names, in repeated `arg` parameters, reversing the earlier rule against it; they approve nothing and stand in for no key press | [0088-carry-arguments-in-a-web-address](../../changes/0088-carry-arguments-in-a-web-address.md) |
| 2026-12-24 | The host may also contact a marketplace's remote to update it for a plugin approved for `marketplaces` | [0089-update-a-marketplace-from-a-plugin](../../changes/0089-update-a-marketplace-from-a-plugin.md) |
| 2026-12-25 | The project ships a launcher in a standard marketplace the user adds, which answers the open question, and the desktop's notice that nothing claims the home screen names the command | [0095-ship-a-standard-marketplace](../../changes/0095-ship-a-standard-marketplace.md) |
| 2026-12-25 | TypeScript that runs in a web page may have a second compiler configuration, which extends the first | [0097-serve-web-faces](../../changes/0097-serve-web-faces.md) |
