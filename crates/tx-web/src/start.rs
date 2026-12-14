use std::{path::Path, rc::Rc};

use js_sys::Reflect;
use serde_json::json;
use tx_market::approval::Record;
use tx_plugin::{Change, Deployment, Entry, Limits, Routed, Shelf, Web, kept, rewritten};
use wasm_bindgen::{JsValue, closure::Closure, prelude::wasm_bindgen};
use web_sys::Storage;

use crate::{DEPLOYMENT, Ledger, approvals_key, opening, stored_key};

#[derive(Clone)]
struct Browser {
    deployment: String,
}

impl Browser {
    fn storage() -> Result<Storage, String> {
        web_sys::window()
            .and_then(|window| window.local_storage().ok().flatten())
            .ok_or_else(|| String::from("this browser offers no storage to keep values in"))
    }

    fn kept(&self, scope: &str) -> Result<(Storage, String, Option<String>), String> {
        let storage = Self::storage()?;
        let key = stored_key(&self.deployment, scope);
        let text = storage
            .get_item(&key)
            .map_err(|_| String::from("the values kept by this browser cannot be read"))?;
        Ok((storage, key, text))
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

impl Shelf for Browser {
    fn entry(&self, scope: &str) -> Result<Entry, String> {
        let (_, _, text) = self.kept(scope)?;
        kept(text.as_deref())
    }

    fn change(&self, scope: &str, change: Change<'_>) -> Result<(), String> {
        let (storage, key, text) = self.kept(scope)?;
        match rewritten(text.as_deref(), change)? {
            Some(text) => storage
                .set_item(&key, &text)
                .map_err(|_| String::from("this browser refused to keep the value")),
            None => Ok(()),
        }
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
                "id": target.id,
                "area": target.area.to_string(),
                "corners": target.corners.to_string(),
            })),
            "selected": pointed.selected.iter().map(ToString::to_string).collect::<Vec<_>>(),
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
        let shelf = Rc::new(ledger.clone());
        let (start, deployed) = opening(&deployment, &query, Box::new(ledger)).await;
        let (window, server) = tx_render::channels();
        let plugins = deployed.plugins();
        let engine = Routed::new(
            Web::new(VERSION, Limits::default())
                .serving(Some(server.waker()), Rc::new(move || plugins.clone()))
                .storing(shelf),
        )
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
