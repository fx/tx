use std::{cell::RefCell, rc::Rc};

use js_sys::{Array, Function, Promise};
use tx_plugin::{Admit, Shelf, Shelving, Sizes};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    DomException, IdbDatabase, IdbFactory, IdbKeyRange, IdbRequest, IdbTransaction,
    IdbTransactionMode,
};

const VALUES: &str = "values";
const SIZES: &str = "sizes";
const ABSENT: &str = "this browser offers no IndexedDB to keep values in";

#[derive(Clone)]
pub struct Indexed {
    database: String,
}

impl Indexed {
    #[must_use]
    pub fn new(database: String) -> Self {
        Self { database }
    }
}

fn factory() -> Result<IdbFactory, String> {
    web_sys::window()
        .and_then(|window| window.indexed_db().ok().flatten())
        .ok_or_else(|| String::from(ABSENT))
}

fn exception(error: Option<DomException>, fallback: &str) -> String {
    error.map_or_else(
        || fallback.to_owned(),
        |error| format!("{}: {}", error.name(), error.message()),
    )
}

fn thrown(error: JsValue) -> String {
    exception(
        error.dyn_into::<DomException>().ok(),
        "the browser's IndexedDB refused the request",
    )
}

fn record(scope: &str, key: &str) -> JsValue {
    Array::of2(&JsValue::from_str(scope), &JsValue::from_str(key)).into()
}

fn range(scope: &str) -> Result<JsValue, String> {
    let scope = JsValue::from_str(scope);
    IdbKeyRange::bound(&Array::of1(&scope), &Array::of2(&scope, &Array::new()))
        .map(JsValue::from)
        .map_err(thrown)
}

async fn succeeded(request: &IdbRequest) -> Result<JsValue, String> {
    let promise = Promise::new(&mut |resolve: Function, reject: Function| {
        request.set_onsuccess(Some(&resolve));
        request.set_onerror(Some(&reject));
    });
    let settled = JsFuture::from(promise).await;
    request.set_onsuccess(None);
    request.set_onerror(None);
    match settled {
        Ok(_) => request.result().map_err(thrown),
        Err(_) => Err(exception(
            request.error().ok().flatten(),
            "the browser's IndexedDB refused the request",
        )),
    }
}

async fn finished(transaction: &IdbTransaction) -> Result<(), String> {
    let promise = Promise::new(&mut |resolve: Function, reject: Function| {
        transaction.set_oncomplete(Some(&resolve));
        transaction.set_onabort(Some(&reject));
    });
    let settled = JsFuture::from(promise).await;
    transaction.set_oncomplete(None);
    transaction.set_onabort(None);
    settled.map(drop).map_err(|_| {
        exception(
            transaction.error(),
            "the browser's IndexedDB did not keep the change",
        )
    })
}

fn upgraded(request: &IdbRequest) {
    let Ok(result) = request.result() else {
        return;
    };
    let database: IdbDatabase = result.unchecked_into();
    for store in [VALUES, SIZES] {
        if !database.object_store_names().contains(store) {
            drop(database.create_object_store(store));
        }
    }
}

async fn open(name: &str) -> Result<IdbDatabase, String> {
    let request = factory()?.open_with_u32(name, 1).map_err(thrown)?;
    let upgrading = request.clone();
    let upgrade = Closure::<dyn FnMut()>::new(move || upgraded(&upgrading));
    request.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
    let opened = succeeded(&request).await;
    request.set_onupgradeneeded(None);
    drop(upgrade);
    Ok(opened?.unchecked_into())
}

async fn opened<T>(
    name: &str,
    work: impl AsyncFnOnce(&IdbDatabase) -> Result<T, String>,
) -> Result<T, String> {
    let database = open(name).await?;
    let outcome = work(&database).await;
    database.close();
    outcome
}

fn size(value: &JsValue) -> Option<u64> {
    value.as_string()?.parse().ok()
}

fn measured(every: &IdbRequest, current: &IdbRequest) -> Sizes {
    let sizes = every
        .result()
        .map_or_else(|_| Array::new(), |sizes| Array::from(&sizes));
    Sizes {
        keys: usize::try_from(sizes.length()).unwrap_or(usize::MAX),
        total: sizes.iter().filter_map(|value| size(&value)).sum(),
        replaced: current.result().ok().as_ref().and_then(size),
    }
}

fn both(database: &IdbDatabase) -> Result<IdbTransaction, String> {
    let names = Array::of2(&JsValue::from_str(VALUES), &JsValue::from_str(SIZES));
    database
        .transaction_with_str_sequence_and_mode(&names, IdbTransactionMode::Readwrite)
        .map_err(thrown)
}

async fn read(database: &IdbDatabase, scope: &str, key: &str) -> Result<Option<String>, String> {
    let transaction = database.transaction_with_str(VALUES).map_err(thrown)?;
    let values = transaction.object_store(VALUES).map_err(thrown)?;
    let request = values.get(&record(scope, key)).map_err(thrown)?;
    Ok(succeeded(&request).await?.as_string())
}

async fn write(
    database: &IdbDatabase,
    scope: &str,
    key: &str,
    value: &str,
    admit: Admit,
) -> Result<(), String> {
    let transaction = both(database)?;
    let values = transaction.object_store(VALUES).map_err(thrown)?;
    let sizes = transaction.object_store(SIZES).map_err(thrown)?;
    let id = record(scope, key);
    let every = sizes.get_all_with_key(&range(scope)?).map_err(thrown)?;
    let current = sizes.get(&id).map_err(thrown)?;
    let stopped = Rc::new(RefCell::new(None));
    let noted = Rc::clone(&stopped);
    let aborting = transaction.clone();
    let measuring = current.clone();
    let text = JsValue::from_str(value);
    let length = JsValue::from_str(&(key.len() + value.len()).to_string());
    let check = Closure::<dyn FnMut()>::once(move || {
        let kept = admit(measured(&every, &measuring)).and_then(|()| {
            values
                .put_with_key(&text, &id)
                .and_then(|_| sizes.put_with_key(&length, &id))
                .map(drop)
                .map_err(thrown)
        });
        if let Err(reason) = kept {
            *noted.borrow_mut() = Some(reason);
            drop(aborting.abort());
        }
    });
    current.set_onsuccess(Some(check.as_ref().unchecked_ref()));
    let done = finished(&transaction).await;
    drop(check);
    match stopped.take() {
        Some(reason) => Err(reason),
        None => done,
    }
}

async fn remove(database: &IdbDatabase, scope: &str, key: &str) -> Result<(), String> {
    let transaction = both(database)?;
    let id = record(scope, key);
    for store in [VALUES, SIZES] {
        transaction
            .object_store(store)
            .and_then(|store| store.delete(&id))
            .map_err(thrown)?;
    }
    finished(&transaction).await
}

async fn keys(database: &IdbDatabase, scope: &str) -> Result<Vec<String>, String> {
    let transaction = database.transaction_with_str(SIZES).map_err(thrown)?;
    let sizes = transaction.object_store(SIZES).map_err(thrown)?;
    let request = sizes
        .get_all_keys_with_key(&range(scope)?)
        .map_err(thrown)?;
    let keys = succeeded(&request).await?;
    Ok(Array::from(&keys)
        .iter()
        .filter_map(|id| Array::from(&id).get(1).as_string())
        .collect())
}

impl Shelf for Indexed {
    fn provided(&self) -> Result<(), String> {
        factory().map(drop)
    }

    fn read(&self, scope: &str, key: &str) -> Shelving<Option<String>> {
        let (name, scope, key) = (self.database.clone(), scope.to_owned(), key.to_owned());
        Box::pin(
            async move { opened(&name, async |database| read(database, &scope, &key).await).await },
        )
    }

    fn write(&self, scope: &str, key: &str, value: &str, admit: Admit) -> Shelving<()> {
        let (name, scope, key, value) = (
            self.database.clone(),
            scope.to_owned(),
            key.to_owned(),
            value.to_owned(),
        );
        Box::pin(async move {
            opened(&name, async |database| {
                write(database, &scope, &key, &value, admit).await
            })
            .await
        })
    }

    fn remove(&self, scope: &str, key: &str) -> Shelving<()> {
        let (name, scope, key) = (self.database.clone(), scope.to_owned(), key.to_owned());
        Box::pin(async move {
            opened(&name, async |database| remove(database, &scope, &key).await).await
        })
    }

    fn keys(&self, scope: &str) -> Shelving<Vec<String>> {
        let (name, scope) = (self.database.clone(), scope.to_owned());
        Box::pin(async move { opened(&name, async |database| keys(database, &scope).await).await })
    }
}
