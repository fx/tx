use std::path::Path;

use js_sys::Reflect;
use serde_json::json;
use tx_plugin::{Deployment, Limits, Web};
use wasm_bindgen::{JsValue, closure::Closure, prelude::wasm_bindgen};

use crate::{DEPLOYMENT, opening};

const PROBE: &str = "txScreen";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn report(info: &std::panic::PanicHookInfo<'_>) {
    web_sys::console::error_1(&JsValue::from_str(&format!("tx: {info}")));
}

fn screen() -> JsValue {
    tx_render::screen().map_or(JsValue::NULL, |frame| {
        let size = frame.size();
        let shown = json!({
            "columns": size.columns,
            "rows": size.rows,
            "text": frame.text(),
            "inks": frame.inks(),
        });
        JsValue::from_str(&shown.to_string())
    })
}

fn probe() {
    let probe = Closure::<dyn Fn() -> JsValue>::new(screen);
    if Reflect::set(&js_sys::global(), &JsValue::from_str(PROBE), probe.as_ref()).is_ok() {
        probe.forget();
    }
}

#[wasm_bindgen(start)]
pub fn start() {
    std::panic::set_hook(Box::new(report));
    probe();
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    wasm_bindgen_futures::spawn_local(async move {
        let deployment = Deployment::at(Path::new(DEPLOYMENT));
        let start = opening(&deployment, &query).await;
        let (window, server) = tx_render::channels();
        let engine = Web::new(VERSION, Limits::default());
        wasm_bindgen_futures::spawn_local(tx_render::serve(engine, start, server));
        let _ = tx_render::run(window);
    });
}
