use std::collections::HashMap;

use serde_json::{Value, value::RawValue};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    literal: String,
    units: Vec<u16>,
}

impl Name {
    #[must_use]
    pub fn of(text: &str) -> Self {
        Self {
            literal: Value::from(text).to_string(),
            units: text.encode_utf16().collect(),
        }
    }

    #[must_use]
    pub fn literal(text: &str) -> Option<Self> {
        let raw: &RawValue = serde_json::from_str(text).ok()?;
        raw.get().starts_with('"').then(|| Self::read(raw.get()))
    }

    fn read(literal: &str) -> Self {
        Self {
            literal: literal.to_owned(),
            units: units(literal),
        }
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.literal
    }

    #[must_use]
    pub fn units(&self) -> &[u16] {
        &self.units
    }
}

fn units(literal: &str) -> Vec<u16> {
    let inner = literal
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_default();
    let mut units = Vec::new();
    let mut chars = inner.chars();
    while let Some(next) = chars.next() {
        if next != '\\' {
            units.extend_from_slice(next.encode_utf16(&mut [0; 2]));
            continue;
        }
        let escaped = chars.next().unwrap_or('\\');
        let unit = match escaped {
            'b' => 0x08,
            'f' => 0x0c,
            'n' => 0x0a,
            'r' => 0x0d,
            't' => 0x09,
            'u' => u16::from_str_radix(&chars.by_ref().take(4).collect::<String>(), 16)
                .unwrap_or_default(),
            other => u16::try_from(u32::from(other)).unwrap_or_default(),
        };
        units.push(unit);
    }
    units
}

struct Scan<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Scan<'a> {
    fn byte(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.byte(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn string(&mut self) {
        self.at += 1;
        while let Some(end) = self.text[self.at..].find('"') {
            let before = &self.text[self.at..self.at + end];
            self.at += end + 1;
            let slashes = before
                .bytes()
                .rev()
                .take_while(|&byte| byte == b'\\')
                .count();
            if slashes.is_multiple_of(2) {
                return;
            }
        }
        self.at = self.text.len();
    }

    fn nested(&mut self) {
        let mut depth = 0_usize;
        loop {
            let byte = self.byte().unwrap_or(b']');
            if byte == b'"' {
                self.string();
                continue;
            }
            self.at += 1;
            match byte {
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return;
            }
        }
    }

    fn value(&mut self) {
        match self.byte() {
            Some(b'"') => self.string(),
            Some(b'{' | b'[') => self.nested(),
            _ => {
                while !matches!(
                    self.byte(),
                    None | Some(b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r')
                ) {
                    self.at += 1;
                }
            }
        }
    }

    fn since(&self, from: usize) -> &'a str {
        self.text.get(from..self.at).unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Object {
    members: Vec<(Name, String)>,
    index: HashMap<Vec<u16>, usize>,
}

impl Object {
    pub fn parse(text: &str) -> Result<Option<Self>, serde_json::Error> {
        let raw: &RawValue = serde_json::from_str(text)?;
        if !raw.get().starts_with('{') {
            return Ok(None);
        }
        let mut scan = Scan {
            text: raw.get(),
            at: 1,
        };
        let mut object = Self::default();
        loop {
            scan.space();
            if scan.byte() != Some(b'"') {
                return Ok(Some(object));
            }
            let from = scan.at;
            scan.string();
            let name = Name::read(scan.since(from));
            scan.space();
            scan.at += 1;
            scan.space();
            let from = scan.at;
            scan.value();
            object.set(name, scan.since(from).to_owned());
            scan.space();
            scan.at += 1;
        }
    }

    #[must_use]
    pub fn get(&self, name: &Name) -> Option<&str> {
        let at = *self.index.get(&name.units)?;
        self.members.get(at).map(|(_, value)| value.as_str())
    }

    pub fn set(&mut self, name: Name, value: String) {
        let kept = self
            .index
            .get(&name.units)
            .and_then(|at| self.members.get_mut(*at));
        if let Some((_, kept)) = kept {
            *kept = value;
        } else {
            self.index.insert(name.units.clone(), self.members.len());
            self.members.push((name, value));
        }
    }

    pub fn remove(&mut self, name: &Name) -> bool {
        self.index.contains_key(&name.units) && self.retain(|member| member.units != name.units)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&Name) -> bool) -> bool {
        let before = self.members.len();
        self.members.retain(|(name, _)| keep(name));
        self.index = self
            .members
            .iter()
            .enumerate()
            .map(|(at, (name, _))| (name.units.clone(), at))
            .collect();
        self.members.len() != before
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.members.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    #[must_use]
    pub fn compact(&self) -> String {
        let members: Vec<String> = self
            .members
            .iter()
            .map(|(name, value)| format!("{}:{}", name.literal, minified(value)))
            .collect();
        format!("{{{}}}", members.join(","))
    }

    #[must_use]
    pub fn text(&self, depth: usize) -> String {
        self.lines(depth, str::to_owned)
    }

    #[must_use]
    pub fn spread(&self, depth: usize) -> String {
        self.lines(depth, minified)
    }

    fn lines(&self, depth: usize, written: fn(&str) -> String) -> String {
        if self.members.is_empty() {
            return String::from("{}");
        }
        let indent = "  ".repeat(depth);
        let members: Vec<String> = self
            .members
            .iter()
            .map(|(name, value)| format!("{indent}  {}: {}", name.literal, written(value)))
            .collect();
        format!("{{\n{}\n{indent}}}", members.join(",\n"))
    }
}

#[must_use]
pub fn minified(raw: &str) -> String {
    let mut scan = Scan { text: raw, at: 0 };
    let mut from = 0;
    let mut out = String::with_capacity(raw.len());
    while let Some(byte) = scan.byte() {
        match byte {
            b'"' => scan.string(),
            b' ' | b'\t' | b'\n' | b'\r' => {
                out.push_str(scan.since(from));
                scan.space();
                from = scan.at;
            }
            _ => scan.at += 1,
        }
    }
    out.push_str(scan.since(from));
    out
}
