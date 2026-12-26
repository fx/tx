use crate::{Color, Style};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hue {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    Gray,
}

impl Hue {
    pub const ALL: [Self; 9] = [
        Self::Black,
        Self::Red,
        Self::Green,
        Self::Yellow,
        Self::Blue,
        Self::Magenta,
        Self::Cyan,
        Self::White,
        Self::Gray,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Variable {
    Chrome,
    Content,
    Cursor,
    Marker,
    Muted,
    Strong,
    Positive,
    Caution,
    Danger,
}

impl Variable {
    pub const ALL: [Self; 9] = [
        Self::Chrome,
        Self::Content,
        Self::Cursor,
        Self::Marker,
        Self::Muted,
        Self::Strong,
        Self::Positive,
        Self::Caution,
        Self::Danger,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Content => "content",
            Self::Cursor => "cursor",
            Self::Marker => "marker",
            Self::Muted => "muted",
            Self::Strong => "strong",
            Self::Positive => "positive",
            Self::Caution => "caution",
            Self::Danger => "danger",
        }
    }

    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|variable| variable.name() == name)
    }
}

impl From<Variable> for Style {
    fn from(variable: Variable) -> Self {
        Self {
            variable: Some(variable.name().to_owned()),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub dim: bool,
    pub bold: bool,
    pub inverse: bool,
    pub hue: Option<Hue>,
}

impl Appearance {
    const PLAIN: Self = Self {
        dim: false,
        bold: false,
        inverse: false,
        hue: None,
    };
    const DIM: Self = Self {
        dim: true,
        ..Self::PLAIN
    };
    const BOLD: Self = Self {
        bold: true,
        ..Self::PLAIN
    };
    const INVERSE: Self = Self {
        inverse: true,
        ..Self::PLAIN
    };
    const RED: Self = Self {
        hue: Some(Hue::Red),
        ..Self::PLAIN
    };
    const GREEN: Self = Self {
        hue: Some(Hue::Green),
        ..Self::PLAIN
    };
    const YELLOW: Self = Self {
        hue: Some(Hue::Yellow),
        ..Self::PLAIN
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hues {
    pub black: Color,
    pub red: Color,
    pub green: Color,
    pub yellow: Color,
    pub blue: Color,
    pub magenta: Color,
    pub cyan: Color,
    pub white: Color,
    pub gray: Color,
}

impl Hues {
    #[must_use]
    pub fn get(&self, hue: Hue) -> Color {
        match hue {
            Hue::Black => self.black,
            Hue::Red => self.red,
            Hue::Green => self.green,
            Hue::Yellow => self.yellow,
            Hue::Blue => self.blue,
            Hue::Magenta => self.magenta,
            Hue::Cyan => self.cyan,
            Hue::White => self.white,
            Hue::Gray => self.gray,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variables {
    pub chrome: Appearance,
    pub content: Appearance,
    pub cursor: Appearance,
    pub marker: Appearance,
    pub muted: Appearance,
    pub strong: Appearance,
    pub positive: Appearance,
    pub caution: Appearance,
    pub danger: Appearance,
}

impl Variables {
    #[must_use]
    pub fn get(&self, variable: Variable) -> Appearance {
        match variable {
            Variable::Chrome => self.chrome,
            Variable::Content => self.content,
            Variable::Cursor => self.cursor,
            Variable::Marker => self.marker,
            Variable::Muted => self.muted,
            Variable::Strong => self.strong,
            Variable::Positive => self.positive,
            Variable::Caution => self.caution,
            Variable::Danger => self.danger,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ink {
    pub fg: Color,
    pub bg: Option<Color>,
    pub bold: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tone {
    pub ink: Ink,
    pub appearance: Option<Appearance>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub colour: Color,
    pub percent: u8,
}

impl Highlight {
    #[must_use]
    pub fn rgba(self) -> u32 {
        let alpha = (u32::from(self.percent.min(100)) * 255 + 50) / 100;
        self.colour.rgb() << 8 | alpha
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Highlights {
    pub hover: Highlight,
    pub selection: Highlight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub background: Color,
    pub foreground: Color,
    pub dim: Color,
    pub hues: Hues,
    pub variables: Variables,
    pub highlights: Highlights,
}

fn luminance(colour: Color) -> f64 {
    let linear = |channel: u8| {
        let level = f64::from(channel) / 255.0;
        if level <= 0.040_45 {
            level / 12.92
        } else {
            ((level + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(colour.red) + 0.7152 * linear(colour.green) + 0.0722 * linear(colour.blue)
}

fn contrast(first: Color, second: Color) -> f64 {
    let (first, second) = (luminance(first), luminance(second));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

impl Theme {
    pub const DEFAULT: Self = Self {
        background: Color::grey(0x12),
        foreground: Color::grey(0xd4),
        dim: Color::grey(0x8a),
        hues: Hues {
            black: Color::grey(0x3a),
            red: Color::new(0xfb, 0x5c, 0x3d),
            green: Color::new(0x6e, 0xd8, 0x92),
            yellow: Color::new(0xf7, 0xd7, 0x10),
            blue: Color::new(0x61, 0xaf, 0xef),
            magenta: Color::new(0xc6, 0x78, 0xdd),
            cyan: Color::new(0x56, 0xb6, 0xc2),
            white: Color::grey(0xf0),
            gray: Color::grey(0x9e),
        },
        variables: Variables {
            chrome: Appearance::DIM,
            content: Appearance::PLAIN,
            cursor: Appearance::INVERSE,
            marker: Appearance::DIM,
            muted: Appearance::DIM,
            strong: Appearance::BOLD,
            positive: Appearance::GREEN,
            caution: Appearance::YELLOW,
            danger: Appearance::RED,
        },
        highlights: Highlights {
            hover: Highlight {
                colour: Color::grey(0x8a),
                percent: 15,
            },
            selection: Highlight {
                colour: Color::grey(0x8a),
                percent: 30,
            },
        },
    };

    #[must_use]
    pub fn paint(&self, variable: Variable, beneath: Option<Color>) -> Ink {
        self.tone(variable, beneath).ink
    }

    fn colour(&self, appearance: Appearance) -> Color {
        match appearance.hue {
            Some(hue) => self.hues.get(hue),
            None if appearance.dim => self.dim,
            None => self.foreground,
        }
    }

    fn bar(&self) -> Option<Color> {
        let cursor = self.variables.cursor;
        cursor.inverse.then(|| self.colour(cursor))
    }

    fn legible(&self, appearance: Appearance, bg: Option<Color>) -> Color {
        let own = self.colour(appearance);
        let on = bg.unwrap_or(self.background);
        if self.bar() == Some(on)
            || appearance.inverse && contrast(self.background, on) >= contrast(own, on)
        {
            self.background
        } else {
            own
        }
    }

    #[must_use]
    pub fn tone(&self, variable: Variable, beneath: Option<Color>) -> Tone {
        let appearance = self.variables.get(variable);
        let bg = if appearance.inverse {
            Some(self.colour(appearance))
        } else {
            beneath
        };
        Tone {
            ink: Ink {
                fg: self.legible(appearance, bg),
                bg,
                bold: appearance.bold,
            },
            appearance: Some(appearance),
        }
    }

    #[must_use]
    pub fn active(&self, variable: Variable, beneath: Option<Color>) -> Ink {
        let ink = self.paint(variable, beneath);
        match self.bar() {
            Some(bar) if self.inverts(variable) && beneath == Some(bar) && ink.bg == Some(bar) => {
                Ink {
                    fg: bar,
                    bg: Some(self.background),
                    ..ink
                }
            }
            _ => ink,
        }
    }

    #[must_use]
    pub fn canvas(&self) -> Ink {
        self.paint(Variable::Content, None)
    }

    #[must_use]
    pub fn inverts(&self, variable: Variable) -> bool {
        self.variables.get(variable).inverse
    }

    #[must_use]
    pub fn backs(&self, style: &Style) -> bool {
        style.bg.is_some() || styled(style).is_some_and(|variable| self.inverts(variable))
    }

    #[must_use]
    pub fn resolve(&self, inherited: Tone, style: &Style) -> Tone {
        let base =
            styled(style).map_or(inherited, |variable| self.tone(variable, inherited.ink.bg));
        let bg = style.bg.or(base.ink.bg);
        let appearance = base.appearance.filter(|_| style.fg.is_none());
        let drawn = appearance.map_or(base.ink.fg, |appearance| self.legible(appearance, bg));
        Tone {
            ink: Ink {
                fg: style.fg.unwrap_or(drawn),
                bg,
                bold: style.bold.unwrap_or(base.ink.bold),
            },
            appearance,
        }
    }
}

fn styled(style: &Style) -> Option<Variable> {
    style
        .variable
        .as_deref()
        .map(|name| Variable::named(name).unwrap_or(Variable::Content))
}
