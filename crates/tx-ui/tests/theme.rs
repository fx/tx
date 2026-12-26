use tx_ui::{Appearance, Color, Highlight, Highlights, Hue, Ink, Style, Theme, Tone, Variable};

const THEME: Theme = Theme::DEFAULT;

const STATES: [Variable; 3] = [Variable::Positive, Variable::Caution, Variable::Danger];

fn grey(color: Color) -> bool {
    color.red == color.green && color.green == color.blue
}

const NORMAL: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

const PROTANOPIA: Matrix = [
    [0.152_286, 1.052_583, -0.204_868],
    [0.114_503, 0.786_281, 0.099_216],
    [-0.003_882, -0.048_116, 1.051_998],
];

const DEUTERANOPIA: Matrix = [
    [0.367_322, 0.860_646, -0.227_968],
    [0.280_085, 0.672_501, 0.047_413],
    [-0.011_820, 0.042_940, 0.968_881],
];

const TRITANOPIA: Matrix = [
    [1.255_528, -0.076_749, -0.178_779],
    [-0.078_411, 0.930_809, 0.147_602],
    [0.004_733, 0.691_367, 0.303_900],
];

const LINEAR_TO_XYZ: Matrix = [
    [0.412_456, 0.357_576, 0.180_438],
    [0.212_673, 0.715_152, 0.072_175],
    [0.019_334, 0.119_192, 0.950_304],
];

const D65: [f64; 3] = [0.950_47, 1.0, 1.088_83];

type Matrix = [[f64; 3]; 3];

fn applied(matrix: Matrix, vector: [f64; 3]) -> [f64; 3] {
    matrix.map(|row| row.iter().zip(vector).map(|(a, b)| a * b).sum())
}

fn linear(color: Color) -> [f64; 3] {
    [color.red, color.green, color.blue].map(|channel| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    })
}

fn luminance(color: Color) -> f64 {
    let [red, green, blue] = linear(color);
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn lab(color: Color, vision: Matrix) -> [f64; 3] {
    let seen = applied(vision, linear(color)).map(|channel| channel.clamp(0.0, 1.0));
    let [x, y, z] = applied(LINEAR_TO_XYZ, seen);
    let [white_x, white_y, white_z] = D65;
    let [x, y, z] = [x / white_x, y / white_y, z / white_z].map(|value| {
        if value > 216.0 / 24_389.0 {
            value.cbrt()
        } else {
            (value * 24_389.0 / 27.0 + 16.0) / 116.0
        }
    });
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

fn distance(first: Color, second: Color, vision: Matrix) -> f64 {
    lab(first, vision)
        .iter()
        .zip(lab(second, vision))
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn beneath(highlight: Highlight, color: Color) -> Color {
    let [red, green, blue, alpha] = highlight.rgba().to_be_bytes().map(u16::from);
    let blend = |over: u16, under: u8| {
        let mixed = over * alpha + u16::from(under) * (255 - alpha);
        u8::try_from((mixed + 127) / 255).expect("a blend of two channels is a channel")
    };
    Color::new(
        blend(red, color.red),
        blend(green, color.green),
        blend(blue, color.blue),
    )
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
fn the_default_theme_is_greyscale_but_for_state() {
    let dim = Appearance {
        dim: true,
        ..Appearance::default()
    };
    let plain = Appearance::default();
    let hued = |hue| Appearance {
        hue: Some(hue),
        ..plain
    };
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
        (Variable::Positive, hued(Hue::Green)),
        (Variable::Caution, hued(Hue::Yellow)),
        (Variable::Danger, hued(Hue::Red)),
    ];
    for (variable, appearance) in expected {
        assert_eq!(
            THEME.variables.get(variable),
            appearance,
            "{}",
            variable.name()
        );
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
fn only_state_carries_a_hue() {
    let canvas = [THEME.background, THEME.foreground, THEME.dim];
    for variable in Variable::ALL {
        let ink = THEME.paint(variable, None);
        assert_eq!(
            canvas.contains(&ink.fg),
            !STATES.contains(&variable),
            "{}",
            variable.name()
        );
        assert!(
            ink.bg.is_none_or(|bg| canvas.contains(&bg)),
            "{}",
            variable.name()
        );
    }
}

#[test]
fn state_stays_legible_on_the_background_and_through_the_highlights() {
    let Highlights { hover, selection } = THEME.highlights;
    for variable in STATES {
        let colour = THEME.paint(variable, None).fg;
        let through = |highlight| {
            contrast(
                beneath(highlight, colour),
                beneath(highlight, THEME.background),
            )
        };
        assert!(
            contrast(colour, THEME.background) >= 4.5,
            "{}",
            variable.name()
        );
        assert!(through(hover) >= 4.5, "{}", variable.name());
        assert!(through(selection) >= 3.0, "{}", variable.name());
    }
}

#[test]
fn state_stays_apart_from_each_other_and_from_text_in_every_vision() {
    let states = STATES.map(|variable| THEME.paint(variable, None).fg);
    let Highlights { hover, selection } = THEME.highlights;
    for (vision, matrix) in [
        ("normal vision", NORMAL),
        ("protanopia", PROTANOPIA),
        ("deuteranopia", DEUTERANOPIA),
        ("tritanopia", TRITANOPIA),
    ] {
        for (index, state) in states.iter().enumerate() {
            for other in states
                .iter()
                .skip(index + 1)
                .chain([&THEME.foreground, &THEME.dim])
            {
                let apart = distance(*state, *other, matrix);
                assert!(
                    apart >= 20.0,
                    "{state:?} and {other:?} are {apart:.1} apart in {vision}"
                );
            }
            for other in states.iter().skip(index + 1) {
                for highlight in [hover, selection] {
                    let apart = distance(
                        beneath(highlight, *state),
                        beneath(highlight, *other),
                        matrix,
                    );
                    assert!(
                        apart >= 20.0,
                        "{state:?} and {other:?} are {apart:.1} apart in {vision} through {highlight:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn text_on_the_cursor_bar_stays_legible_through_the_highlights() {
    let Highlights { hover, selection } = THEME.highlights;
    assert!(contrast(THEME.background, THEME.foreground) >= 4.5);
    for highlight in [hover, selection] {
        let through = contrast(
            beneath(highlight, THEME.background),
            beneath(highlight, THEME.foreground),
        );
        assert!(through >= 4.5);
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
fn every_variable_is_legible_on_the_cursor_bar() {
    let bar = THEME.paint(Variable::Cursor, None).bg;
    let other = Color::parse("#202020");
    for variable in Variable::ALL {
        let ink = THEME.paint(variable, bar);
        let name = variable.name();
        assert_eq!(ink.fg, THEME.background, "{name}");
        assert!(
            ink.bg.is_some_and(|bg| contrast(ink.fg, bg) >= 4.5),
            "{name}"
        );
        assert_eq!(ink.bold, variable == Variable::Strong, "{name}");
        if !THEME.inverts(variable) {
            let elsewhere = Ink {
                bg: other,
                ..THEME.paint(variable, None)
            };
            assert_eq!(THEME.paint(variable, other), elsewhere, "{name}");
        }
    }
}

#[test]
fn only_the_colour_of_an_inverted_cursor_is_the_bar() {
    let mut theme = THEME;
    theme.variables.strong = Appearance {
        hue: Some(Hue::Yellow),
        inverse: true,
        ..Appearance::default()
    };
    let bar = theme.paint(Variable::Cursor, None).bg;
    assert_eq!(
        theme.paint(Variable::Strong, bar),
        Ink {
            fg: theme.foreground,
            bg: Some(theme.hues.yellow),
            bold: false,
        }
    );
    theme.variables.cursor.inverse = false;
    assert_eq!(theme.paint(Variable::Danger, bar).fg, theme.hues.red);
    assert_eq!(theme.paint(Variable::Muted, bar).fg, theme.dim);
}

#[test]
fn resolution_takes_the_variable_then_the_explicit_members() {
    let ink = Ink {
        fg: Color::parse("#010101").unwrap_or(THEME.foreground),
        bg: Color::parse("#020202"),
        bold: true,
    };
    let inherited = Tone { ink, colour: None };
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
