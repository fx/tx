# tx

An extensible toolbox that looks and feels like a terminal application and is not one. `tx` draws its own grid of monospace cells, as a desktop window on Linux and as a web page, and everything it shows comes from plugins written in TypeScript that it runs in isolation. On the desktop the same executable is also a command-line tool: host commands manage marketplaces and updates without opening a window, and a plugin may offer a command that reads arguments and standard input and writes standard output.

`tx` 3 is a rewrite. Plugins written for `tx` 2 do not run under it; see [Upgrading from tx 2](#upgrading-from-tx-2).

## Install

`tx` 3 supports Linux x64 and arm64 with glibc, under Wayland or X11, and the web. The executable needs no language runtime.

```sh
mise use -g github:fx/tx
tx --version
```

mise picks `tx-linux-x64` or `tx-linux-arm64` from the release for the machine's architecture. Every release publishes those two executables, the web bundle `tx-web.tar.gz`, and one `SHA256SUMS` covering all three.

The executable links `libxcb`, `libxkbcommon`, `libxkbcommon-x11` and `libasound` dynamically, so those libraries must be installed even where `tx` is only used for its commands. Every desktop Linux installation has them; a minimal server or container image may not (on Debian and Ubuntu: `libxcb1`, `libxkbcommon0`, `libxkbcommon-x11-0` and `libasound2`). Commands that open no window never need a display server.

### GitHub Packages

`@fx/tx` is also published to `npm.pkg.github.com`. It carries the Linux x64 executable and the type declarations of the plugin API, and installs on Linux x64 only. GitHub requires authentication to download npm packages even when the package is public. Create a classic personal access token with `read:packages`, then configure npm without committing the token:

```sh
npm config set @fx:registry https://npm.pkg.github.com
npm config set --location=user //npm.pkg.github.com/:_authToken "$GITHUB_PACKAGES_TOKEN"
npm install -g @fx/tx
```

Prefer `mise use -g github:fx/tx` unless GitHub Packages integration is specifically required.

### The web

Extract `tx-web.tar.gz` and serve its files from any static web server, at the root or under any path; no cross-origin isolation headers are needed. Which plugins a deployment offers is decided by `tx marketplace export`; see [Web deployments](docs/manual/plugins.md#web-deployments).

## Upgrading from tx 2

The executable asset names did not change, so `tx update` on a 2.x installation installs 3.0.0. After that, no `tx` 2 plugin runs: each one ends in a diagnostic saying why, and none runs with any access. `tx` 3 keeps what `tx` 2 left in the data directory — installed marketplaces, the configured marketplace list and pins. Check that the marketplaces you rely on have a `tx` 3 version before you update. Plugin authors: the [migration guide](docs/manual/plugins.md#migrating-from-tx-2) maps every `tx` 2 facility to its replacement.

## Use

`tx` comes with no plugins. Add this repository's own marketplace for a launcher on the home screen, which lists the plugins you install and opens the one you choose, for `tx web`, which serves plugins' [web faces](docs/manual/plugins.md#web-faces) to a browser, and for `notes`, a [complete example](docs/manual/plugins.md#a-complete-example) for authors:

```sh
tx marketplace add fx/tx
```

Then:

```sh
tx                         # open the application on the home screen
tx <plugin> [arguments]    # run a plugin's command, or open its screen
tx --help                  # host commands, installed plugins and the reserved keys
```

In the application, F9 returns to the home screen, F8 reloads the plugin on screen, and F10 quits.

## Plugins

Plugins come from Git marketplaces, or from a directory on disk while you write one:

```sh
tx marketplace add owner/repository
tx marketplace add owner/repository@1.4.0
tx marketplace add ./my-plugins
tx marketplace list
tx marketplace remove repository
```

The code `tx` runs for a plugin starts with no access to files, the network, processes or the clipboard. A plugin declares what it needs in its marketplace's manifest, and `tx marketplace add` asks you to approve those declarations; anything undeclared or unapproved is refused. See the [plugin guide](docs/manual/plugins.md) for managing marketplaces, writing plugins, capabilities, and web deployments.

## Write a plugin

A plugin is TypeScript in a marketplace directory, with nothing to build. Whether you write one yourself or an agent writes it for you, the [plugin guide](docs/manual/plugins.md) is where to start:

- [Write a plugin](docs/manual/plugins.md#write-a-plugin): the manifest, a first plugin, its screens, keys and commands.
- [Develop a plugin](docs/manual/plugins.md#develop-a-plugin): run it from a local marketplace, reload it with F8, read why it failed, and check its types.
- [The loop an agent follows](docs/manual/plugins.md#the-loop-an-agent-follows): edit, type-check, reload with F8 and read the screen, with no window.
- [Drive tx without a window](docs/manual/plugins.md#drive-tx-without-a-window): `tx drive serve` and `tx drive send` press keys and read the screen as text on a machine with no display.
- [Measure it](docs/manual/plugins.md#measure-it): `stats` from the driver and `TX_TRACE=1` in the window.
- [`plugins/api/tx.d.ts`](plugins/api/tx.d.ts): the declarations of the whole API.
- [`plugins/demo`](plugins/demo): working plugins that use every node and capability.

Outside a checkout, an agent can read the same guide from the project site: [`llms.txt`](https://tx.fx.gd/llms.txt) links its sections and the specs, and [`llms-full.txt`](https://tx.fx.gd/llms-full.txt) is the whole guide in one file.

## Update

`tx update` updates every installed marketplace and then `tx` itself; `tx update --dry-run` reports the same thing and changes nothing. `tx` never checks for updates on any other invocation. See [Update what is installed](docs/manual/plugins.md#update-what-is-installed).

## Development

Every tool is pinned in `mise.toml`. On Linux, run `./script/linux` first to install the system libraries the build needs; it uses `sudo` or `doas` when not run as root. macOS and Windows are not supported targets yet. One task runs the complete validation CI runs:

```sh
mise run check
```

It checks formatting, Clippy, the TypeScript and CSS linters, the Bash formatter and linter (shfmt and ShellCheck), plugin type checking, file classification, the ban on comments and suppressions, the project lint rules, the vendored React files against their record, every test with 100% line and function coverage outside the renderer and the browser harness, dependency advisories, npm's for React included, and the web bundle and React in headless Chromium under WebGPU and WebGL 2 with the bundle's size held to `web/size.json`, and `tx web` with its pages in the same browser, with what a page loads before a face held to `plugins/web/size.json`. Read [AGENTS.md](AGENTS.md) before contributing.

The repository:

```text
crates/     Rust host: runtime, capabilities, marketplaces, command line, renderer, shell, web target, tools
plugins/    plugin API declarations (plugins/api/tx.d.ts), the launcher (plugins/launcher), the server of web faces with the vendored React (plugins/web), the example with a server and a face (plugins/notes) and the demonstration marketplace (plugins/demo)
.tx/        the manifest that makes this repository a marketplace
web/        page shell and worker bootstrap for the web target
assets/     the bundled font and its licence
lint/       file classification and project lint rules with their fixtures
site/       the project description site
docs/       specs, change documents, and the plugin guide
```

### The demonstration plugin

`plugins/demo` is a marketplace that exercises every node and capability. Each command runs it from a checkout with a data directory of its own under `target/demo`:

```sh
mise run demo:desktop      # the desktop window, opening on its launcher
mise run demo:web          # the web bundle, served on a local address it prints
mise run demo:stream       # the stream screen's source at http://127.0.0.1:7357, for demo:desktop
```

## Releases

[Release Please](https://github.com/googleapis/release-please-action) maintains the release pull request, the version, the tag, the GitHub Release and `CHANGELOG.md` from conventional commits. It writes one version into `package.json`, the Rust workspace (`Cargo.toml` and `Cargo.lock`), and from there into the executables and the web bundle; the release build stamps it into the packaged plugin API declarations. Release pull requests are never merged automatically.

The release build builds each executable with `TX_RELEASE=1` on a GitHub-hosted runner of its own architecture and runs it there, where it must report the release version and print root usage, builds the web bundle and draws its opening screen in headless Chromium, packs `@fx/tx` with the x64 executable and the declarations, writes `SHA256SUMS`, and records the tree it built. The release workflow dispatches it on the release pull request, since events of the pull request Release Please makes start no workflows, and the candidates it leaves there are kept for 30 days. After the merge's push-to-main CI has validated the released commit, the release workflow takes the candidates of a successful release build dispatched in this repository on a commit whose tree is the released commit's, such as the one dispatched on the release pull request, and runs the build itself only when there are none. It never takes those of a pull request run, which executes the workflow of the merge with the base branch rather than the one in the tree it built, and a dispatched build restores no cache, so caches seeded on its branch cannot reach the candidates. Only when every asset and the package archive match the digests that build recorded does it publish the absent `@fx/tx` version to GitHub Packages. It then downloads the published package and compares it with this build's package and `tx-linux-x64`, and only if they agree uploads `tx-linux-x64`, `tx-linux-arm64`, `tx-web.tar.gz` and `SHA256SUMS` to the GitHub Release. Retries never overwrite a published package version; release assets may be replaced, but a retry whose rebuilt package differs from the published one fails without uploading anything. The build and its checks run without publishing from the `Release build` workflow, by hand or on a pull request that changes the release tooling, and locally with `mise run release:desktop`, `mise run release:web`, `mise run release:package`, `mise run release:sums` and, against a downloaded package in `target/published`, `mise run release:agree`.

Repository prerequisites are documented by the workflow permissions: Actions must be allowed to create pull requests, `GITHUB_TOKEN` must have package write access, GitHub-hosted `ubuntu-24.04` and `ubuntu-24.04-arm` runners must be available to the repository, the `CI` check remains required, and a maintainer must make the GitHub Package public after its first publication if public access is desired.

## License

[MIT](LICENSE)
