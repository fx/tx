# tx

An extensible toolbox that looks and feels like a terminal application and is not one. tx draws its own grid of monospace cells, as a desktop window on Linux and as a web page, and everything it shows comes from plugins written in TypeScript.

## Install

tx 3 runs on Linux x64 and arm64 with glibc, under Wayland or X11. The executable needs no language runtime.

```sh
mise use -g github:fx/tx
tx --version
```

Each release also publishes `tx-web.tar.gz`, the static files of the web target, which any web server can serve.

## Plugins

A plugin is a TypeScript file that returns a description of its screen — text, rows, columns, boxes, images, dialogs and grids measured in cells — and tx draws it. The same file runs unchanged on the desktop and in a browser. A plugin may also offer a command that reads arguments and standard input and writes standard output.

Plugins come from Git marketplaces; `fx/tx` is one, with a launcher for the home screen and a server for plugins' web pages:

```sh
tx marketplace add fx/tx
tx marketplace add owner/repository
tx marketplace list
tx update
```

## Nothing without approval

The code `tx` runs for a plugin starts with no access to files, the network, processes or the clipboard. A plugin declares what it needs — the clipboard, its own storage, the origins it fetches from, the programs it runs — and you approve those declarations when you add its marketplace. Anything undeclared or unapproved is refused.

## Updates on request

`tx update` moves tx and every installed marketplace forward, and `tx update --dry-run` reports what it would do. tx never checks for updates on its own.

## Learn more

- [README](https://github.com/fx/tx#readme)
- [Writing a plugin](https://github.com/fx/tx/blob/main/docs/manual/plugins.md)
- [Migrating a plugin from tx 2](https://github.com/fx/tx/blob/main/docs/manual/plugins.md#migrating-from-tx-2)
- [Releases](https://github.com/fx/tx/releases)

tx is MIT licensed.
