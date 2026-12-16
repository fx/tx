use std::fmt::Write;

use tx_ui::KEYS;

pub struct Listed {
    pub name: String,
    pub description: Option<String>,
}

const HEAD: &str = "usage: tx [<plugin> [arguments...]]
       tx marketplace <command> [arguments...]
       tx update
       tx drive serve <socket> [<plugin> [arguments...]]
       tx drive send <socket> <command> [arguments...]
       tx --help | --version

Run tx with no arguments to open the application on the home screen. Every argument after a
plugin's name belongs to that plugin.

host commands:
  marketplace  add, list, remove, install and export marketplaces
  update       update tx and the installed marketplaces
  drive        run tx without a window and send it commands over a Unix socket

plugins:
";

pub fn usage(plugins: &[Listed]) -> String {
    let mut text = String::from(HEAD);
    if plugins.is_empty() {
        text.push_str("  none installed; add a marketplace with tx marketplace add <source>\n");
    }
    let width = plugins
        .iter()
        .map(|plugin| plugin.name.len())
        .max()
        .unwrap_or_default();
    for plugin in plugins {
        let line = match &plugin.description {
            Some(description) => format!("  {:width$}  {description}", plugin.name),
            None => format!("  {}", plugin.name),
        };
        let _ = writeln!(text, "{line}");
    }
    let _ = writeln!(text, "\nkeys in the application: {KEYS}");
    text
}
