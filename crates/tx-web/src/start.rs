use std::{path::Path, rc::Rc};

use js_sys::Reflect;
use serde_json::json;
use tx_market::approval::Record;
use tx_plugin::{Deployment, Limits, Web};
use wasm_bindgen::{JsValue, closure::Closure, prelude::wasm_bindgen};
use web_sys::Storage;

use crate::{DEPLOYMENT, Ledger, opening};

const APPROVALS: &str = "tx.approvals";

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
        json!([APPROVALS, self.deployment, marketplace]).to_string()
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
    let path = web_sys::window()
        .and_then(|window| window.location().pathname().ok())
        .unwrap_or_default();
    path.rsplit_once('/')
        .map_or_else(String::new, |(directory, _)| directory.to_owned())
}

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
        let ledger = Browser {
            deployment: self::deployment(),
        };
        let (start, deployed) = opening(&deployment, &query, Box::new(ledger)).await;
        let (window, server) = tx_render::channels();
        let plugins = deployed.plugins();
        let engine = Web::new(VERSION, Limits::default())
            .serving(Some(server.waker()), Rc::new(move || plugins.clone()));
        wasm_bindgen_futures::spawn_local(tx_render::serve(
            engine,
            start,
            Box::new(deployed),
            server,
        ));
        let _ = tx_render::run(window);
    });
}
