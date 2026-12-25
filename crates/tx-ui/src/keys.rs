use std::collections::VecDeque;

use serde_json::{Value, json};

use crate::Aim;

const NAMES: [(&str, &str); 39] = [
    ("enter", "enter"),
    ("escape", "escape"),
    ("tab", "tab"),
    ("backspace", "backspace"),
    ("delete", "delete"),
    ("insert", "insert"),
    ("space", "space"),
    ("up", "up"),
    ("down", "down"),
    ("left", "left"),
    ("right", "right"),
    ("home", "home"),
    ("end", "end"),
    ("pageup", "pageup"),
    ("pagedown", "pagedown"),
    ("f1", "f1"),
    ("f2", "f2"),
    ("f3", "f3"),
    ("f4", "f4"),
    ("f5", "f5"),
    ("f6", "f6"),
    ("f7", "f7"),
    ("f8", "f8"),
    ("f9", "f9"),
    ("f10", "f10"),
    ("f11", "f11"),
    ("f12", "f12"),
    ("f13", "f13"),
    ("f14", "f14"),
    ("f15", "f15"),
    ("f16", "f16"),
    ("f17", "f17"),
    ("f18", "f18"),
    ("f19", "f19"),
    ("f20", "f20"),
    ("f21", "f21"),
    ("f22", "f22"),
    ("f23", "f23"),
    ("f24", "f24"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modifier {
    Ctrl = 1,
    Alt = 2,
    Shift = 4,
    Meta = 8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers(u8);

impl Modifiers {
    #[must_use]
    pub fn with(self, modifier: Modifier, held: bool) -> Self {
        Self(self.0 | (u8::from(held) * modifier as u8))
    }

    #[must_use]
    pub fn holds(self, modifier: Modifier) -> bool {
        self.0 & modifier as u8 != 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub key: String,
    pub char: Option<String>,
    pub modifiers: Modifiers,
    pub seen: Option<String>,
}

impl Key {
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut value = json!({
            "key": self.key,
            "ctrl": self.modifiers.holds(Modifier::Ctrl),
            "alt": self.modifiers.holds(Modifier::Alt),
            "shift": self.modifiers.holds(Modifier::Shift),
            "meta": self.modifiers.holds(Modifier::Meta),
        });
        if let (Some(object), Some(typed)) = (value.as_object_mut(), &self.char) {
            object.insert(String::from("char"), Value::from(typed.as_str()));
        }
        value
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reserved {
    Home,
    Reload,
    Quit,
    Copy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    Reserved(Reserved),
    Key(Key),
    Pasting,
    Paste(String),
}

pub const PASTE_BOUND: usize = 1024 * 1024;

#[must_use]
pub fn pasted(press: Press, clipboard: impl FnOnce() -> Option<String>) -> Press {
    match press {
        Press::Pasting => Press::Paste(clipboard().unwrap_or_default()),
        other => other,
    }
}

#[must_use]
pub fn normalised(text: &str) -> Option<String> {
    let mut kept = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\r' => {
                characters.next_if_eq(&'\n');
                kept.push('\n');
            }
            '\n' | '\t' => kept.push(character),
            other if other.is_control() => {}
            other => kept.push(other),
        }
        if kept.len() > PASTE_BOUND {
            return None;
        }
    }
    Some(kept).filter(|kept| !kept.is_empty())
}

fn pastes(key: &str, modifiers: Modifiers) -> bool {
    let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
    let shift = Modifiers::default().with(Modifier::Shift, true);
    match key {
        "v" => modifiers == ctrl || modifiers == ctrl.with(Modifier::Shift, true),
        "insert" => modifiers == shift,
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Press(Press),
    Pointer(Aim),
}

#[derive(Debug, Default)]
pub struct Pacer {
    answering: bool,
    pending: VecDeque<Input>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Waits {
    Absorbed,
    Queued,
    Next,
}

impl Pacer {
    pub(crate) fn absorb(&mut self, mut judged: impl FnMut(&Input) -> Waits) {
        let mut kept = Vec::new();
        while let Some(input) = self.pending.pop_front() {
            match judged(&input) {
                Waits::Absorbed => {}
                Waits::Queued => kept.push(input),
                Waits::Next => {
                    self.pending.push_front(input);
                    break;
                }
            }
        }
        for input in kept.into_iter().rev() {
            self.pending.push_front(input);
        }
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }

    pub fn input(&mut self, input: Input) -> Option<Input> {
        if input == Input::Press(Press::Reserved(Reserved::Reload)) {
            self.clear();
        }
        if self.answering {
            self.pending.push_back(input);
            return None;
        }
        self.answering = true;
        Some(input)
    }

    pub fn again(&mut self, input: Input) -> Option<Input> {
        if self.answering {
            self.pending.push_front(input);
            return None;
        }
        self.answering = true;
        Some(input)
    }

    pub fn presented(&mut self) -> Option<Input> {
        let next = self.pending.pop_front();
        self.answering = next.is_some();
        next
    }
}

const MODIFIERS: [&str; 8] = [
    "shift", "control", "alt", "platform", "function", "capslock", "compose", "process",
];

#[must_use]
pub fn lone_modifier(framework: &str) -> bool {
    MODIFIERS.contains(&framework)
}

fn name(framework: &str) -> Option<String> {
    let mut characters = framework.chars();
    if let (Some(only), None) = (characters.next(), characters.next()) {
        return Some(only.to_lowercase().collect());
    }
    NAMES
        .iter()
        .find(|(from, _)| *from == framework)
        .map(|(_, to)| (*to).to_owned())
}

#[must_use]
pub fn press(framework: &str, typed: Option<&str>, modifiers: Modifiers) -> Option<Press> {
    let key = name(framework)?;
    if modifiers == Modifiers::default() {
        let reserved = match key.as_str() {
            "f9" => Some(Reserved::Home),
            "f8" => Some(Reserved::Reload),
            "f10" => Some(Reserved::Quit),
            _ => None,
        };
        if let Some(reserved) = reserved {
            return Some(Press::Reserved(reserved));
        }
    }
    if key == "c"
        && modifiers
            == Modifiers::default()
                .with(Modifier::Ctrl, true)
                .with(Modifier::Shift, true)
    {
        return Some(Press::Reserved(Reserved::Copy));
    }
    if pastes(&key, modifiers) {
        return Some(Press::Pasting);
    }
    let typed = typed
        .filter(|typed| !typed.is_empty() && !typed.chars().any(char::is_control))
        .map(str::to_owned);
    Some(Press::Key(Key {
        key,
        char: typed,
        modifiers,
        seen: None,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        Key, Modifier, Modifiers, PASTE_BOUND, Press, Reserved, normalised, pasted, press,
    };

    fn plain(key: &str, typed: Option<&str>) -> Press {
        Press::Key(Key {
            key: key.to_owned(),
            char: typed.map(str::to_owned),
            modifiers: Modifiers::default(),
            seen: None,
        })
    }

    #[test]
    fn named_keys_come_from_one_table() {
        assert_eq!(
            press("enter", None, Modifiers::default()),
            Some(plain("enter", None))
        );
        assert_eq!(
            press("pagedown", None, Modifiers::default()),
            Some(plain("pagedown", None))
        );
        assert_eq!(
            press("f24", None, Modifiers::default()),
            Some(plain("f24", None))
        );
        assert_eq!(
            press("space", Some(" "), Modifiers::default()),
            Some(plain("space", Some(" ")))
        );
    }

    #[test]
    fn a_key_that_is_one_character_is_named_by_it_in_lower_case() {
        let shift = Modifiers::default().with(Modifier::Shift, true);
        assert_eq!(
            press("A", Some("A"), shift),
            Some(Press::Key(Key {
                key: String::from("a"),
                char: Some(String::from("A")),
                modifiers: shift,
                seen: None,
            }))
        );
        assert_eq!(
            press("é", Some("é"), Modifiers::default()),
            Some(plain("é", Some("é")))
        );
        assert_eq!(
            press("/", Some("/"), Modifiers::default()),
            Some(plain("/", Some("/")))
        );
    }

    #[test]
    fn keys_the_table_does_not_know_are_not_delivered() {
        assert_eq!(press("back", None, Modifiers::default()), None);
        assert_eq!(press("f25", None, Modifiers::default()), None);
        assert_eq!(press("", None, Modifiers::default()), None);
    }

    #[test]
    fn a_typed_character_is_kept_only_when_it_is_printable() {
        assert_eq!(
            press("enter", Some("\r"), Modifiers::default()),
            Some(plain("enter", None))
        );
        assert_eq!(
            press("a", Some(""), Modifiers::default()),
            Some(plain("a", None))
        );
    }

    #[test]
    fn f8_f9_and_f10_without_a_modifier_are_reserved() {
        assert_eq!(
            press("f9", None, Modifiers::default()),
            Some(Press::Reserved(Reserved::Home))
        );
        assert_eq!(
            press("f8", None, Modifiers::default()),
            Some(Press::Reserved(Reserved::Reload))
        );
        assert_eq!(
            press("f10", None, Modifiers::default()),
            Some(Press::Reserved(Reserved::Quit))
        );
        for modifier in [
            Modifier::Ctrl,
            Modifier::Alt,
            Modifier::Shift,
            Modifier::Meta,
        ] {
            let modifiers = Modifiers::default().with(modifier, true);
            assert_eq!(
                press("f9", None, modifiers),
                Some(Press::Key(Key {
                    key: String::from("f9"),
                    char: None,
                    modifiers,
                    seen: None,
                }))
            );
        }
    }

    #[test]
    fn ctrl_shift_c_alone_is_reserved_and_ctrl_c_is_an_ordinary_key() {
        let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
        let copy = ctrl.with(Modifier::Shift, true);
        assert_eq!(
            press("C", None, copy),
            Some(Press::Reserved(Reserved::Copy))
        );
        assert_eq!(
            press("c", Some("C"), copy),
            Some(Press::Reserved(Reserved::Copy))
        );
        for modifiers in [
            ctrl,
            Modifiers::default().with(Modifier::Shift, true),
            copy.with(Modifier::Alt, true),
            copy.with(Modifier::Meta, true),
        ] {
            assert_eq!(
                press("c", None, modifiers),
                Some(Press::Key(Key {
                    key: String::from("c"),
                    char: None,
                    modifiers,
                    seen: None,
                }))
            );
        }
        assert_eq!(
            press("x", None, copy),
            Some(Press::Key(Key {
                key: String::from("x"),
                char: None,
                modifiers: copy,
                seen: None,
            }))
        );
    }

    #[test]
    fn a_key_is_delivered_as_plain_data() {
        let key = Key {
            key: String::from("a"),
            char: Some(String::from("A")),
            modifiers: Modifiers::default()
                .with(Modifier::Ctrl, false)
                .with(Modifier::Alt, true)
                .with(Modifier::Shift, true)
                .with(Modifier::Meta, false),
            seen: Some(String::from("https://example.com/")),
        };
        assert_eq!(
            key.to_value(),
            json!({ "key": "a", "char": "A", "ctrl": false, "alt": true, "shift": true, "meta": false })
        );
        let enter = Key {
            key: String::from("enter"),
            char: None,
            modifiers: Modifiers::default(),
            seen: None,
        };
        assert_eq!(
            enter.to_value(),
            json!({ "key": "enter", "ctrl": false, "alt": false, "shift": false, "meta": false })
        );
    }

    #[test]
    fn the_three_paste_shortcuts_and_no_other_are_pastes() {
        let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
        let shift = Modifiers::default().with(Modifier::Shift, true);
        for (name, typed, modifiers) in [
            ("v", Some("v"), ctrl),
            ("v", Some("V"), ctrl.with(Modifier::Shift, true)),
            ("insert", None, shift),
        ] {
            assert_eq!(
                press(name, typed, modifiers),
                Some(Press::Pasting),
                "{name}"
            );
        }
        for (name, typed, modifiers) in [
            ("v", Some("v"), Modifiers::default()),
            ("v", Some("V"), shift),
            ("v", Some("v"), ctrl.with(Modifier::Alt, true)),
            ("v", Some("v"), ctrl.with(Modifier::Meta, true)),
            (
                "v",
                Some("v"),
                Modifiers::default().with(Modifier::Meta, true),
            ),
            ("insert", None, Modifiers::default()),
            ("insert", None, ctrl),
            ("insert", None, shift.with(Modifier::Alt, true)),
        ] {
            assert!(
                matches!(press(name, typed, modifiers), Some(Press::Key(_))),
                "{name} {modifiers:?}"
            );
        }
    }

    #[test]
    fn only_a_paste_shortcut_reads_the_clipboard_and_carries_what_it_held() {
        let ctrl = Modifiers::default().with(Modifier::Ctrl, true);
        let reads = std::cell::Cell::new(0);
        let clipboard = || {
            reads.set(reads.get() + 1);
            Some(String::from("ab"))
        };
        assert_eq!(
            pasted(Press::Pasting, clipboard),
            Press::Paste(String::from("ab"))
        );
        assert_eq!(pasted(Press::Pasting, || None), Press::Paste(String::new()));
        let untouched = [
            press("v", Some("v"), Modifiers::default()),
            press("c", Some("c"), ctrl),
            press("f8", None, Modifiers::default()),
            Some(Press::Paste(String::from("given"))),
        ];
        for press in untouched.into_iter().flatten() {
            assert_eq!(pasted(press.clone(), clipboard), press);
        }
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn pasted_text_keeps_its_lines_as_line_feeds_and_its_tabs_and_loses_other_controls() {
        assert_eq!(
            normalised("one\r\ntwo\rthree\tfour\u{1b}x"),
            Some(String::from("one\ntwo\nthree\tfourx"))
        );
        assert_eq!(
            normalised("a\r\r\nb\n\rc\r"),
            Some(String::from("a\n\nb\n\nc\n"))
        );
        assert_eq!(
            normalised("\u{0}a\u{1f}b\u{7f}c\u{80}d\u{9f}e\u{a0}f中"),
            Some(String::from("abcde\u{a0}f中"))
        );
        for empty in ["", "\u{1b}", "\u{0}\u{7f}\u{85}"] {
            assert_eq!(normalised(empty), None, "{empty:?}");
        }
    }

    #[test]
    fn pasted_text_past_the_bound_once_normalised_is_dropped_whole() {
        let exact = "a".repeat(PASTE_BOUND);
        assert_eq!(normalised(&exact), Some(exact.clone()));
        assert_eq!(normalised(&format!("{exact}b")), None);
        assert_eq!(
            normalised(&format!("{exact}\u{1b}\u{7f}")),
            Some(exact.clone())
        );
        let crlf = "\r\n".repeat(PASTE_BOUND);
        assert_eq!(normalised(&crlf), Some("\n".repeat(PASTE_BOUND)));
        let short = "a".repeat(PASTE_BOUND - 2);
        assert_eq!(normalised(&format!("{short}中")), None);
        let fits = "a".repeat(PASTE_BOUND - 3);
        assert_eq!(normalised(&format!("{fits}中")), Some(format!("{fits}中")));
    }
}
