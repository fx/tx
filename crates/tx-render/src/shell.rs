use std::{
    borrow::Cow,
    panic::{self, AssertUnwindSafe},
    process::ExitCode,
};

use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, KeyDownEvent, Pixels, SharedString,
    TitlebarOptions, Window, WindowBounds, WindowOptions, WindowingModes, div, font, prelude::*,
    px, rgb, size,
};

use tx_ui::{Modifier, Modifiers, Press, Reserved, press};

use crate::{Cell, Weight, row, weight};

const BACKGROUND: u32 = 0x000b_0f14;
const FOREGROUND: u32 = 0x00d1_d5db;
const FONT_SIZE: Pixels = px(14.);
const LINE_HEIGHT: Pixels = px(20.);
const FONT_FAMILY: &str = "DejaVu Sans Mono";
const FONTS: [&[u8]; 2] = [
    include_bytes!("../../../assets/fonts/dejavu/DejaVuSansMono.ttf"),
    include_bytes!("../../../assets/fonts/dejavu/DejaVuSansMono-Bold.ttf"),
];

struct Shell {
    focus: FocusHandle,
}

impl Shell {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self { focus }
    }

    fn key_down(_: &mut Self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = Modifiers::default()
            .with(Modifier::Ctrl, keystroke.modifiers.control)
            .with(Modifier::Alt, keystroke.modifiers.alt)
            .with(Modifier::Shift, keystroke.modifiers.shift)
            .with(Modifier::Meta, keystroke.modifiers.platform);
        let typed = keystroke.key_char.as_deref();
        if let Some(Press::Reserved(Reserved::Quit)) = press(&keystroke.key, typed, modifiers) {
            cx.quit();
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&font(FONT_FAMILY));
        let advance = text_system
            .ch_advance(font_id, FONT_SIZE)
            .ok()
            .map(f32::from);
        let cell = Cell::new(advance, f32::from(FONT_SIZE), f32::from(LINE_HEIGHT));
        let viewport = window.viewport_size();
        let grid = cell.grid(f32::from(viewport.width), f32::from(viewport.height));

        let rows = (0..grid.rows).map(|index| {
            let line = div()
                .h(LINE_HEIGHT)
                .whitespace_nowrap()
                .overflow_hidden()
                .child(SharedString::from(row(index, grid.columns)));
            match weight(index) {
                Weight::Regular => line,
                Weight::Bold => line.font_weight(FontWeight::BOLD),
            }
        });

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(FOREGROUND))
            .font_family(FONT_FAMILY)
            .text_size(FONT_SIZE)
            .line_height(LINE_HEIGHT)
            .children(rows)
    }
}

fn fail(message: &str) -> ! {
    eprintln!("tx: {message}");
    std::process::exit(1);
}

fn open(cx: &mut App) {
    let fonts = FONTS.into_iter().map(Cow::Borrowed).collect();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        fail(&format!("failed to load fonts: {error:#}"));
    }

    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();

    let bounds = Bounds::centered(None, size(px(720.), px(420.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("tx".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let window = cx.open_window(options, |window, cx| cx.new(|cx| Shell::new(window, cx)));
    cx.spawn(async move |_| {
        if let Err(error) = window.await {
            fail(&format!("failed to open window: {error:#}"));
        }
    })
    .detach();
    cx.activate(true);
}

fn report(info: &panic::PanicHookInfo<'_>) {
    eprintln!(
        "tx: {}",
        info.payload_as_str().unwrap_or("the renderer stopped")
    );
}

pub fn run() -> ExitCode {
    panic::set_hook(Box::new(report));
    let application = gpui_platform::linux(WindowingModes::WAYLAND | WindowingModes::X11);
    if panic::catch_unwind(AssertUnwindSafe(|| application.run(open))).is_ok() {
        ExitCode::SUCCESS
    } else {
        eprintln!("tx: failed to open a window");
        ExitCode::FAILURE
    }
}
