use std::{path::Path, rc::Rc, sync::Arc};

use js_sys::Reflect;
use serde_json::json;
use tx_market::approval::Record;
use tx_plugin::{Deployment, Limits, PageClock, Routed, Stopping, Web};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};
use web_sys::{PageTransitionEvent, Storage};

use crate::{DEPLOYMENT, Ledger, approvals_key, indexed::Indexed, opening, storage_database};

#[derive(Clone)]
struct Browser {
    deployment: String,
}

impl Browser {
    fn storage() -> Result<Storage, String> {
        web_sys::window()
            .and_then(|window| window.local_storage().ok().flatten())
            .ok_or_else(|| String::from("this browser offers no storage to keep approvals in"))
    }

    fn key(&self, marketplace: &str) -> String {
        approvals_key(&self.deployment, marketplace)
    }
}

impl Ledger for Browser {
    fn read(&self, marketplace: &str) -> Result<Record, String> {
        let stored = Self::storage()?
            .get_item(&self.key(marketplace))
            .map_err(|_| String::from("the approvals kept by this browser cannot be read"))?;
        stored.map_or_else(
            || Ok(Record::default()),
            |text| Record::parse(text.as_bytes()),
        )
    }

    fn write(&self, marketplace: &str, record: &Record) -> Result<(), String> {
        Self::storage()?
            .set_item(&self.key(marketplace), &record.to_text())
            .map_err(|_| String::from("this browser refused to keep the approval"))
    }
}

fn deployment() -> String {
    web_sys::window()
        .and_then(|window| window.location().pathname().ok())
        .unwrap_or_default()
}

const PROBE: &str = "txScreen";
const POINTER: &str = "txPointer";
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
            "shapes": frame.shapes(),
            "images": frame.placements(),
            "pictures": tx_render::pictures(),
            "drawn": tx_render::drawn(),
        });
        JsValue::from_str(&shown.to_string())
    })
}

fn pointer() -> JsValue {
    tx_render::pointed().map_or(JsValue::NULL, |pointed| {
        let shown = json!({
            "cell": [pointed.cell.width, pointed.cell.height],
            "highlight": pointed.highlight.map(|target| json!({
                "id": target.click,
                "href": target.href,
                "area": target.area.to_string(),
                "corners": target.corners.to_string(),
            })),
            "selected": pointed.selected.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "lines": pointed.lines.iter().map(|line| json!({
                "row": line.row,
                "text": line.text,
            })).collect::<Vec<_>>(),
        });
        JsValue::from_str(&shown.to_string())
    })
}

fn probe(name: &str, read: fn() -> JsValue) {
    let probe = Closure::<dyn Fn() -> JsValue>::new(read);
    if Reflect::set(&js_sys::global(), &JsValue::from_str(name), probe.as_ref()).is_ok() {
        probe.forget();
    }
}

fn console(line: &str) {
    web_sys::console::error_1(&JsValue::from_str(line));
}

fn discarding(web: Web) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let hidden = Closure::<dyn Fn(PageTransitionEvent)>::new(move |event: PageTransitionEvent| {
        if !event.persisted() {
            web.discarded();
        }
    });
    if window
        .add_event_listener_with_callback("pagehide", hidden.as_ref().unchecked_ref())
        .is_ok()
    {
        hidden.forget();
    }
}

#[wasm_bindgen(start)]
pub fn start() {
    std::panic::set_hook(Box::new(report));
    probe(PROBE, screen);
    probe(POINTER, pointer);
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    wasm_bindgen_futures::spawn_local(async move {
        let deployment = Deployment::at(Path::new(DEPLOYMENT));
        let ledger = Browser {
            deployment: self::deployment(),
        };
        let shelf = Rc::new(Indexed::new(storage_database(&ledger.deployment)));
        let (start, deployed) = opening(&deployment, &query, Box::new(ledger)).await;
        let stopping = Arc::new(Stopping::new(Arc::new(PageClock), Box::new(console)));
        let (window, server) = tx_render::channels(Arc::clone(&stopping));
        let plugins = deployed.plugins();
        let web = Web::new(VERSION, Limits::default())
            .serving(Some(server.waker()), Rc::new(move || plugins.clone()))
            .storing(shelf)
            .stopping(Arc::clone(&stopping));
        discarding(web.clone());
        let engine = Routed::new(web)
            .halting(stopping)
            .waking(server.waker(), None);
        wasm_bindgen_futures::spawn_local(tx_render::serve(
            engine,
            start,
            Box::new(deployed),
            server,
        ));
        let _ = tx_render::run(window);
    });
}
