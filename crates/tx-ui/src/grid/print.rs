use std::ffi::OsString;

use serde_json::Value;
use tx_plugin::Terminal;

use super::{cells::content, geometry::lines};
use crate::{Appearance, Hue, Run, Theme, dialog::request::reader, hues_enabled};

pub const UNKNOWN_WIDTH: u32 = 80;
const RESET: &str = "\u{1b}[0m";

fn hue(hue: Hue) -> &'static str {
    match hue {
        Hue::Black => "30",
        Hue::Red => "31",
        Hue::Green => "32",
        Hue::Yellow => "33",
        Hue::Blue => "34",
        Hue::Magenta => "35",
        Hue::Cyan => "36",
        Hue::White => "37",
        Hue::Gray => "90",
    }
}

fn codes(appearance: Appearance, hues: bool) -> Vec<&'static str> {
    let mut codes = Vec::new();
    if appearance.bold {
        codes.push("1");
    }
    if appearance.dim {
        codes.push("2");
    }
    if appearance.inverse {
        codes.push("7");
    }
    codes.extend(appearance.hue.filter(|_| hues).map(hue));
    codes
}

fn styled(run: &Run, appearance: Appearance, hues: bool) -> String {
    let codes = codes(appearance, hues);
    let (body, tail) = if appearance.inverse {
        (run.text.as_str(), "")
    } else {
        let body = run.text.trim_end_matches(' ');
        (body, &run.text[body.len()..])
    };
    if codes.is_empty() || body.is_empty() {
        return run.text.clone();
    }
    format!("\u{1b}[{}m{body}{RESET}{tail}", codes.join(";"))
}

pub fn text(lines: &[Vec<Run>], theme: &Theme, hues: bool) -> String {
    lines
        .iter()
        .map(|line| {
            let mut printed: String = line
                .iter()
                .map(|run| styled(run, theme.variables.get(run.variable), hues))
                .collect();
            printed.push('\n');
            printed
        })
        .collect()
}

pub fn printed(
    request: &Value,
    terminal: &Terminal,
    environment: impl Fn(&str) -> Option<OsString>,
) -> Result<String, String> {
    let reader = reader(request, "request")?;
    let grid = content(&reader)?;
    let hues = hues_enabled(reader.flag("colour")?, environment, terminal.stdout);
    let width = terminal.columns.map_or(UNKNOWN_WIDTH, u32::from);
    Ok(text(&lines(&grid, width), &Theme::DEFAULT, hues))
}
