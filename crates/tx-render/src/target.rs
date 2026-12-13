#[cfg(not(target_family = "wasm"))]
mod desktop {
    use std::{
        panic::{self, AssertUnwindSafe},
        path::PathBuf,
        process::ExitCode,
        sync::Arc,
    };

    use gpui::{App, AppContext, WindowingModes};
    use tx_ui::{Assets, Frame, Node, Opening, Picture, Request, idle, load};

    use crate::shell::open;

    pub fn home() -> Node {
        idle()
    }

    pub fn quit(cx: &mut App) {
        cx.quit();
    }

    pub fn shown(_: &Frame) {}

    pub fn picture(
        assets: Arc<Assets>,
        _: PathBuf,
        request: Request,
        cx: &App,
    ) -> impl Future<Output = Result<Picture, String>> + 'static {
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

    pub fn run(opening: Opening) -> ExitCode {
        panic::set_hook(Box::new(report));
        let application = gpui_platform::linux(WindowingModes::WAYLAND | WindowingModes::X11);
        if panic::catch_unwind(AssertUnwindSafe(|| {
            application.run(move |cx| open(opening, cx));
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
    use std::{cell::RefCell, path::PathBuf, process::ExitCode, sync::Arc};

    use gpui::App;
    use tx_plugin::{Body, Deployment};
    use tx_ui::{
        ASSET_BOUND, Assets, Frame, Node, Opening, Picture, Request, Size, Source, idle_on_the_web,
        inline, oversized, rendered,
    };

    use crate::shell::open;

    thread_local! {
        static SHOWN: RefCell<Option<(Size, Vec<String>)>> = const { RefCell::new(None) };
    }

    pub fn home() -> Node {
        idle_on_the_web()
    }

    pub fn quit(_: &mut App) {}

    pub fn shown(frame: &Frame) {
        SHOWN.with(|shown| shown.replace(Some((frame.size(), frame.text()))));
    }

    #[must_use]
    pub fn screen() -> Option<(Size, Vec<String>)> {
        SHOWN.with(|shown| shown.borrow().clone())
    }

    async fn fetched(
        assets: Arc<Assets>,
        marketplace: PathBuf,
        request: Request,
    ) -> Result<Picture, String> {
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
        }
    }

    pub fn picture(
        assets: Arc<Assets>,
        marketplace: PathBuf,
        request: Request,
        _: &App,
    ) -> impl Future<Output = Result<Picture, String>> + 'static {
        fetched(assets, marketplace, request)
    }

    pub fn fail(message: &str) -> ! {
        panic!("tx: {message}");
    }

    pub fn run(opening: Opening) -> ExitCode {
        gpui_platform::web_init();
        gpui_platform::single_threaded_web().run(move |cx| open(opening, cx));
        ExitCode::SUCCESS
    }
}

#[cfg(not(target_family = "wasm"))]
pub use desktop::{fail, home, picture, quit, run, shown};
#[cfg(target_family = "wasm")]
pub use web::{fail, home, picture, quit, run, screen, shown};
