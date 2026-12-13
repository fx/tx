use std::{borrow::Cow, mem, process::ExitCode, sync::Arc};

use gpui::{
    App, Bounds, ClipboardItem, Context, FocusHandle, KeyDownEvent, Pixels, RenderImage,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, font, prelude::*, px, rgb, size,
};
use tx_plugin::Plugin;
use tx_ui::{
    Assets, Cache, FONT_FAMILY, FONTS, Frame, Modifier, Modifiers, Node, Pacer, Press, Request,
    Reserved, Size, Theme, layout, pasted, press,
};

use crate::{
    Cell,
    draw::{self, Metrics},
    runtime::{self, Link, Message, Update},
    target,
};

const THEME: Theme = Theme::DEFAULT;
const FONT_SIZE: Pixels = px(14.);
const LINE_HEIGHT: Pixels = px(20.);

struct Shown {
    plugin: Plugin,
    assets: Arc<Assets>,
}

struct Shell {
    focus: FocusHandle,
    link: Link,
    shown: Option<Shown>,
    frame: Option<Frame>,
    size: Option<Size>,
    images: Cache<Arc<RenderImage>>,
    pacer: Pacer,
    answered: bool,
}

fn blank(size: Size) -> Frame {
    layout(&Node::col(Vec::new()), size, &THEME)
}

impl Shell {
    fn new(connection: runtime::Window, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let runtime::Window { link, updates } = connection;
        cx.spawn(async move |this, cx| {
            while let Ok(mut update) = updates.recv().await {
                while let Ok(newer) = updates.try_recv() {
                    let answered = update.answered || newer.answered;
                    let clipboard = newer.clipboard.or(update.clipboard);
                    update = Update {
                        answered,
                        clipboard,
                        ..newer
                    };
                }
                let shown = this.update(cx, |this, cx| {
                    if let Some(text) = update.clipboard.take() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    this.receive(update);
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            focus,
            link,
            shown: None,
            frame: None,
            size: None,
            images: Cache::default(),
            pacer: Pacer::default(),
            answered: false,
        }
    }

    fn receive(&mut self, update: Update) {
        let same = match (&self.shown, &update.plugin) {
            (Some(shown), Some(plugin)) => shown.plugin == *plugin,
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.images.clear();
            self.shown = update.plugin.map(|plugin| Shown {
                assets: Arc::new(Assets::new(&plugin.marketplace, &plugin.entry)),
                plugin,
            });
        }
        self.frame = Some(update.frame);
        self.answered |= update.answered;
    }

    fn deliver(&mut self, press: Option<Press>) {
        let Some(press) = press else {
            return;
        };
        if press == Press::Reserved(Reserved::Reload) {
            self.images.clear();
        }
        self.link.send(Message::Press(press));
    }

    fn load(&mut self, requests: &[Request], cx: &mut Context<Self>) {
        let fresh = self.images.want(requests);
        let generation = self.images.generation();
        let Some(shown) = &self.shown else {
            return;
        };
        for request in fresh {
            let task = target::picture(
                Arc::clone(&shown.assets),
                shown.plugin.marketplace.clone(),
                request.clone(),
                cx,
            );
            cx.spawn(async move |this, cx| {
                let picture = task.await.ok().and_then(draw::picture);
                drop(this.update(cx, |this, cx| {
                    if this.images.arrive(&request, generation, picture) {
                        this.link.send(Message::ImageArrived);
                        cx.notify();
                    }
                }));
            })
            .detach();
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = Modifiers::default()
            .with(Modifier::Ctrl, keystroke.modifiers.control)
            .with(Modifier::Alt, keystroke.modifiers.alt)
            .with(Modifier::Shift, keystroke.modifiers.shift)
            .with(Modifier::Meta, keystroke.modifiers.platform);
        let typed = keystroke.key_char.as_deref();
        let Some(pressed) = press(&keystroke.key, typed, modifiers) else {
            return;
        };
        cx.stop_propagation();
        if pressed == Press::Reserved(Reserved::Quit) {
            target::quit(cx);
            return;
        }
        let pressed = pasted(pressed, || {
            cx.read_from_clipboard().and_then(|item| item.text())
        });
        let now = self.pacer.press(pressed);
        self.deliver(now);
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
        let size = Size {
            columns: grid.columns,
            rows: grid.rows,
        };
        let metrics = Metrics {
            cell,
            scale: window.scale_factor(),
        };

        if self.size != Some(size) {
            self.link.send(Message::Resize(size));
        }
        self.size = Some(size);

        let frame = self.frame.take().unwrap_or_else(|| blank(size));
        target::shown(&frame);
        let requests: Vec<Request> = frame
            .images()
            .iter()
            .map(|placement| draw::request(placement, metrics))
            .collect();
        self.load(&requests, cx);
        let elements = draw::elements(&frame, &self.images, metrics, &THEME);
        self.frame = Some(frame);
        if mem::take(&mut self.answered) {
            let next = self.pacer.presented();
            self.deliver(next);
        }

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(THEME.background.rgb()))
            .text_color(rgb(THEME.foreground.rgb()))
            .font_family(FONT_FAMILY)
            .text_size(FONT_SIZE)
            .line_height(LINE_HEIGHT)
            .children(elements)
    }
}

pub(crate) fn open(connection: runtime::Window, cx: &mut App) {
    let fonts = FONTS.into_iter().map(Cow::Borrowed).collect();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        target::fail(&format!("failed to load fonts: {error:#}"));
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
    let window = cx.open_window(options, |window, cx| {
        cx.new(|cx| Shell::new(connection, window, cx))
    });
    cx.spawn(async move |_| {
        if let Err(error) = window.await {
            target::fail(&format!("failed to open window: {error:#}"));
        }
    })
    .detach();
    cx.activate(true);
}

pub fn run(connection: runtime::Window) -> ExitCode {
    target::run(connection)
}
