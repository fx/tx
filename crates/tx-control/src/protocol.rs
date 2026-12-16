use std::time::Duration;

use tx_ui::{Modifier, Modifiers, Press, Size, press};

pub const LINE_BOUND: usize = 4 * 1024 * 1024;
pub const SIDE_BOUND: u64 = 1000;
pub const WAIT_BOUND: u64 = 600_000;
pub const QUIET: u64 = 250;
pub const MOST: u64 = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Press(Vec<Press>),
    Size(Size),
    Screen,
    Wait { quiet: Duration, most: Duration },
    Stats,
    Effects,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Busy,
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: Status,
    pub lines: Vec<String>,
}

impl Reply {
    #[must_use]
    pub fn ok(lines: Vec<String>) -> Self {
        Self {
            status: Status::Ok,
            lines,
        }
    }

    #[must_use]
    pub fn busy(lines: Vec<String>) -> Self {
        Self {
            status: Status::Busy,
            lines,
        }
    }

    #[must_use]
    pub fn error(message: &str) -> Self {
        Self {
            status: Status::Error(message.to_owned()),
            lines: Vec::new(),
        }
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut text = match &self.status {
            Status::Ok => String::from("ok\n"),
            Status::Busy => String::from("busy\n"),
            Status::Error(message) => format!("error {message}\n"),
        };
        for line in &self.lines {
            text.push_str(line);
            text.push('\n');
        }
        text.into_bytes()
    }
}

#[must_use]
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            other => escaped.push(other),
        }
    }
    escaped
}

pub fn unescape(text: &str) -> Result<String, String> {
    let mut decoded = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            decoded.push(character);
            continue;
        }
        match characters.next() {
            Some('\\') => decoded.push('\\'),
            Some('n') => decoded.push('\n'),
            Some('r') => decoded.push('\r'),
            Some('t') => decoded.push('\t'),
            Some(other) => {
                return Err(format!(
                    "\\{} is not an escape: write \\\\, \\n, \\r or \\t",
                    escape(&other.to_string())
                ));
            }
            None => return Err(String::from("a backslash ends the line")),
        }
    }
    Ok(decoded)
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", escape(text))
}

fn arguments(rest: Option<&str>) -> Result<Vec<String>, String> {
    rest.map_or_else(
        || Ok(Vec::new()),
        |rest| rest.split(' ').map(unescape).collect(),
    )
}

fn bare(verb: &str, rest: Option<&str>, command: Command) -> Result<Command, String> {
    match rest {
        None => Ok(command),
        Some(_) => Err(format!("{verb} takes no arguments")),
    }
}

fn number(text: &str, lowest: u64, highest: u64) -> Result<u64, String> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let value = text
        .parse::<u64>()
        .ok()
        .filter(|_| digits)
        .ok_or(format!("{} is not a whole number", quoted(text)))?;
    if value < lowest || value > highest {
        return Err(format!("{value} is outside {lowest} to {highest}"));
    }
    Ok(value)
}

fn modifier(word: &str) -> Result<Modifier, String> {
    match word {
        "ctrl" => Ok(Modifier::Ctrl),
        "alt" => Ok(Modifier::Alt),
        "shift" => Ok(Modifier::Shift),
        "meta" => Ok(Modifier::Meta),
        _ => Err(format!("unknown modifier {}", quoted(word))),
    }
}

fn key(arguments: &[String]) -> Result<Command, String> {
    let Some((name, words)) = arguments.split_first() else {
        return Err(String::from("key needs the name of a key"));
    };
    let mut modifiers = Modifiers::default();
    for word in words {
        let held = modifier(word)?;
        if modifiers.holds(held) {
            return Err(format!("the modifier {word} is given twice"));
        }
        modifiers = modifiers.with(held, true);
    }
    let mut characters = name.chars();
    let single = characters.next().filter(|_| characters.next().is_none());
    let unknown = format!("unknown key {}", quoted(name));
    if single.is_some_and(char::is_control) {
        return Err(unknown);
    }
    let plain = !modifiers.holds(Modifier::Ctrl)
        && !modifiers.holds(Modifier::Alt)
        && !modifiers.holds(Modifier::Meta);
    let shifted = modifiers.holds(Modifier::Shift);
    let text: Option<String> = match single {
        Some(character) if plain && shifted => Some(character.to_uppercase().collect()),
        Some(character) if plain => Some(character.to_lowercase().collect()),
        None if plain && name == "space" => Some(String::from(" ")),
        _ => None,
    };
    let pressed = press(name, text.as_deref(), modifiers).ok_or(unknown)?;
    Ok(Command::Press(vec![pressed]))
}

fn typed(character: char) -> Option<Press> {
    let shift = Modifiers::default().with(Modifier::Shift, true);
    let text = character.to_string();
    match character {
        '\n' => press("enter", None, Modifiers::default()),
        '\t' => press("tab", None, Modifiers::default()),
        ' ' => press("space", Some(" "), Modifiers::default()),
        upper if upper.is_uppercase() => press(&text, Some(&text), shift),
        _ => press(&text, Some(&text), Modifiers::default()),
    }
}

fn typing(text: &str) -> Result<Command, String> {
    if let Some(control) = text
        .chars()
        .find(|character| character.is_control() && !matches!(character, '\n' | '\t'))
    {
        return Err(format!(
            "type cannot carry the control character U+{:04X}",
            u32::from(control)
        ));
    }
    Ok(Command::Press(text.chars().filter_map(typed).collect()))
}

fn size(arguments: &[String]) -> Result<Command, String> {
    let [columns, rows] = arguments else {
        return Err(String::from(
            "size takes a number of columns and a number of rows",
        ));
    };
    let columns = number(columns, 1, SIDE_BOUND)?;
    let rows = number(rows, 1, SIDE_BOUND)?;
    Ok(Command::Size(Size {
        columns: u16::try_from(columns).unwrap_or(u16::MAX),
        rows: u16::try_from(rows).unwrap_or(u16::MAX),
    }))
}

fn wait(arguments: &[String]) -> Result<Command, String> {
    if arguments.len() > 2 {
        return Err(String::from(
            "wait takes at most a quiet time and a longest time",
        ));
    }
    let mut given = arguments.iter();
    let mut next = |default: u64| {
        given
            .next()
            .map_or(Ok(default), |text| number(text, 0, WAIT_BOUND))
            .map(Duration::from_millis)
    };
    let quiet = next(QUIET)?;
    let most = next(MOST)?;
    Ok(Command::Wait { quiet, most })
}

pub fn parse(line: &str) -> Result<Command, String> {
    let (verb, rest) = match line.split_once(' ') {
        Some((verb, rest)) => (verb, Some(rest)),
        None => (line, None),
    };
    match verb {
        "key" => key(&arguments(rest)?),
        "type" => typing(&unescape(rest.unwrap_or_default())?),
        "paste" => Ok(Command::Press(vec![Press::Paste(unescape(
            rest.unwrap_or_default(),
        )?)])),
        "size" => size(&arguments(rest)?),
        "screen" => bare(verb, rest, Command::Screen),
        "wait" => wait(&arguments(rest)?),
        "stats" => bare(verb, rest, Command::Stats),
        "effects" => bare(verb, rest, Command::Effects),
        "quit" => bare(verb, rest, Command::Quit),
        _ => Err(format!("unknown command {}", quoted(verb))),
    }
}

#[must_use]
pub fn line(arguments: &[String]) -> String {
    let mut line = arguments
        .iter()
        .map(|argument| escape(argument))
        .collect::<Vec<_>>()
        .join(" ");
    line.push('\n');
    line
}

#[must_use]
pub fn most(arguments: &[String]) -> Duration {
    let millis = match arguments {
        [verb, _, most, ..] if verb == "wait" => most.parse().unwrap_or(MOST),
        [verb, ..] if verb == "wait" => MOST,
        _ => 0,
    };
    Duration::from_millis(millis)
}
