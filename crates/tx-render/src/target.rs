#[cfg(not(target_family = "wasm"))]
mod desktop {
    use std::{
        panic::{self, AssertUnwindSafe},
        path::PathBuf,
        process::ExitCode,
        rc::Rc,
        sync::Arc,
    };

    use gpui::{AnyElement, App, AppContext, Entity, FocusHandle, WindowingModes};
    use tx_plugin::Stopping;
    use tx_ui::{
        AddressLine, Assets, Frame, Loaded, Rect, Request, Steady, TRACE, Target, Trace, load,
        traced,
    };

    use crate::{
        Cell,
        runtime::Window,
        shell::{Shell, open},
    };

    pub fn quit(cx: &mut App) {
        cx.quit();
    }

    pub fn closing(stopping: &Stopping) {
        stopping.quit(None);
    }

    pub const WAITS_FOR_PASTE: bool = false;

    pub fn trace() -> Option<Trace> {
        traced(std::env::var_os(TRACE).as_deref()).then(|| Trace::new(Rc::new(Steady::started())))
    }

    pub fn pasting(_: &FocusHandle, _: Entity<Shell>) -> Vec<AnyElement> {
        Vec::new()
    }

    pub fn shown(
        _: &Frame,
        _: Cell,
        _: Option<&Target>,
        _: &[Rect],
        _: &[AddressLine],
        _: &[&str],
    ) {
    }

    pub fn follow(address: &str, cx: &App) {
        cx.open_url(address);
    }

    pub fn picture(
        assets: Arc<Assets>,
        _: PathBuf,
        request: Request,
        cx: &App,
    ) -> impl Future<Output = Result<Loaded, String>> + 'static {
        cx.background_spawn(async move { load(&assets, &request) })
    }

    pub fn fail(message: &str) -> ! {
        eprintln!("tx: {message}");
        std::process::exit(1);
    }

    fn report(info: &panic::PanicHookInfo<'_>) {
        eprintln!(
            "tx: {}",
            info.payload_as_str().unwrap_or("the renderer stopped")
        );
    }

    pub fn run(connection: Window) -> ExitCode {
        panic::set_hook(Box::new(report));
        let application = gpui_platform::linux(WindowingModes::WAYLAND | WindowingModes::X11);
        if panic::catch_unwind(AssertUnwindSafe(|| {
            application.run(move |cx| open(connection, cx));
        }))
        .is_ok()
        {
            ExitCode::SUCCESS
        } else {
            eprintln!("tx: failed to open a window");
            ExitCode::FAILURE
        }
    }
}

#[cfg(target_family = "wasm")]
mod web {
    use std::{
        cell::{Cell as Counter, RefCell},
        path::PathBuf,
        process::ExitCode,
        sync::Arc,
    };

    use gpui::{
        AnyElement, App, ElementInputHandler, Entity, FocusHandle, IntoElement, Styled, canvas,
    };
    use tx_plugin::{Body, Deployment};
    use tx_ui::{
        ASSET_BOUND, AddressLine, Assets, Frame, Loaded, NOT_AN_ASSET, Rect, Request, Source,
        Target, inline, oversized, rendered,
    };

    use crate::{
        Cell,
        runtime::Window,
        shell::{Shell, open},
    };

    #[derive(Clone, Debug, PartialEq)]
    pub struct Pointed {
        pub cell: Cell,
        pub highlight: Option<Target>,
        pub selected: Vec<Rect>,
        pub lines: Vec<AddressLine>,
    }

    thread_local! {
        static SHOWN: RefCell<Option<Frame>> = const { RefCell::new(None) };
        static PICTURES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static POINTED: RefCell<Option<Pointed>> = const { RefCell::new(None) };
        static DRAWN: Counter<u64> = const { Counter::new(0) };
    }

    pub fn quit(_: &mut App) {}

    pub fn closing(_: &tx_plugin::Stopping) {}

    pub const WAITS_FOR_PASTE: bool = true;

    pub fn trace() -> Option<tx_ui::Trace> {
        None
    }

    pub fn pasting(focus: &FocusHandle, shell: Entity<Shell>) -> Vec<AnyElement> {
        let focus = focus.clone();
        let listener = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, shell), cx);
            },
        )
        .absolute()
        .size_full();
        vec![listener.into_any_element()]
    }

    pub fn shown(
        frame: &Frame,
        cell: Cell,
        highlight: Option<&Target>,
        selected: &[Rect],
        lines: &[AddressLine],
        pictures: &[&str],
    ) {
        SHOWN.with(|shown| shown.replace(Some(frame.clone())));
        let pictures = pictures.iter().map(|state| (*state).to_owned()).collect();
        PICTURES.with(|shown| shown.replace(pictures));
        DRAWN.with(|drawn| drawn.set(drawn.get().saturating_add(1)));
        let pointed = Pointed {
            cell,
            highlight: highlight.cloned(),
            selected: selected.to_vec(),
            lines: lines.to_vec(),
        };
        POINTED.with(|shown| shown.replace(Some(pointed)));
    }

    pub fn follow(address: &str, _: &App) {
        let Some(window) = web_sys::window() else {
            return;
        };
        if window.navigator().user_activation().is_active() {
            drop(window.open_with_url_and_target_and_features(
                address,
                "_blank",
                "noopener,noreferrer",
            ));
        }
    }

    #[must_use]
    pub fn screen() -> Option<Frame> {
        SHOWN.with(|shown| shown.borrow().clone())
    }

    #[must_use]
    pub fn pictures() -> Vec<String> {
        PICTURES.with(|shown| shown.borrow().clone())
    }

    #[must_use]
    pub fn drawn() -> u64 {
        DRAWN.with(Counter::get)
    }

    #[must_use]
    pub fn pointed() -> Option<Pointed> {
        POINTED.with(|shown| shown.borrow().clone())
    }

    async fn fetched(
        assets: Arc<Assets>,
        marketplace: PathBuf,
        request: Request,
    ) -> Result<Loaded, String> {
        match &request.source {
            Source::Svg(markup) => inline(markup, &request),
            Source::Asset(src) => {
                let name = assets.name(src)?;
                match Deployment::at(&marketplace)
                    .read(&name, ASSET_BOUND)
                    .await?
                {
                    Body::Within(bytes) => rendered(&assets, src, &bytes, &request),
                    Body::Over => Err(oversized()),
                }
            }
            Source::Remote(_) | Source::Refused(_) => Err(String::from(NOT_AN_ASSET)),
        }
    }

    pub fn picture(
        assets: Arc<Assets>,
        marketplace: PathBuf,
        request: Request,
        _: &App,
    ) -> impl Future<Output = Result<Loaded, String>> + 'static {
        fetched(assets, marketplace, request)
    }

    pub fn fail(message: &str) -> ! {
        panic!("tx: {message}");
    }

    pub fn run(connection: Window) -> ExitCode {
        gpui_platform::web_init();
        gpui_platform::single_threaded_web().run(move |cx| open(connection, cx));
        ExitCode::SUCCESS
    }
}

#[cfg(not(target_family = "wasm"))]
pub use desktop::{
    WAITS_FOR_PASTE, closing, fail, follow, pasting, picture, quit, run, shown, trace,
};
#[cfg(target_family = "wasm")]
pub use web::{
    Pointed, WAITS_FOR_PASTE, closing, drawn, fail, follow, pasting, picture, pictures, pointed,
    quit, run, screen, shown, trace,
};
