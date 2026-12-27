use std::{borrow::Cow, mem, ops::Range, process::ExitCode, sync::Arc};

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, EntityInputHandler, FocusHandle,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, RenderImage, ScrollEvent, ScrollSource, TitlebarOptions, UTF16Selection, Window,
    WindowBounds, WindowOptions, div, font, prelude::*, px, rgb, size,
};
use tx_plugin::{Pictures, Plugin, Stopping};
use tx_ui::{
    Aim, Arrival, Assets, Button, Cache, Dimensions, FONT_FAMILY, FONTS, Fingerprint, Frame, Input,
    Keyed, Loaded, Loader, Modifier, Modifiers, Node, Pacer, Pointer, Pointing, Press, Released,
    Request, Reserved, Size, Source, Spot, State, TRACE_PERIOD, Target, Theme, Trace, layout,
    lone_modifier, pasted, press,
};

use crate::{
    Cell, Grid,
    draw::{self, Metrics, Shown as Drawn},
    runtime::{self, Link, Message, Update},
    target,
};

const THEME: Theme = Theme::DEFAULT;
const FONT_SIZE: Pixels = px(14.);
const LINE_HEIGHT: Pixels = px(20.);

struct Shown {
    plugin: Plugin,
    run: u64,
    assets: Arc<Assets>,
    loader: Loader<Arc<RenderImage>>,
}

pub(crate) struct Shell {
    focus: FocusHandle,
    link: Link,
    stopping: Arc<Stopping>,
    on_screen: Option<Plugin>,
    shown: Option<Shown>,
    frame: Option<Frame>,
    size: Option<Size>,
    images: Cache<Drawn>,
    woken: async_channel::Sender<()>,
    pacer: Pacer,
    answered: bool,
    paced: Option<u64>,
    cell: Option<Cell>,
    measured: Option<Dimensions>,
    pointer: Pointer,
    trace: Option<Trace>,
}

fn remote(request: &Request) -> bool {
    matches!(request.source, Source::Remote(_))
}

fn blank(size: Size) -> Frame {
    layout(&Node::col(Vec::new()), size, &THEME)
}

fn modifiers(held: gpui::Modifiers) -> Modifiers {
    Modifiers::default()
        .with(Modifier::Ctrl, held.control)
        .with(Modifier::Alt, held.alt)
        .with(Modifier::Shift, held.shift)
        .with(Modifier::Meta, held.platform)
}

fn button(pressed: MouseButton) -> Button {
    if pressed == MouseButton::Left {
        Button::Primary
    } else {
        Button::Other
    }
}

impl Shell {
    fn new(connection: runtime::Window, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let runtime::Window {
            link,
            updates,
            stopping,
        } = connection;
        let closing = Arc::clone(&stopping);
        window.on_window_should_close(cx, move |_, _| {
            target::closing(&closing);
            false
        });
        let trace = target::trace();
        let traced = trace.is_some();
        cx.spawn(async move |this, cx| {
            while let Ok(mut update) = updates.recv().await {
                let mut merged: Option<u64> = traced.then_some(0);
                while let Ok(newer) = updates.try_recv() {
                    update = update.merged(newer);
                    if let Some(merged) = &mut merged {
                        *merged += 1;
                    }
                }
                let shown = this.update(cx, |this, cx| {
                    if let (Some(trace), Some(merged)) = (&mut this.trace, merged) {
                        for _ in 0..merged {
                            trace.updated(false);
                        }
                        trace.updated(update.answered);
                    }
                    if let Some(text) = update.clipboard.take() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    for address in mem::take(&mut update.open) {
                        target::follow(&address, cx);
                    }
                    if update.quit {
                        target::quit(cx);
                        return;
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
        let (woken, wakes) = async_channel::unbounded();
        cx.spawn(async move |this, cx| {
            while wakes.recv().await.is_ok() {
                while wakes.try_recv().is_ok() {}
                if this.update(cx, Self::arrived).is_err() {
                    break;
                }
            }
        })
        .detach();
        if traced {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TRACE_PERIOD).await;
                    let written =
                        this.update(cx, |this, _| this.trace.as_mut().and_then(Trace::line));
                    match written {
                        Ok(Some(line)) => eprintln!("{line}"),
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
            })
            .detach();
        }
        Self {
            focus,
            link,
            stopping,
            on_screen: None,
            shown: None,
            frame: None,
            size: None,
            images: Cache::default(),
            woken,
            pacer: Pacer::default(),
            answered: false,
            paced: None,
            cell: None,
            measured: None,
            pointer: Pointer::default(),
            trace,
        }
    }

    fn receive(&mut self, update: Update) {
        self.on_screen.clone_from(&update.plugin);
        let showing = update.plugin.zip(update.run);
        let same = match (&self.shown, &showing) {
            (Some(shown), Some((plugin, run))) => shown.plugin == *plugin && shown.run == *run,
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.images.clear();
            let woken = self.woken.clone();
            self.shown = showing.and_then(|(plugin, run)| {
                Some(Shown {
                    assets: Arc::new(Assets::new(&plugin.marketplace, plugin.entry.as_deref()?)),
                    loader: Loader::new(
                        Pictures::new(),
                        plugin.grant.images.clone(),
                        Arc::new(move || {
                            let _ = woken.try_send(());
                        }),
                        draw::picture,
                    ),
                    plugin,
                    run,
                })
            });
        }
        let retry = self.pointer.receive(update.reach);
        self.frame = Some(update.frame);
        self.answered |= update.answered;
        self.paced = update.paced;
        if let Some(aim) = retry {
            let now = self.pacer.again(Input::Pointer(aim));
            self.deliver(now);
        }
    }

    fn deliver(&mut self, input: Option<Input>) {
        let message = self
            .pointer
            .dispatch(self.frame.as_ref(), &mut self.pacer, input);
        let Some(message) = message else {
            return;
        };
        if let (Some(trace), Message::Press(_)) = (&mut self.trace, &message) {
            trace.sent();
        }
        if message == Message::Press(Press::Reserved(Reserved::Reload)) {
            self.images.clear();
            if let Some(shown) = &mut self.shown {
                shown.loader.reset();
            }
        }
        self.link.send(message);
    }

    fn reloading(&mut self) -> bool {
        let asked = self.on_screen.as_ref().map_or_else(
            || self.stopping.asked(),
            |plugin| self.stopping.reload(plugin) || self.stopping.asked(),
        );
        if asked {
            self.pacer.clear();
            if let Some(trace) = &mut self.trace {
                trace.cleared();
            }
        }
        asked
    }

    fn pace(&mut self, aim: Option<Aim>) {
        if let Some(aim) = aim {
            let now = self.pacer.input(Input::Pointer(aim));
            self.deliver(now);
        }
    }

    fn spot(&self, position: Point<Pixels>) -> Option<Spot> {
        let (cell, size) = (self.cell?, self.size?);
        let grid = Grid {
            columns: size.columns,
            rows: size.rows,
        };
        cell.spot(f32::from(position.x), f32::from(position.y), grid)
    }

    fn targeted(&self) -> Option<Target> {
        self.frame
            .as_ref()
            .and_then(|frame| self.pointer.target(frame))
            .cloned()
    }

    fn cursor(&self, frame: &Frame) -> CursorStyle {
        if self.pointer.target(frame).is_some() {
            CursorStyle::PointingHand
        } else {
            CursorStyle::Arrow
        }
    }

    fn pointing(
        &self,
        position: Point<Pixels>,
        pressed: MouseButton,
        held: gpui::Modifiers,
        count: usize,
    ) -> Pointing {
        Pointing {
            at: self.spot(position),
            button: button(pressed),
            modifiers: modifiers(held),
            count: u32::try_from(count).unwrap_or(u32::MAX),
        }
    }

    fn moved(&mut self, at: Option<Spot>, lifted: bool, cx: &mut Context<Self>) {
        if self.stopping.asked() {
            return;
        }
        let before = (self.targeted(), self.pointer.selection());
        if lifted {
            self.pointer.lifted();
        }
        let aim = self.pointer.moved(at);
        self.pace(aim);
        let outdated = self
            .frame
            .as_ref()
            .is_some_and(|frame| self.pointer.outdated(frame));
        if outdated || (self.targeted(), self.pointer.selection()) != before {
            cx.notify();
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let at = self.spot(event.position);
        self.moved(at, event.pressed_button != Some(MouseButton::Left), cx);
    }

    fn scrolled(&mut self, event: &ScrollEvent, _: &mut Window, _: &mut Context<Self>) {
        if self.stopping.asked() || event.source == ScrollSource::Touch {
            return;
        }
        let Some(cell) = self.cell else {
            return;
        };
        let at = self.spot(event.position);
        let aim = self
            .pointer
            .wheel(at, self.frame.as_ref(), cell.turned(event.delta));
        self.pace(aim);
    }

    fn mouse_exit(&mut self, _: &MouseExitEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.moved(None, false, cx);
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, _: &mut Context<Self>) {
        if self.stopping.asked() {
            return;
        }
        let pointing = self.pointing(
            event.position,
            event.button,
            event.modifiers,
            event.click_count,
        );
        self.pointer.pressed(pointing);
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.stopping.asked() {
            return;
        }
        let pointing = self.pointing(
            event.position,
            event.button,
            event.modifiers,
            event.click_count,
        );
        let released = self.pointer.released(self.frame.as_ref(), pointing);
        match released {
            Some(Released::Click(aim)) => self.pace(Some(aim)),
            Some(Released::Copy(text)) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            None => {}
        }
        cx.notify();
    }

    fn load(&mut self, requests: &[Request], cx: &mut Context<Self>) {
        let fresh = self.images.want(requests);
        let generation = self.images.generation();
        let Some(shown) = &mut self.shown else {
            return;
        };
        shown.loader.want(requests);
        let run = shown.run;
        for request in fresh.into_iter().filter(|request| !remote(request)) {
            let task = target::picture(
                Arc::clone(&shown.assets),
                shown.plugin.marketplace.clone(),
                request.clone(),
                cx,
            );
            cx.spawn(async move |this, cx| {
                let loaded = task.await.ok();
                let arrival = Arrival {
                    run,
                    source: Fingerprint::of(&request.source),
                    size: loaded.as_ref().map(|loaded| loaded.size),
                };
                let shown = loaded.and_then(|Loaded { picture, .. }| match picture {
                    Some(picture) => draw::picture(picture).map(Some),
                    None => Some(None),
                });
                drop(this.update(cx, |this, cx| {
                    if this.images.arrive(&request, generation, shown) {
                        this.link.send(Message::ImageArrived(arrival));
                        cx.notify();
                    }
                }));
            })
            .detach();
        }
        self.pictured(requests);
    }

    fn pictured(&mut self, requests: &[Request]) {
        let Some(shown) = &self.shown else {
            return;
        };
        for request in requests.iter().filter(|request| remote(request)) {
            let state = match shown.loader.state(request) {
                tx_ui::Shown::Loading => State::Loading,
                tx_ui::Shown::Placeholder => State::Failed,
                tx_ui::Shown::Drawn(image) => State::Ready(Some(Arc::clone(image))),
            };
            self.images.put(request, state);
        }
    }

    fn arrived(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        if !shown.loader.poll() {
            return;
        }
        let run = shown.run;
        for (url, size) in shown.loader.arrivals() {
            self.link.send(Message::ImageArrived(Arrival {
                run,
                source: Fingerprint::of(&Source::Remote(url)),
                size,
            }));
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if lone_modifier(&keystroke.key) {
            return;
        }
        let typed = keystroke.key_char.as_deref();
        let pressed = press(&keystroke.key, typed, modifiers(keystroke.modifiers));
        if self.stopping.asked() {
            self.waiting(pressed.as_ref(), cx);
            return;
        }
        let pressed = pressed.map(|pressed| self.pointer.noticed(pressed));
        let keyed = self.pointer.key(self.frame.as_ref(), pressed.as_ref());
        cx.notify();
        let Some(pressed) = pressed else {
            return;
        };
        if target::WAITS_FOR_PASTE && pressed == Press::Pasting {
            return;
        }
        cx.stop_propagation();
        if let Keyed::Copied(copied) = keyed {
            if let Some(text) = copied {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            return;
        }
        if pressed == Press::Reserved(Reserved::Quit) {
            target::closing(&self.stopping);
            return;
        }
        if pressed == Press::Reserved(Reserved::Reload) && self.reloading() || self.stopping.asked()
        {
            return;
        }
        let pressed = pasted(pressed, || {
            cx.read_from_clipboard().and_then(|item| item.text())
        });
        self.queued(&pressed);
        let now = self.pacer.input(Input::Press(pressed));
        self.deliver(now);
    }

    fn queued(&mut self, pressed: &Press) {
        let Some(trace) = &mut self.trace else {
            return;
        };
        if *pressed == Press::Reserved(Reserved::Reload) {
            trace.cleared();
        }
        trace.queued();
    }

    fn waiting(&mut self, pressed: Option<&Press>, cx: &mut Context<Self>) {
        let Some(pressed) = pressed else {
            return;
        };
        if target::WAITS_FOR_PASTE && *pressed == Press::Pasting {
            return;
        }
        cx.stop_propagation();
        match pressed {
            Press::Reserved(Reserved::Quit) => target::closing(&self.stopping),
            Press::Reserved(Reserved::Reload) => {
                self.reloading();
            }
            _ => {}
        }
    }

    fn paste(&mut self, text: String, cx: &mut Context<Self>) {
        if self.stopping.asked() {
            return;
        }
        let pasted = Press::Paste(text);
        self.pointer.key(self.frame.as_ref(), Some(&pasted));
        cx.notify();
        self.queued(&pasted);
        let now = self.pacer.input(Input::Press(pasted));
        self.deliver(now);
    }
}

impl EntityInputHandler for Shell {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        None
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            Self::paste(self, text, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        None
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(trace) = &mut self.trace {
            trace.preparing();
        }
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
        let measured = Dimensions::new(cell.width, cell.height);
        if let Some(measured) = measured.filter(|measured| self.measured != Some(*measured)) {
            self.link.send(Message::Cell(measured));
            self.measured = Some(measured);
        }

        let frame = self.frame.take().unwrap_or_else(|| blank(size));
        let requests: Vec<Request> = frame
            .images()
            .iter()
            .map(|placement| draw::request(placement, metrics))
            .collect();
        self.load(&requests, cx);
        self.cell = Some(cell);
        let mut elements = draw::elements(&frame, &self.images, metrics);
        let highlighted = self.pointer.highlight(&frame);
        let selected = self.pointer.selected(frame.size());
        let destinations = self.pointer.show(&frame);
        let pictures: Vec<&str> = requests
            .iter()
            .map(|request| draw::state(self.images.get(request)))
            .collect();
        target::shown(
            &frame,
            cell,
            highlighted,
            &selected,
            &destinations.lines,
            &pictures,
        );
        elements.extend(highlighted.map(|target| draw::highlight(target, metrics, &THEME)));
        elements.extend(
            selected
                .iter()
                .map(|cells| draw::selected(*cells, metrics, &THEME)),
        );
        elements.extend(
            destinations
                .lines
                .iter()
                .map(|line| draw::address(line, metrics, &THEME)),
        );
        elements.extend(target::pasting(&self.focus, cx.entity()));
        let cursor = self.cursor(&frame);
        self.frame = Some(frame);
        if mem::take(&mut self.answered) {
            let next = self.pacer.presented();
            self.deliver(next);
        }
        if let Some(mark) = self.paced.take() {
            self.link.send(Message::Drawn(mark));
        }
        if let Some(trace) = &mut self.trace {
            trace.prepared();
        }

        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_any_mouse_down(cx.listener(Self::mouse_down))
            .capture_any_mouse_up(cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(Self::scrolled))
            .on_mouse_exit(cx.listener(Self::mouse_exit))
            .cursor(cursor)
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
