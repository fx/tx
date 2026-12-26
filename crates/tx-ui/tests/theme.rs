use tx_ui::{Appearance, Color, Hue, Ink, Style, Theme, Tone, Variable};

const THEME: Theme = Theme::DEFAULT;

fn grey(color: Color) -> bool {
    color.red == color.green && color.green == color.blue
}

fn luminance(color: Color) -> f64 {
    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.red) + 0.7152 * linear(color.green) + 0.0722 * linear(color.blue)
}

fn contrast(first: Color, second: Color) -> f64 {
    let (light, dark) = {
        let (a, b) = (luminance(first), luminance(second));
        if a > b { (a, b) } else { (b, a) }
    };
    (light + 0.05) / (dark + 0.05)
}

#[test]
fn a_grey_carries_one_level_in_every_channel() {
    assert_eq!(Color::grey(0x12), Color::new(0x12, 0x12, 0x12));
    assert_eq!(Color::parse("#e06c75"), Some(Color::new(0xe0, 0x6c, 0x75)));
    assert!(grey(Color::grey(0x8a)));
    assert!(!grey(Color::new(0x8a, 0x8a, 0x8b)));
}

#[test]
fn the_variable_set_is_the_one_the_spec_names() {
    let names: Vec<&str> = Variable::ALL.into_iter().map(Variable::name).collect();
    assert_eq!(
        names,
        [
            "chrome", "content", "cursor", "marker", "muted", "strong", "positive", "caution",
            "danger",
        ]
    );
    for variable in Variable::ALL {
        assert_eq!(Variable::named(variable.name()), Some(variable));
    }
    assert_eq!(Variable::named("sparkle"), None);
    assert_eq!(Variable::named("Chrome"), None);
    assert_eq!(Variable::named(""), None);
}

#[test]
fn a_style_naming_a_variable_carries_its_name() {
    assert_eq!(
        Style::from(Variable::Strong),
        Style {
            variable: Some(String::from("strong")),
            ..Style::default()
        }
    );
}

#[test]
fn the_default_theme_is_the_greyscale_presentation() {
    let dim = Appearance {
        dim: true,
        ..Appearance::default()
    };
    let plain = Appearance::default();
    let expected = [
        (Variable::Chrome, dim),
        (Variable::Content, plain),
        (
            Variable::Cursor,
            Appearance {
                inverse: true,
                ..plain
            },
        ),
        (Variable::Marker, dim),
        (Variable::Muted, dim),
        (
            Variable::Strong,
            Appearance {
                bold: true,
                ..plain
            },
        ),
        (Variable::Positive, plain),
        (Variable::Caution, plain),
        (Variable::Danger, plain),
    ];
    for (variable, appearance) in expected {
        assert_eq!(
            THEME.variables.get(variable),
            appearance,
            "{}",
            variable.name()
        );
        assert_eq!(appearance.hue, None);
    }
}

#[test]
fn the_default_canvas_is_greyscale_and_dimmed_text_stays_legible() {
    assert!(grey(THEME.background));
    assert!(grey(THEME.foreground));
    assert!(grey(THEME.dim));
    assert!(luminance(THEME.background) < luminance(THEME.dim));
    assert!(luminance(THEME.dim) < luminance(THEME.foreground));
    assert!(contrast(THEME.dim, THEME.background) >= 4.5);
    assert!(contrast(THEME.foreground, THEME.background) >= 7.0);
}

#[test]
fn the_default_theme_gives_every_hue_its_own_colour() {
    let hues = THEME.hues;
    let expected = [
        (Hue::Black, hues.black),
        (Hue::Red, hues.red),
        (Hue::Green, hues.green),
        (Hue::Yellow, hues.yellow),
        (Hue::Blue, hues.blue),
        (Hue::Magenta, hues.magenta),
        (Hue::Cyan, hues.cyan),
        (Hue::White, hues.white),
        (Hue::Gray, hues.gray),
    ];
    assert_eq!(expected.map(|(hue, _)| hue), Hue::ALL);
    for (hue, color) in expected {
        assert_eq!(hues.get(hue), color);
    }
    for (index, (_, color)) in expected.iter().enumerate() {
        assert!(
            expected
                .iter()
                .skip(index + 1)
                .all(|(_, other)| other != color)
        );
        assert_ne!(*color, THEME.background);
    }
}

#[test]
fn nothing_shipped_carries_a_hue() {
    let canvas = [THEME.background, THEME.foreground, THEME.dim];
    for variable in Variable::ALL {
        let ink = THEME.paint(variable, None);
        assert!(canvas.contains(&ink.fg), "{}", variable.name());
        assert!(
            ink.bg.is_none_or(|bg| canvas.contains(&bg)),
            "{}",
            variable.name()
        );
    }
}

#[test]
fn an_appearance_is_drawn_from_the_canvas() {
    assert_eq!(
        THEME.paint(Variable::Content, None),
        Ink {
            fg: THEME.foreground,
            bg: None,
            bold: false,
        }
    );
    assert_eq!(THEME.paint(Variable::Chrome, None).fg, THEME.dim);
    assert!(THEME.paint(Variable::Strong, None).bold);
    assert_eq!(
        THEME.paint(Variable::Cursor, None),
        Ink {
            fg: THEME.background,
            bg: Some(THEME.foreground),
            bold: false,
        }
    );
    let beneath = Color::parse("#202020");
    assert_eq!(
        THEME.paint(Variable::Cursor, beneath),
        Ink {
            fg: beneath.unwrap_or(THEME.background),
            bg: Some(THEME.foreground),
            bold: false,
        }
    );
    assert_eq!(THEME.paint(Variable::Muted, beneath).bg, beneath);
}

#[test]
fn a_hue_is_drawn_in_the_colour_the_theme_gives_it() {
    let mut theme = THEME;
    theme.variables.danger = Appearance {
        hue: Some(Hue::Red),
        bold: true,
        ..Appearance::default()
    };
    theme.variables.caution = Appearance {
        hue: Some(Hue::Yellow),
        dim: true,
        ..Appearance::default()
    };
    theme.variables.cursor = Appearance {
        hue: Some(Hue::Blue),
        inverse: true,
        ..Appearance::default()
    };
    assert_eq!(
        theme.paint(Variable::Danger, None),
        Ink {
            fg: theme.hues.red,
            bg: None,
            bold: true,
        }
    );
    assert_eq!(theme.paint(Variable::Caution, None).fg, theme.hues.yellow);
    assert_eq!(
        theme.paint(Variable::Cursor, None),
        Ink {
            fg: theme.background,
            bg: Some(theme.hues.blue),
            bold: false,
        }
    );
}

#[test]
fn only_a_hue_takes_the_background_colour_on_the_cursor_bar() {
    let mut theme = THEME;
    theme.variables.danger.hue = Some(Hue::Red);
    theme.variables.caution = Appearance {
        hue: Some(Hue::Yellow),
        inverse: true,
        ..Appearance::default()
    };
    let bar = theme.paint(Variable::Cursor, None).bg;
    let drawn = |variable, beneath| theme.paint(variable, beneath).fg;
    assert_eq!(drawn(Variable::Danger, bar), theme.background);
    assert_eq!(
        drawn(Variable::Danger, Color::parse("#202020")),
        theme.hues.red
    );
    assert_eq!(drawn(Variable::Muted, bar), theme.dim);
    assert_eq!(drawn(Variable::Content, bar), theme.foreground);
    assert_eq!(
        theme.paint(Variable::Caution, bar),
        Ink {
            fg: theme.foreground,
            bg: Some(theme.hues.yellow),
            bold: false,
        }
    );
    theme.variables.cursor.inverse = false;
    assert_eq!(theme.paint(Variable::Danger, bar).fg, theme.hues.red);
}

#[test]
fn resolution_takes_the_variable_then_the_explicit_members() {
    let ink = Ink {
        fg: Color::parse("#010101").unwrap_or(THEME.foreground),
        bg: Color::parse("#020202"),
        bold: true,
    };
    let inherited = Tone { ink, hue: None };
    assert_eq!(THEME.resolve(inherited, &Style::default()), inherited);
    let unknown = Style {
        variable: Some(String::from("sparkle")),
        ..Style::default()
    };
    assert_eq!(
        THEME.resolve(inherited, &unknown),
        THEME.tone(Variable::Content, ink.bg)
    );
    let explicit = Style {
        variable: Some(String::from("chrome")),
        fg: Color::parse("#030303"),
        bg: Color::parse("#040404"),
        bold: Some(true),
        ..Style::default()
    };
    assert_eq!(
        THEME.resolve(inherited, &explicit).ink,
        Ink {
            fg: Color::parse("#030303").unwrap_or(THEME.foreground),
            bg: Color::parse("#040404"),
            bold: true,
        }
    );
}
