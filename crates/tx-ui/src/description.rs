use std::{collections::HashMap, fmt};

use serde_json::{Map, Number, Value};
use tx_plugin::{Origins, Remote, remote};

use crate::grid::{self, Grid};

const QUOTED: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Color {
    #[must_use]
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    #[must_use]
    pub const fn grey(level: u8) -> Self {
        Self::new(level, level, level)
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let channel = |at: usize| {
            digits
                .get(at..at + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        };
        Some(Self {
            red: channel(0)?,
            green: channel(2)?,
            blue: channel(4)?,
        })
    }

    #[must_use]
    pub fn rgb(self) -> u32 {
        u32::from(self.red) << 16 | u32::from(self.green) << 8 | u32::from(self.blue)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outline {
    Chrome,
    Color(Color),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub variable: Option<String>,
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub bold: Option<bool>,
    pub round: bool,
    pub outline: Option<Outline>,
    pub click: Option<String>,
    pub hover: Option<String>,
    pub wheel: Option<String>,
    pub highlight: Option<bool>,
    pub href: Option<String>,
    pub focus: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Padding {
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sizing {
    pub grow: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub pad: Padding,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Svg(String),
    Asset(String),
    Remote(String),
    Refused(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Interactive {
    pub kind: String,
    pub id: String,
    pub focus: bool,
    pub path: String,
    pub members: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text(String),
    Row {
        gap: u32,
        children: Vec<Node>,
    },
    Col {
        gap: u32,
        children: Vec<Node>,
    },
    Box {
        title: Option<String>,
        children: Vec<Node>,
    },
    Layer {
        children: Vec<Node>,
    },
    Rule {
        vertical: bool,
    },
    Spinner,
    Image(Source),
    Grid(Grid),
    Interactive(Interactive),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub style: Style,
    pub sizing: Sizing,
    pub content: Content,
}

impl Node {
    #[must_use]
    pub fn new(content: Content) -> Self {
        Self {
            style: Style::default(),
            sizing: Sizing::default(),
            content,
        }
    }

    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::new(Content::Text(text.into()))
    }

    #[must_use]
    pub fn col(children: Vec<Node>) -> Self {
        Self::new(Content::Col { gap: 0, children })
    }

    #[must_use]
    pub fn styled(self, style: Style) -> Self {
        Self { style, ..self }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Description {
    pub root: Node,
    pub focused: Option<Interactive>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub path: String,
    pub reason: String,
}

impl fmt::Display for Invalid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "the plugin described an invalid screen: {} {}",
            self.path, self.reason
        )
    }
}

impl std::error::Error for Invalid {}

pub(crate) fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

pub(crate) fn quoted(text: &str) -> String {
    let mut characters = text.chars();
    let kept: String = characters.by_ref().take(QUOTED).collect();
    let marker = if characters.next().is_some() {
        "…"
    } else {
        ""
    };
    format!("\"{kept}{marker}\"")
}

fn whole(number: &Number) -> Option<u32> {
    if let Some(integer) = number.as_u64() {
        return Some(u32::try_from(integer).unwrap_or(u32::MAX));
    }
    let real = number.as_f64()?;
    (real >= 0.0 && real.fract() == 0.0).then(|| {
        real.to_string().parse::<u64>().map_or(u32::MAX, |integer| {
            u32::try_from(integer).unwrap_or(u32::MAX)
        })
    })
}

struct Members<'a> {
    object: &'a Map<String, Value>,
    path: &'a str,
}

impl<'a> Members<'a> {
    fn invalid(&self, reason: String) -> Invalid {
        Invalid {
            path: self.path.to_owned(),
            reason,
        }
    }

    fn wrong(&self, name: &str, expected: &str, found: &Value) -> Invalid {
        self.invalid(format!("has {name} {}, not {expected}", kind(found)))
    }

    fn string(&self, name: &str) -> Result<Option<&'a str>, Invalid> {
        self.object.get(name).map_or(Ok(None), |value| {
            value
                .as_str()
                .map(Some)
                .ok_or_else(|| self.wrong(name, "a string", value))
        })
    }

    fn boolean(&self, name: &str) -> Result<Option<bool>, Invalid> {
        self.object.get(name).map_or(Ok(None), |value| {
            value
                .as_bool()
                .map(Some)
                .ok_or_else(|| self.wrong(name, "a boolean", value))
        })
    }

    fn cells(&self, name: &str) -> Result<Option<u32>, Invalid> {
        self.object.get(name).map_or(Ok(None), |value| {
            value.as_number().and_then(whole).map(Some).ok_or_else(|| {
                self.invalid(format!(
                    "has {name} {value}, not a whole number of cells, zero or more"
                ))
            })
        })
    }

    fn color(&self, name: &str) -> Result<Option<Color>, Invalid> {
        self.string(name)?.map_or(Ok(None), |text| {
            Color::parse(text).map(Some).ok_or_else(|| {
                self.invalid(format!(
                    "has {name} {}, not a colour written #rrggbb",
                    quoted(text)
                ))
            })
        })
    }

    fn required<T>(&self, name: &str, found: Option<T>, what: &str) -> Result<T, Invalid> {
        found.ok_or_else(|| self.invalid(format!("is {what} without {name}")))
    }

    fn style(&self) -> Result<Style, Invalid> {
        Ok(Style {
            variable: self.string("variable")?.map(str::to_owned),
            fg: self.color("fg")?,
            bg: self.color("bg")?,
            bold: self.boolean("bold")?,
            ..Style::default()
        })
    }

    fn outline(&self) -> Result<Option<Outline>, Invalid> {
        match self.object.get("outline") {
            None | Some(Value::Bool(false)) => Ok(None),
            Some(Value::Bool(true)) => Ok(Some(Outline::Chrome)),
            Some(Value::String(_)) => Ok(self.color("outline")?.map(Outline::Color)),
            Some(other) => Err(self.wrong("outline", "a boolean or a colour", other)),
        }
    }

    fn named(&self, name: &str) -> Result<Option<String>, Invalid> {
        match self.object.get(name) {
            None => Ok(None),
            Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
            Some(Value::String(_)) => {
                Err(self.invalid(format!("has an empty {name}, not a non-empty string")))
            }
            Some(other) => Err(self.wrong(name, "a non-empty string", other)),
        }
    }

    fn href(&self) -> Result<Option<String>, Invalid> {
        self.string("href")?.map_or(Ok(None), |text| {
            tx_plugin::address(text).map(Some).map_err(|reason| {
                self.invalid(format!(
                    "has href {}, which is not an address tx opens: {reason}",
                    quoted(text)
                ))
            })
        })
    }

    fn link(&self) -> Result<Style, Invalid> {
        let href = self.href()?;
        let focus = self.boolean("focus")?.unwrap_or(false);
        if focus && href.is_none() {
            return Err(self.invalid(String::from(
                "is focused without an href: only a link takes focus on a node of this type",
            )));
        }
        Ok(Style {
            highlight: self.boolean("highlight")?,
            href,
            focus,
            ..Style::default()
        })
    }

    fn decorated(&self) -> Result<Style, Invalid> {
        let Style {
            highlight,
            href,
            focus,
            ..
        } = self.link()?;
        Ok(Style {
            round: self.boolean("round")?.unwrap_or(false),
            outline: self.outline()?,
            click: self.named("click")?,
            hover: self.named("hover")?,
            wheel: self.named("wheel")?,
            highlight,
            href,
            focus,
            ..self.style()?
        })
    }

    fn sizing(&self) -> Result<Sizing, Invalid> {
        Ok(Sizing {
            grow: self.boolean("grow")?.unwrap_or(false),
            width: self.cells("width")?,
            height: self.cells("height")?,
            pad: Padding::default(),
        })
    }

    fn padded(&self) -> Result<Sizing, Invalid> {
        let pad = self.cells("pad")?;
        let x = self.cells("padX")?;
        let y = self.cells("padY")?;
        Ok(Sizing {
            pad: Padding {
                x: x.or(pad).unwrap_or(0),
                y: y.or(pad).unwrap_or(0),
            },
            ..self.sizing()?
        })
    }

    fn children(&self, what: &str) -> Result<&'a [Value], Invalid> {
        let value = self.object.get("children");
        let value = self.required("children", value, what)?;
        value
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| self.wrong("children", "an array", value))
    }
}

struct Validator<'a> {
    interactive: &'a [&'a str],
    ids: HashMap<String, String>,
    focused: Option<Interactive>,
    first: Option<String>,
}

impl Validator<'_> {
    fn focus(&mut self, members: &Members<'_>) -> Result<(), Invalid> {
        if let Some(first) = &self.first {
            return Err(members.invalid(format!(
                "is focused, and so is {first}: at most one node is focused"
            )));
        }
        self.first = Some(members.path.to_owned());
        Ok(())
    }

    fn styled(&mut self, members: &Members<'_>, style: Style) -> Result<Style, Invalid> {
        if style.focus {
            self.focus(members)?;
        }
        Ok(style)
    }

    fn children(&mut self, values: &[Value], path: &str) -> Result<Vec<Node>, Invalid> {
        values
            .iter()
            .enumerate()
            .map(|(index, value)| self.node(value, &format!("{path}.children[{index}]")))
            .collect()
    }

    fn node(&mut self, value: &Value, path: &str) -> Result<Node, Invalid> {
        let Some(object) = value.as_object() else {
            return Err(Invalid {
                path: path.to_owned(),
                reason: format!("is {}, not a node", kind(value)),
            });
        };
        let members = Members { object, path };
        let Some(kind) = members.string("type")? else {
            return Err(members.invalid(String::from("is a node without type")));
        };
        let mut sizing = members.sizing()?;
        let content = match kind {
            "text" => {
                let text = members.string("text")?;
                Content::Text(members.required("text", text, "a text node")?.to_owned())
            }
            "rule" => Content::Rule {
                vertical: members.boolean("vertical")?.unwrap_or(false),
            },
            "spinner" => Content::Spinner,
            "row" | "col" => {
                sizing = members.padded()?;
                let what = if kind == "row" {
                    "a row node"
                } else {
                    "a col node"
                };
                let gap = members.cells("gap")?.unwrap_or(0);
                let children = self.children(members.children(what)?, path)?;
                if kind == "row" {
                    Content::Row { gap, children }
                } else {
                    Content::Col { gap, children }
                }
            }
            "box" => {
                sizing = members.padded()?;
                let title = members.string("title")?.map(str::to_owned);
                let children = self.children(members.children("a box node")?, path)?;
                Content::Box { title, children }
            }
            "layer" => {
                sizing = members.padded()?;
                let children = self.children(members.children("a layer node")?, path)?;
                Content::Layer { children }
            }
            "image" => {
                let node = Self::image(&members, sizing)?;
                let style = self.styled(&members, node.style)?;
                return Ok(Node { style, ..node });
            }
            "grid" => {
                let grid = grid::grid(value, "grid")
                    .map_err(|reason| members.invalid(format!("has an invalid grid: {reason}")))?;
                return Ok(Node {
                    style: Style::default(),
                    sizing,
                    content: Content::Grid(grid),
                });
            }
            other if self.interactive.contains(&other) => {
                return self.interactive(&members, other, sizing);
            }
            other => {
                return Err(members.invalid(format!("has the unknown type {}", quoted(other))));
            }
        };
        let style = members.decorated()?;
        Ok(Node {
            style: self.styled(&members, style)?,
            sizing,
            content,
        })
    }

    fn image(members: &Members<'_>, sizing: Sizing) -> Result<Node, Invalid> {
        let svg = members
            .string("svg")?
            .map(|svg| Source::Svg(svg.to_owned()));
        let src = members.string("src")?.map(|src| {
            if remote(src, &Origins::Any) == Remote::Local {
                Source::Asset(src.to_owned())
            } else {
                Source::Remote(src.to_owned())
            }
        });
        let source = members.required("svg or src", svg.or(src), "an image node")?;
        Ok(Node {
            style: members.link()?,
            sizing,
            content: Content::Image(source),
        })
    }

    fn interactive(
        &mut self,
        members: &Members<'_>,
        kind: &str,
        sizing: Sizing,
    ) -> Result<Node, Invalid> {
        let id = members
            .string("id")?
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                members.invalid(format!(
                    "is a {kind} node without an id: an interactive node needs a non-empty string id"
                ))
            })?;
        if let Some(first) = self.ids.get(id) {
            return Err(members.invalid(format!(
                "has the id {}, which {first} already has",
                quoted(id)
            )));
        }
        self.ids.insert(id.to_owned(), members.path.to_owned());
        let focus = members.boolean("focus")?.unwrap_or(false);
        let node = Interactive {
            kind: kind.to_owned(),
            id: id.to_owned(),
            focus,
            path: members.path.to_owned(),
            members: members.object.clone(),
        };
        if focus {
            self.focus(members)?;
            self.focused = Some(node.clone());
        }
        Ok(Node {
            style: members.style()?,
            sizing,
            content: Content::Interactive(node),
        })
    }
}

pub fn validate(value: &Value, interactive: &[&str]) -> Result<Description, Invalid> {
    let mut validator = Validator {
        interactive,
        ids: HashMap::new(),
        focused: None,
        first: None,
    };
    let root = validator.node(value, "root")?;
    Ok(Description {
        root,
        focused: validator.focused,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        Color, Content, Description, Interactive, Invalid, Node, Outline, Padding, Sizing, Source,
        Style, validate,
    };

    fn valid(value: &Value) -> Node {
        validate(value, &[]).expect("the description is valid").root
    }

    fn invalid(value: &Value) -> String {
        validate(value, &["probe"])
            .expect_err("the description is invalid")
            .to_string()
    }

    fn text(text: &str) -> Node {
        Node::text(text)
    }

    #[test]
    fn colours_are_written_rrggbb() {
        assert_eq!(
            Color::parse("#0a1B2c"),
            Some(Color {
                red: 0x0a,
                green: 0x1b,
                blue: 0x2c
            })
        );
        assert_eq!(Color::parse("#0a1b2c").map(Color::rgb), Some(0x000a_1b2c));
        for refused in [
            "0a1b2c", "#0a1b2", "#0a1b2c3", "#+a1b2c", "#0a1b2g", "green", "#é1b2c",
        ] {
            assert_eq!(Color::parse(refused), None, "{refused}");
        }
    }

    #[test]
    fn an_image_may_give_one_axis_or_neither() {
        let sized = |node: Value| valid(&node).sizing;
        assert_eq!(
            sized(json!({ "type": "image", "src": "a.png", "width": 3 })),
            Sizing {
                width: Some(3),
                ..Sizing::default()
            }
        );
        assert_eq!(
            sized(json!({ "type": "image", "svg": "<svg/>", "height": 0 })),
            Sizing {
                height: Some(0),
                ..Sizing::default()
            }
        );
        assert_eq!(
            valid(&json!({ "type": "image", "src": "a.png", "grow": true })),
            Node {
                style: Style::default(),
                sizing: Sizing {
                    grow: true,
                    ..Sizing::default()
                },
                content: Content::Image(Source::Asset(String::from("a.png"))),
            }
        );
    }

    #[test]
    fn every_node_type_is_read() {
        let root = valid(&json!({
            "type": "col",
            "gap": 1,
            "children": [
                { "type": "text", "text": "a", "fg": "#ff0000", "bg": "#00ff00", "bold": true, "variable": "danger" },
                { "type": "row", "children": [], "grow": true, "width": 3, "height": 2 },
                { "type": "box", "title": "t", "children": [] },
                { "type": "box", "children": [] },
                { "type": "image", "svg": "<svg/>", "width": 4, "height": 2 },
                { "type": "image", "src": "a.png", "width": 4, "height": 2 },
                { "type": "layer", "children": [{ "type": "rule" }], "padX": 2, "pad": 1 },
                { "type": "rule", "vertical": true, "round": true, "outline": "#0000ff" },
                { "type": "rule", "vertical": false, "outline": true },
            ],
        }));
        let image = |source| Node {
            style: Style::default(),
            sizing: Sizing {
                grow: false,
                width: Some(4),
                height: Some(2),
                ..Sizing::default()
            },
            content: Content::Image(source),
        };
        assert_eq!(
            root,
            Node::new(Content::Col {
                gap: 1,
                children: vec![
                    text("a").styled(Style {
                        variable: Some(String::from("danger")),
                        fg: Color::parse("#ff0000"),
                        bg: Color::parse("#00ff00"),
                        bold: Some(true),
                        ..Style::default()
                    }),
                    Node {
                        style: Style::default(),
                        sizing: Sizing {
                            grow: true,
                            width: Some(3),
                            height: Some(2),
                            ..Sizing::default()
                        },
                        content: Content::Row {
                            gap: 0,
                            children: vec![]
                        },
                    },
                    Node::new(Content::Box {
                        title: Some(String::from("t")),
                        children: vec![]
                    }),
                    Node::new(Content::Box {
                        title: None,
                        children: vec![]
                    }),
                    image(Source::Svg(String::from("<svg/>"))),
                    image(Source::Asset(String::from("a.png"))),
                    Node {
                        style: Style::default(),
                        sizing: Sizing {
                            pad: Padding { x: 2, y: 1 },
                            ..Sizing::default()
                        },
                        content: Content::Layer {
                            children: vec![Node::new(Content::Rule { vertical: false })],
                        },
                    },
                    Node::new(Content::Rule { vertical: true }).styled(Style {
                        round: true,
                        outline: Some(Outline::Color(Color::new(0, 0, 0xff))),
                        ..Style::default()
                    }),
                    Node::new(Content::Rule { vertical: false }).styled(Style {
                        outline: Some(Outline::Chrome),
                        ..Style::default()
                    }),
                ],
            })
        );
    }

    #[test]
    fn false_draws_what_an_absent_member_draws() {
        assert_eq!(
            valid(&json!({ "type": "text", "text": "a", "outline": false, "round": false })),
            text("a")
        );
        assert_eq!(
            valid(&json!({ "type": "rule", "vertical": false })),
            valid(&json!({ "type": "rule" }))
        );
    }

    #[test]
    fn padding_is_read_on_the_four_containers_only() {
        let padded = |kind: &str| {
            let mut node = json!({ "type": kind, "children": [], "text": "", "pad": 3, "padY": 1 });
            if kind == "rule" || kind == "spinner" {
                node = json!({ "type": kind, "pad": 3, "padY": 1 });
            }
            valid(&node).sizing.pad
        };
        for kind in ["row", "col", "box", "layer"] {
            assert_eq!(padded(kind), Padding { x: 3, y: 1 }, "{kind}");
        }
        for kind in ["text", "rule", "spinner"] {
            assert_eq!(padded(kind), Padding::default(), "{kind}");
        }
        assert_eq!(
            valid(&json!({ "type": "text", "text": "", "pad": -1, "padX": "a" })).sizing,
            Sizing::default()
        );
        assert_eq!(
            valid(&json!({ "type": "row", "children": [], "padX": 2 }))
                .sizing
                .pad,
            Padding { x: 2, y: 0 }
        );
    }

    #[test]
    fn decoration_is_read_on_styled_nodes_only() {
        let description = validate(
            &json!({ "type": "probe", "id": "a", "round": true, "outline": true, "click": "a", "highlight": 1, "hover": 1, "wheel": 1 }),
            &["probe"],
        )
        .expect("the description is valid");
        assert_eq!(description.root.style, Style::default());
        assert_eq!(
            valid(
                &json!({ "type": "grid", "rows": [["a"]], "outline": 1, "click": "", "highlight": 1, "wheel": "" })
            )
            .style,
            Style::default()
        );
        assert_eq!(
            valid(
                &json!({ "type": "image", "svg": "<svg/>", "width": 1, "height": 1, "hover": 2, "wheel": 3 })
            )
            .style,
            Style::default()
        );
    }

    #[test]
    fn click_and_hover_ids_are_the_plugin_s_own_and_may_repeat() {
        let pointed = |id: &str| Style {
            click: Some(id.to_owned()),
            hover: Some(String::from("menu")),
            ..Style::default()
        };
        let row = |id: &str| json!({ "type": "row", "click": id, "hover": "menu", "children": [] });
        let styles: Vec<Style> = [
            row("open:3"),
            row("open:3"),
            json!({ "type": "text", "text": "a", "click": "a", "hover": "a" }),
            json!({ "type": "box", "click": "b", "children": [] }),
            json!({ "type": "layer", "hover": "c", "children": [] }),
            json!({ "type": "rule", "click": "d" }),
        ]
        .iter()
        .map(|child| valid(child).style)
        .collect();
        assert_eq!(
            styles,
            [
                pointed("open:3"),
                pointed("open:3"),
                Style {
                    click: Some(String::from("a")),
                    hover: Some(String::from("a")),
                    ..Style::default()
                },
                Style {
                    click: Some(String::from("b")),
                    ..Style::default()
                },
                Style {
                    hover: Some(String::from("c")),
                    ..Style::default()
                },
                Style {
                    click: Some(String::from("d")),
                    ..Style::default()
                },
            ]
        );
    }

    #[test]
    fn a_wheel_id_is_read_on_every_styled_node() {
        for node in [
            json!({ "type": "text", "text": "a", "wheel": "list" }),
            json!({ "type": "row", "children": [], "wheel": "list" }),
            json!({ "type": "col", "children": [], "wheel": "list" }),
            json!({ "type": "box", "children": [], "wheel": "list" }),
            json!({ "type": "layer", "children": [], "wheel": "list" }),
            json!({ "type": "rule", "wheel": "list" }),
            json!({ "type": "spinner", "wheel": "list" }),
        ] {
            assert_eq!(
                valid(&node).style,
                Style {
                    wheel: Some(String::from("list")),
                    ..Style::default()
                },
                "{node}"
            );
        }
    }

    #[test]
    fn a_highlight_is_read_as_written_on_every_styled_node_and_on_an_image() {
        for node in [
            json!({ "type": "text", "text": "a" }),
            json!({ "type": "row", "children": [] }),
            json!({ "type": "col", "children": [] }),
            json!({ "type": "box", "children": [] }),
            json!({ "type": "layer", "children": [] }),
            json!({ "type": "rule" }),
            json!({ "type": "spinner" }),
            json!({ "type": "image", "svg": "<svg/>" }),
        ] {
            assert_eq!(valid(&node).style.highlight, None, "{node}");
            for highlight in [true, false] {
                let mut written = node.clone();
                written["highlight"] = json!(highlight);
                assert_eq!(
                    valid(&written).style,
                    Style {
                        highlight: Some(highlight),
                        ..Style::default()
                    },
                    "{written}"
                );
            }
        }
    }

    #[test]
    fn a_spinner_takes_the_style_and_sizing_of_every_node() {
        assert_eq!(
            valid(&json!({
                "type": "spinner",
                "variable": "accent",
                "fg": "#00ff00",
                "bold": true,
                "round": true,
                "outline": true,
                "click": "busy",
                "hover": "busy",
                "width": 3,
                "grow": true,
                "text": "ignored",
                "children": 1,
            })),
            Node {
                style: Style {
                    variable: Some(String::from("accent")),
                    fg: Color::parse("#00ff00"),
                    bold: Some(true),
                    round: true,
                    outline: Some(Outline::Chrome),
                    click: Some(String::from("busy")),
                    hover: Some(String::from("busy")),
                    ..Style::default()
                },
                sizing: Sizing {
                    grow: true,
                    width: Some(3),
                    ..Sizing::default()
                },
                content: Content::Spinner,
            }
        );
        assert_eq!(
            invalid(&json!({ "type": "col", "children": [{ "type": "spinner", "height": -1 }] })),
            "the plugin described an invalid screen: root.children[0] has height -1, not a whole number of cells, zero or more"
        );
        assert_eq!(
            invalid(&json!({ "type": "spinner", "fg": "green" })),
            "the plugin described an invalid screen: root has fg \"green\", not a colour written #rrggbb"
        );
    }

    #[test]
    fn members_the_host_does_not_define_are_ignored() {
        assert_eq!(
            valid(&json!({ "type": "text", "text": "a", "blink": true, "focus": false, "id": 1 })),
            text("a")
        );
        assert_eq!(
            valid(&json!({ "type": "image", "svg": "<svg/>", "src": "a.png", "width": 1, "height": 1, "fg": 3 })).content,
            Content::Image(Source::Svg(String::from("<svg/>")))
        );
    }

    #[test]
    fn sizes_are_whole_cells_zero_or_more() {
        let sized = |width: Value| {
            validate(&json!({ "type": "text", "text": "", "width": width }), &[])
                .map(|description| description.root.sizing.width)
        };
        assert_eq!(sized(json!(0)), Ok(Some(0)));
        assert_eq!(sized(json!(12)), Ok(Some(12)));
        assert_eq!(sized(json!(12.0)), Ok(Some(12)));
        assert_eq!(sized(json!(5_000_000_000_u64)), Ok(Some(u32::MAX)));
        assert_eq!(sized(json!(1.0e21)), Ok(Some(u32::MAX)));
        assert_eq!(sized(json!(1.0e10)), Ok(Some(u32::MAX)));
        for refused in [json!(-1), json!(1.5), json!(-0.5), json!("3"), json!(null)] {
            assert!(sized(refused.clone()).is_err(), "{refused}");
        }
        assert_eq!(
            invalid(&json!({ "type": "row", "gap": 0.5, "children": [] })),
            "the plugin described an invalid screen: root has gap 0.5, not a whole number of cells, zero or more"
        );
    }

    #[test]
    fn an_invalid_description_is_refused_whole_with_the_path_to_the_node() {
        let description = json!({
            "type": "col",
            "children": [
                { "type": "text", "text": "fine" },
                { "type": "box", "children": [{ "type": "tabel" }] },
            ],
        });
        let refused = validate(&description, &[]).expect_err("one node is invalid");
        assert_eq!(
            refused,
            Invalid {
                path: String::from("root.children[1].children[0]"),
                reason: String::from("has the unknown type \"tabel\""),
            }
        );
        assert_eq!(
            refused.to_string(),
            "the plugin described an invalid screen: root.children[1].children[0] has the unknown type \"tabel\""
        );
    }

    #[test]
    fn every_kind_of_mistake_is_named() {
        let cases = [
            (json!(null), "root is null, not a node"),
            (json!([]), "root is an array, not a node"),
            (json!("text"), "root is a string, not a node"),
            (json!(1), "root is a number, not a node"),
            (json!(true), "root is a boolean, not a node"),
            (json!({ "text": "a" }), "root is a node without type"),
            (json!({ "type": 1 }), "root has type a number, not a string"),
            (
                json!({ "type": "text" }),
                "root is a text node without text",
            ),
            (
                json!({ "type": "text", "text": ["a"] }),
                "root has text an array, not a string",
            ),
            (
                json!({ "type": "row" }),
                "root is a row node without children",
            ),
            (
                json!({ "type": "col" }),
                "root is a col node without children",
            ),
            (
                json!({ "type": "box" }),
                "root is a box node without children",
            ),
            (
                json!({ "type": "box", "children": {} }),
                "root has children an object, not an array",
            ),
            (
                json!({ "type": "box", "title": 1, "children": [] }),
                "root has title a number, not a string",
            ),
            (
                json!({ "type": "text", "text": "", "bold": "yes" }),
                "root has bold a string, not a boolean",
            ),
            (
                json!({ "type": "text", "text": "", "grow": 1 }),
                "root has grow a number, not a boolean",
            ),
            (
                json!({ "type": "text", "text": "", "variable": 1 }),
                "root has variable a number, not a string",
            ),
            (
                json!({ "type": "text", "text": "", "fg": "green" }),
                "root has fg \"green\", not a colour written #rrggbb",
            ),
            (
                json!({ "type": "text", "text": "", "bg": null }),
                "root has bg null, not a string",
            ),
            (
                json!({ "type": "image", "svg": "<svg/>", "height": 1.5 }),
                "root has height 1.5, not a whole number of cells, zero or more",
            ),
            (
                json!({ "type": "image", "svg": "<svg/>", "width": -1 }),
                "root has width -1, not a whole number of cells, zero or more",
            ),
            (
                json!({ "type": "image", "src": "a.png", "width": "2" }),
                "root has width \"2\", not a whole number of cells, zero or more",
            ),
            (
                json!({ "type": "image", "width": 1, "height": 1 }),
                "root is an image node without svg or src",
            ),
            (
                json!({ "type": "image", "src": 1, "width": 1, "height": 1 }),
                "root has src a number, not a string",
            ),
            (
                json!({ "type": "grid" }),
                "root has an invalid grid: grid has no rows",
            ),
            (
                json!({ "type": "x".repeat(50) }),
                "root has the unknown type \"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx…\"",
            ),
        ];
        for (description, reason) in cases {
            assert_eq!(
                invalid(&description),
                format!("the plugin described an invalid screen: {reason}"),
                "{description}"
            );
        }
    }

    #[test]
    fn every_kind_of_drawing_mistake_is_named() {
        let cases = [
            (
                json!({ "type": "layer" }),
                "root is a layer node without children",
            ),
            (
                json!({ "type": "rule", "vertical": "yes" }),
                "root has vertical a string, not a boolean",
            ),
            (
                json!({ "type": "text", "text": "", "round": 1 }),
                "root has round a number, not a boolean",
            ),
            (
                json!({ "type": "text", "text": "", "outline": 1 }),
                "root has outline a number, not a boolean or a colour",
            ),
            (
                json!({ "type": "text", "text": "", "outline": null }),
                "root has outline null, not a boolean or a colour",
            ),
            (
                json!({ "type": "box", "children": [], "outline": "#12345" }),
                "root has outline \"#12345\", not a colour written #rrggbb",
            ),
            (
                json!({ "type": "row", "children": [], "pad": -1 }),
                "root has pad -1, not a whole number of cells, zero or more",
            ),
            (
                json!({ "type": "col", "children": [], "padX": 1.5 }),
                "root has padX 1.5, not a whole number of cells, zero or more",
            ),
            (
                json!({ "type": "layer", "children": [], "padY": "1" }),
                "root has padY \"1\", not a whole number of cells, zero or more",
            ),
            (
                json!({ "type": "row", "children": [{ "type": "text", "text": "", "click": "" }] }),
                "root.children[0] has an empty click, not a non-empty string",
            ),
            (
                json!({ "type": "text", "text": "", "hover": 3 }),
                "root has hover a number, not a non-empty string",
            ),
            (
                json!({ "type": "rule", "click": true }),
                "root has click a boolean, not a non-empty string",
            ),
            (
                json!({ "type": "layer", "children": [], "hover": "" }),
                "root has an empty hover, not a non-empty string",
            ),
            (
                json!({ "type": "row", "children": [{ "type": "text", "text": "", "wheel": "" }] }),
                "root.children[0] has an empty wheel, not a non-empty string",
            ),
            (
                json!({ "type": "col", "children": [], "wheel": 3 }),
                "root has wheel a number, not a non-empty string",
            ),
            (
                json!({ "type": "text", "text": "", "highlight": 1 }),
                "root has highlight a number, not a boolean",
            ),
            (
                json!({ "type": "image", "svg": "<svg/>", "highlight": 1 }),
                "root has highlight a number, not a boolean",
            ),
        ];
        for (description, reason) in cases {
            assert_eq!(
                invalid(&description),
                format!("the plugin described an invalid screen: {reason}"),
                "{description}"
            );
        }
    }

    #[test]
    fn a_grid_node_keeps_its_sizing_and_is_neither_styled_nor_interactive() {
        let node = valid(&json!({ "type": "grid", "rows": [["a"]], "grow": true }));
        assert_eq!(node.style, Style::default());
        assert!(node.sizing.grow);
        assert!(matches!(node.content, Content::Grid(_)));
    }

    #[test]
    fn interactive_nodes_carry_their_id_focus_and_members() {
        let description = validate(
            &json!({
                "type": "row",
                "children": [
                    { "type": "probe", "id": "a", "fg": "#000000" },
                    { "type": "probe", "id": "b", "focus": true, "width": 2 },
                ],
            }),
            &["probe"],
        )
        .expect("the description is valid");
        let Description { root, focused } = description;
        let focused = focused.expect("one node is focused");
        assert_eq!(focused.id, "b");
        assert_eq!(focused.kind, "probe");
        assert_eq!(focused.path, "root.children[1]");
        assert_eq!(focused.members.get("width"), Some(&json!(2)));
        let first = Node {
            style: Style {
                fg: Color::parse("#000000"),
                ..Style::default()
            },
            sizing: Sizing::default(),
            content: Content::Interactive(Interactive {
                kind: String::from("probe"),
                id: String::from("a"),
                focus: false,
                path: String::from("root.children[0]"),
                members: json!({ "type": "probe", "id": "a", "fg": "#000000" })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            }),
        };
        assert_eq!(
            root.content,
            Content::Row {
                gap: 0,
                children: vec![
                    first,
                    Node {
                        style: Style::default(),
                        sizing: Sizing {
                            width: Some(2),
                            ..Sizing::default()
                        },
                        content: Content::Interactive(focused.clone()),
                    }
                ],
            }
        );
        assert_eq!(
            validate(&json!({ "type": "probe", "id": "a" }), &["probe"]).map(|d| d.focused),
            Ok(None)
        );
    }

    #[test]
    fn an_interactive_node_without_an_id_a_shared_id_or_a_second_focus_is_invalid() {
        let cases = [
            (
                json!({ "type": "probe" }),
                "root is a probe node without an id: an interactive node needs a non-empty string id",
            ),
            (
                json!({ "type": "probe", "id": "" }),
                "root is a probe node without an id: an interactive node needs a non-empty string id",
            ),
            (
                json!({ "type": "probe", "id": 1 }),
                "root has id a number, not a string",
            ),
            (
                json!({ "type": "probe", "id": "a", "focus": 1 }),
                "root has focus a number, not a boolean",
            ),
            (
                json!({ "type": "probe", "id": "a", "fg": "red" }),
                "root has fg \"red\", not a colour written #rrggbb",
            ),
            (
                json!({ "type": "col", "children": [
                    { "type": "probe", "id": "a" },
                    { "type": "probe", "id": "a" },
                ] }),
                "root.children[1] has the id \"a\", which root.children[0] already has",
            ),
            (
                json!({ "type": "col", "children": [
                    { "type": "probe", "id": "a", "focus": true },
                    { "type": "probe", "id": "b", "focus": true },
                ] }),
                "root.children[1] is focused, and so is root.children[0]: at most one node is focused",
            ),
        ];
        for (description, reason) in cases {
            assert_eq!(
                invalid(&description),
                format!("the plugin described an invalid screen: {reason}"),
                "{description}"
            );
        }
        assert_eq!(
            validate(&json!({ "type": "probe", "id": "a" }), &[]).err(),
            Some(Invalid {
                path: String::from("root"),
                reason: String::from("has the unknown type \"probe\""),
            })
        );
    }

    fn linked(href: &str, focus: bool) -> Style {
        Style {
            href: Some(href.to_owned()),
            focus,
            ..Style::default()
        }
    }

    #[test]
    fn a_link_is_read_on_every_styled_node_and_on_an_image_as_its_serialisation() {
        let styles: Vec<Style> = [
            json!({ "type": "text", "text": "a", "href": "HTTPS://Example.COM/a b" }),
            json!({ "type": "row", "children": [], "href": "http://example.org", "click": "r" }),
            json!({ "type": "col", "children": [], "href": "mailto:someone@example.com" }),
            json!({ "type": "box", "children": [], "href": "https://example.com/box" }),
            json!({ "type": "layer", "children": [], "href": "https://example.com/layer", "focus": true }),
            json!({ "type": "rule", "href": "https://example.com/rule" }),
            json!({ "type": "spinner", "href": "https://example.com/spin", "focus": false }),
            json!({ "type": "image", "src": "a.png", "width": 2, "height": 1, "href": "https://example.com/big.png", "focus": true, "click": "c", "bg": "#000000" }),
        ]
        .iter()
        .map(|node| valid(node).style)
        .collect();
        assert_eq!(
            styles,
            [
                linked("https://example.com/a%20b", false),
                Style {
                    click: Some(String::from("r")),
                    ..linked("http://example.org/", false)
                },
                linked("mailto:someone@example.com", false),
                linked("https://example.com/box", false),
                linked("https://example.com/layer", true),
                linked("https://example.com/rule", false),
                linked("https://example.com/spin", false),
                linked("https://example.com/big.png", true),
            ]
        );
    }

    #[test]
    fn an_href_on_an_interactive_or_a_grid_node_is_ignored() {
        let description = validate(
            &json!({ "type": "col", "children": [
                { "type": "probe", "id": "a", "focus": true, "href": "javascript:alert(1)" },
                { "type": "grid", "rows": [["a"]], "href": 3, "focus": "yes" },
            ] }),
            &["probe"],
        )
        .expect("the description is valid");
        assert_eq!(
            description.focused.map(|focused| focused.id),
            Some(String::from("a"))
        );
        assert!(matches!(
            &description.root.content,
            Content::Col { children, .. }
                if children.len() == 2 && children.iter().all(|child| child.style == Style::default())
        ));
    }

    #[test]
    fn an_address_tx_does_not_open_or_a_focus_without_a_link_is_invalid() {
        let long = format!("https://example.com/{}", "a".repeat(2049 - 20));
        let cases = [
            (
                json!({ "type": "text", "text": "", "href": "javascript:alert(1)" }),
                String::from(
                    "root has href \"javascript:alert(1)\", which is not an address tx opens: its scheme javascript is not http, https or mailto",
                ),
            ),
            (
                json!({ "type": "col", "children": [{ "type": "text", "text": "", "href": "file:///etc/passwd" }] }),
                String::from(
                    "root.children[0] has href \"file:///etc/passwd\", which is not an address tx opens: its scheme file is not http, https or mailto",
                ),
            ),
            (
                json!({ "type": "text", "text": "", "href": "https://user:secret@example.com/" }),
                String::from(
                    "root has href \"https://user:secret@example.com/\", which is not an address tx opens: it carries a username or a password",
                ),
            ),
            (
                json!({ "type": "text", "text": "", "href": long }),
                String::from(
                    "root has href \"https://example.com/aaaaaaaaaaaaaaaaaaaa…\", which is not an address tx opens: it is 2049 characters long, more than the 2048 an address may have",
                ),
            ),
            (
                json!({ "type": "image", "svg": "<svg/>", "width": 1, "height": 1, "href": "/full.png" }),
                String::from(
                    "root has href \"/full.png\", which is not an address tx opens: it is not an address",
                ),
            ),
            (
                json!({ "type": "text", "text": "", "href": 3 }),
                String::from("root has href a number, not a string"),
            ),
            (
                json!({ "type": "text", "text": "", "href": "https://example.com/", "focus": "yes" }),
                String::from("root has focus a string, not a boolean"),
            ),
            (
                json!({ "type": "text", "text": "", "focus": true }),
                String::from(
                    "root is focused without an href: only a link takes focus on a node of this type",
                ),
            ),
            (
                json!({ "type": "image", "svg": "<svg/>", "width": 1, "height": 1, "focus": true }),
                String::from(
                    "root is focused without an href: only a link takes focus on a node of this type",
                ),
            ),
            (
                json!({ "type": "col", "children": [
                    { "type": "text", "text": "", "href": "https://example.com/a", "focus": true },
                    { "type": "image", "svg": "<svg/>", "width": 1, "height": 1, "href": "https://example.com/b", "focus": true },
                ] }),
                String::from(
                    "root.children[1] is focused, and so is root.children[0]: at most one node is focused",
                ),
            ),
            (
                json!({ "type": "col", "children": [
                    { "type": "probe", "id": "a", "focus": true },
                    { "type": "text", "text": "", "href": "https://example.com/a", "focus": true },
                ] }),
                String::from(
                    "root.children[1] is focused, and so is root.children[0]: at most one node is focused",
                ),
            ),
            (
                json!({ "type": "row", "href": "https://example.com/a", "focus": true, "children": [
                    { "type": "probe", "id": "a", "focus": true },
                ] }),
                String::from(
                    "root is focused, and so is root.children[0]: at most one node is focused",
                ),
            ),
        ];
        for (description, reason) in cases {
            assert_eq!(
                invalid(&description),
                format!("the plugin described an invalid screen: {reason}"),
                "{description}"
            );
        }
    }

    #[test]
    fn host_built_nodes_start_unstyled() {
        assert_eq!(
            Node::col(vec![text("a")]),
            Node::new(Content::Col {
                gap: 0,
                children: vec![text("a")]
            })
        );
    }
}
