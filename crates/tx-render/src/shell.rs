use std::{
    borrow::Cow,
    mem,
    panic::{self, AssertUnwindSafe},
    process::ExitCode,
    sync::{Arc, mpsc},
};

use gpui::{
    App, Bounds, Context, FocusHandle, KeyDownEvent, Pixels, RenderImage, TitlebarOptions, Window,
    WindowBounds, WindowOptions, WindowingModes, div, font, prelude::*, px, rgb, size,
};
use tx_ui::{
    Assets, Cache, FONT_FAMILY, FONTS, Frame, Launch, Modifier, Modifiers, Pacer, Press, Request,
    Reserved, Size, Theme, idle, layout, load, press,
};

use crate::{
    Cell,
    draw::{self, Metrics},
    runtime::{self, Message, Update},
};

const THEME: Theme = Theme::DEFAULT;
const FONT_SIZE: Pixels = px(14.);
const LINE_HEIGHT: Pixels = px(20.);

enum Screen {
    Idle,
    Waiting(Launch),
    Running {
        sender: mpsc::Sender<Message>,
        assets: Arc<Assets>,
    },
}

struct Shell {
    focus: FocusHandle,
    screen: Screen,
    frame: Option<Frame>,
    size: Option<Size>,
    images: Cache<Arc<RenderImage>>,
    pacer: Pacer,
    answered: bool,
}

impl Shell {
    fn new(launch: Option<Launch>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            focus,
            screen: launch.map_or(Screen::Idle, Screen::Waiting),
            frame: None,
            size: None,
            images: Cache::default(),
            pacer: Pacer::default(),
            answered: false,
        }
    }

    fn send(&self, message: Message) {
        if let Screen::Running { sender, .. } = &self.screen {
            drop(sender.send(message));
        }
    }

    fn deliver(&mut self, press: Option<Press>) {
        let Some(press) = press else {
            return;
        };
        if press == Press::Reserved(Reserved::Reload) {
            self.images.clear();
        }
        self.send(Message::Press(press));
    }

    fn start(&mut self, launch: Launch, size: Size, cx: &mut Context<Self>) {
        let assets = Arc::new(Assets::new(
            &launch.plugin.marketplace,
            &launch.plugin.entry,
        ));
        let (sender, updates) = runtime::spawn(launch, size);
        self.screen = Screen::Running { sender, assets };
        cx.spawn(async move |this, cx| {
            while let Ok(Update {
                mut frame,
                mut answered,
            }) = updates.recv().await
            {
                while let Ok(newer) = updates.try_recv() {
                    frame = newer.frame;
                    answered |= newer.answered;
                }
                let shown = this.update(cx, |this, cx| {
                    this.frame = Some(frame);
                    this.answered |= answered;
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn load(&mut self, requests: &[Request], cx: &mut Context<Self>) {
        let fresh = self.images.want(requests);
        let generation = self.images.generation();
        let Screen::Running { assets, .. } = &self.screen else {
            return;
        };
        for request in fresh {
            let assets = Arc::clone(assets);
            let loading = request.clone();
            let task = cx.background_spawn(async move { load(&assets, &loading) });
            cx.spawn(async move |this, cx| {
                let picture = task.await.ok().and_then(draw::picture);
                drop(this.update(cx, |this, cx| {
                    if this.images.arrive(&request, generation, picture) {
                        this.send(Message::ImageArrived);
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
        match press(&keystroke.key, typed, modifiers) {
            None | Some(Press::Reserved(Reserved::Home)) => {}
            Some(Press::Reserved(Reserved::Quit)) => cx.quit(),
            Some(other) => {
                if matches!(self.screen, Screen::Running { .. }) {
                    let now = self.pacer.press(other);
                    self.deliver(now);
                }
            }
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
        let size = Size {
            columns: grid.columns,
            rows: grid.rows,
        };
        let metrics = Metrics {
            cell,
            scale: window.scale_factor(),
        };

        match mem::replace(&mut self.screen, Screen::Idle) {
            Screen::Idle => self.frame = Some(layout(&idle(), size, &THEME)),
            Screen::Waiting(launch) => self.start(launch, size, cx),
            running @ Screen::Running { .. } => {
                self.screen = running;
                if self.size != Some(size) {
                    self.send(Message::Resize(size));
                }
            }
        }
        self.size = Some(size);

        let frame = self
            .frame
            .take()
            .unwrap_or_else(|| layout(&idle(), Size::default(), &THEME));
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

fn fail(message: &str) -> ! {
    eprintln!("tx: {message}");
    std::process::exit(1);
}

fn open(launch: Option<Launch>, cx: &mut App) {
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
    let window = cx.open_window(options, |window, cx| {
        cx.new(|cx| Shell::new(launch, window, cx))
    });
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

pub fn run(launch: Option<Launch>) -> ExitCode {
    panic::set_hook(Box::new(report));
    let application = gpui_platform::linux(WindowingModes::WAYLAND | WindowingModes::X11);
    if panic::catch_unwind(AssertUnwindSafe(|| {
        application.run(move |cx| open(launch, cx));
    }))
    .is_ok()
    {
        ExitCode::SUCCESS
    } else {
        eprintln!("tx: failed to open a window");
        ExitCode::FAILURE
    }
}
