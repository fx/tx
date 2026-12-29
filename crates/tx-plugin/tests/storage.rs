use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    fs, future,
    rc::Rc,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Admit, Desktop, DesktopIsolate, Ending, Gate, Grant, Invocation, KEY_BOUND, KEYS_BOUND, Limits,
    Offer, Plugin, Reply, Shelf, Shelving, Sizes, StorageBounds, Streams, TOTAL_BOUND, Target,
    Terminal, admit, alters, block_on, large_total, large_value, long_key, many_keys, stored,
};

const SCREEN: &str = r#"
const special: Record<string, () => unknown> = {
  function: () => () => 1,
  cyclic: () => { const value: Record<string, unknown> = {}; value.self = value; return value; },
  undefined: () => undefined,
  nested: () => ({ list: [1, undefined] }),
  nan: () => Number.NaN,
  infinite: () => ({ deep: { x: -Infinity } }),
  sparse: () => [1, , 3],
  date: () => new Date(0),
  map: () => new Map(),
  symbol: () => Symbol("s"),
  sum: () => 0.1 + 0.2,
};
const unpaired = "a\ud800";
let result: unknown = null;
const act = (order: any): Promise<unknown> => {
  if (order.read !== undefined) {
    return tx.storage.read(order.read).then((value) => value === undefined ? { absent: true } : { value });
  }
  if (order.write !== undefined) return tx.storage.write(order.write[0], order.write[1]).then((done) => done === undefined ? "written" : done);
  if (order.special !== undefined) return tx.storage.write("kept", special[order.special]()).then(() => "written");
  if (order.length !== undefined) return tx.storage.read(order.length).then((value: any) => value.length);
  if (order.fill !== undefined) return tx.storage.write(order.key ?? "kept", "x".repeat(order.fill)).then(() => "written");
  if (order.remove !== undefined) return tx.storage.remove(order.remove).then((done) => done === undefined ? "removed" : done);
  if (order.list !== undefined) {
    const listing = order.list === true ? tx.storage.list() : tx.storage.list(order.list);
    return listing.then((keys) => ({ keys, frozen: Object.isFrozen(keys) }));
  }
  if (order.badKey !== undefined) return (tx.storage as any)[order.badKey](5, 1);
  if (order.badPrefix !== undefined) return (tx.storage as any).list(order.badPrefix);
  if (order.unpaired !== undefined) {
    const calls: Record<string, () => Promise<unknown>> = {
      read: () => tx.storage.read(unpaired),
      write: () => tx.storage.write(unpaired, 1),
      remove: () => tx.storage.remove(unpaired),
      list: () => tx.storage.list(unpaired),
    };
    return calls[order.unpaired]();
  }
  if (order.surrogateValue !== undefined) {
    const value = { list: ["\udc00x", { "\ud83d": "z\ud800" }], pair: "\ud83d\ude00" };
    return tx.storage.write("k", value)
      .then(() => tx.storage.read("k"))
      .then((back: any) => ({
        same: JSON.stringify(back) === JSON.stringify(value),
        unit: back.list[0].charCodeAt(0),
        named: Object.keys(back.list[1])[0].charCodeAt(0),
      }));
  }
  if (order.nested !== undefined) return tx.storage.read(order.nested).then((value) => Array.isArray(value));
  if (order.mutate !== undefined) {
    return tx.storage.read(order.mutate).then((value: any) => { value.added = true; value.list.push(2); return value; });
  }
  return Promise.resolve(null);
};
tx.mount({
  view: () => ({ type: "text", text: JSON.stringify(result) }),
  key: (key: { key: string }) => {
    result = null;
    return act(JSON.parse(key.key)).then(
      (ok) => { result = { ok }; },
      (error) => { result = { error: error.message, name: error.name }; },
    );
  },
});
tx.command(async (invocation) => {
  try {
    invocation.out(JSON.stringify({ ok: await act(JSON.parse(invocation.args[0])) }));
  } catch (error) {
    invocation.out(JSON.stringify({ error: (error as Error).message }));
  }
  return 0;
});
"#;

type Scopes = HashMap<String, BTreeMap<String, String>>;

#[derive(Default)]
struct Memory {
    scopes: Mutex<Scopes>,
    broken: Mutex<Option<String>>,
    absent: Mutex<Option<String>>,
    reported: Mutex<Option<Sizes>>,
    calls: Mutex<usize>,
}

impl Memory {
    fn held(&self, scope: &str) -> Option<BTreeMap<String, String>> {
        self.scopes.lock().expect("the scopes").get(scope).cloned()
    }

    fn seed(&self, scope: &str, key: &str, text: &str) {
        self.scopes
            .lock()
            .expect("the scopes")
            .entry(scope.to_owned())
            .or_default()
            .insert(key.to_owned(), text.to_owned());
    }

    fn breaks(&self, reason: Option<&str>) {
        *self.broken.lock().expect("the switch") = reason.map(str::to_owned);
    }

    fn reports(&self, sizes: Option<Sizes>) {
        *self.reported.lock().expect("the switch") = sizes;
    }

    fn calls(&self) -> usize {
        *self.calls.lock().expect("the count")
    }

    fn working(&self) -> Result<(), String> {
        *self.calls.lock().expect("the count") += 1;
        self.broken
            .lock()
            .expect("the switch")
            .clone()
            .map_or(Ok(()), Err)
    }

    fn sizes(&self, scope: &str, key: &str) -> Sizes {
        if let Some(sizes) = *self.reported.lock().expect("the switch") {
            return sizes;
        }
        let held = self.held(scope).unwrap_or_default();
        let size = |(name, text): (&String, &String)| {
            u64::try_from(name.len() + text.len()).expect("a size")
        };
        Sizes {
            keys: held.len(),
            total: held.iter().map(size).sum(),
            replaced: held.get_key_value(key).map(size),
        }
    }
}

fn answered<T: 'static>(result: Result<T, String>) -> Shelving<T> {
    Box::pin(future::ready(result))
}

impl Shelf for Memory {
    fn provided(&self) -> Result<(), String> {
        self.absent
            .lock()
            .expect("the switch")
            .clone()
            .map_or(Ok(()), Err)
    }

    fn read(&self, scope: &str, key: &str) -> Shelving<Option<String>> {
        answered(self.working().map(|()| {
            self.scopes
                .lock()
                .expect("the scopes")
                .get(scope)
                .and_then(|held| held.get(key))
                .cloned()
        }))
    }

    fn write(&self, scope: &str, key: &str, value: &str, admit: Admit) -> Shelving<()> {
        answered(
            self.working()
                .and_then(|()| admit(self.sizes(scope, key)))
                .map(|()| self.seed(scope, key, value)),
        )
    }

    fn remove(&self, scope: &str, key: &str) -> Shelving<()> {
        answered(self.working().map(|()| {
            if let Some(held) = self.scopes.lock().expect("the scopes").get_mut(scope) {
                held.remove(key);
            }
        }))
    }

    fn keys(&self, scope: &str) -> Shelving<Vec<String>> {
        answered(self.working().map(|()| {
            let mut keys: Vec<String> = self.held(scope).unwrap_or_default().into_keys().collect();
            keys.reverse();
            keys
        }))
    }
}

struct Rig {
    isolate: DesktopIsolate,
    woken: mpsc::Receiver<()>,
    _market: TempDir,
}

fn granted(scope: &str) -> Grant {
    Grant {
        storage: Some(scope.to_owned()),
        ..Grant::default()
    }
}

impl Rig {
    fn new(grant: Grant, shelf: Option<&Arc<Memory>>) -> Self {
        Self::with_limits(grant, shelf, Limits::default())
    }

    fn with_limits(grant: Grant, shelf: Option<&Arc<Memory>>, limits: Limits) -> Self {
        let market = tempfile::tempdir().expect("a temporary directory");
        fs::write(market.path().join("index.ts"), SCREEN).expect("the entry is written");
        let (wake, woken) = mpsc::channel();
        let mut engine = Desktop::new("3.0.0-test", limits).serving(
            Some(Arc::new(move || {
                let _ = wake.send(());
            })),
            Arc::new(Vec::new),
        );
        if let Some(shelf) = shelf {
            engine = engine.storing(Arc::clone(shelf) as Arc<dyn Shelf + Send + Sync>);
        }
        let isolate = engine
            .start(&Plugin {
                marketplace: market.path().to_path_buf(),
                entry: Some(String::from("index.ts")),
                grant,
                ..Plugin::default()
            })
            .expect("the plugin starts");
        Self {
            isolate,
            woken,
            _market: market,
        }
    }

    fn act(&mut self, order: &Value) -> Value {
        self.isolate
            .call(Offer::Screen, "key", &[json!({ "key": order.to_string() })])
            .expect("the key is answered");
        let mut shown = self.shown();
        while shown == Value::Null {
            self.woken.recv().expect("storage completes");
            self.isolate.resume().expect("the isolate resumes");
            shown = self.shown();
        }
        shown
    }

    fn shown(&mut self) -> Value {
        let Ok(Reply::Value(described)) = self.isolate.call(Offer::Screen, "view", &[json!({})])
        else {
            panic!("the view answers");
        };
        serde_json::from_str(described["text"].as_str().expect("a text node")).expect("JSON")
    }

    fn command(&mut self, order: &Value) -> Value {
        let recorded = Recorded::default();
        let ending = self
            .isolate
            .command(
                &Invocation {
                    args: vec![order.to_string()],
                    cwd: String::from("/"),
                    terminal: Terminal::default(),
                },
                Box::new(recorded.clone()),
            )
            .expect("the command runs");
        assert_eq!(ending, Ending::Status(0));
        let out = recorded.0.borrow().concat();
        serde_json::from_str(&out).expect("JSON")
    }
}

#[derive(Clone, Default)]
struct Recorded(Rc<RefCell<Vec<String>>>);

impl Streams for Recorded {
    fn out(&mut self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }

    fn err(&mut self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }

    fn print(&mut self, request: &Value) -> Result<(), String> {
        self.0.borrow_mut().push(request.to_string());
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        None
    }
}

fn error(message: &str, name: &str) -> Value {
    json!({ "error": message, "name": name })
}

fn ok(value: &Value) -> Value {
    json!({ "ok": value })
}

fn texts(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, text)| ((*key).to_owned(), (*text).to_owned()))
        .collect()
}

fn absent() -> Value {
    ok(&json!({ "absent": true }))
}

fn keys(listed: &[&str]) -> Value {
    ok(&json!({ "keys": listed, "frozen": true }))
}

#[test]
fn a_value_is_read_written_listed_and_removed_under_its_key() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(rig.act(&json!({ "read": "settings" })), absent());
    assert_eq!(rig.act(&json!({ "list": true })), keys(&[]));
    let settings = json!({ "pageSize": 40, "list": [1, "two", null, true], "nested": {} });
    assert_eq!(
        rig.act(&json!({ "write": ["settings", settings] })),
        ok(&json!("written"))
    );
    assert_eq!(
        rig.act(&json!({ "read": "settings" })),
        ok(&json!({ "value": settings }))
    );
    assert_eq!(rig.act(&json!({ "list": true })), keys(&["settings"]));
    assert_eq!(
        rig.act(&json!({ "write": ["settings", null] })),
        ok(&json!("written"))
    );
    assert_eq!(
        rig.act(&json!({ "read": "settings" })),
        ok(&json!({ "value": null }))
    );
    assert_eq!(
        rig.act(&json!({ "remove": "settings" })),
        ok(&json!("removed"))
    );
    assert_eq!(rig.act(&json!({ "read": "settings" })), absent());
    assert_eq!(
        rig.act(&json!({ "remove": "settings" })),
        ok(&json!("removed"))
    );
    assert_eq!(rig.act(&json!({ "list": true })), keys(&[]));
    assert_eq!(shelf.held("tools/notes"), Some(texts(&[])));
}

#[test]
fn a_listing_is_sorted_by_code_point_and_filtered_by_prefix() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    for key in [
        "chat/2",
        "chat/10",
        "settings",
        "\u{fffd}",
        "\u{1f600}",
        "chat",
    ] {
        rig.act(&json!({ "write": [key, 1] }));
    }
    assert_eq!(
        rig.act(&json!({ "list": "chat/" })),
        keys(&["chat/10", "chat/2"])
    );
    let every = keys(&[
        "chat",
        "chat/10",
        "chat/2",
        "settings",
        "\u{fffd}",
        "\u{1f600}",
    ]);
    assert_eq!(rig.act(&json!({ "list": true })), every);
    assert_eq!(rig.act(&json!({ "list": "" })), every);
    assert_eq!(
        rig.act(&json!({ "list": "\u{1f600}" })),
        keys(&["\u{1f600}"])
    );
    assert_eq!(rig.act(&json!({ "list": "nothing" })), keys(&[]));
    assert_eq!(
        rig.command(&json!({ "list": "chat" })),
        keys(&["chat", "chat/10", "chat/2"])
    );
    for prefix in [json!(5), json!(null), json!({})] {
        assert_eq!(
            rig.act(&json!({ "badPrefix": prefix })),
            error("tx.storage.list expects a string prefix", "TypeError")
        );
    }
}

#[test]
fn keys_are_opaque_and_compared_exactly() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    for key in [
        "",
        " a",
        "a ",
        "A",
        "../marketplace",
        "marketplace",
        "plugins",
        "tools/board",
    ] {
        rig.act(&json!({ "write": [key, key] }));
    }
    assert_eq!(rig.act(&json!({ "read": "a" })), absent());
    assert_eq!(
        rig.act(&json!({ "read": " a" })),
        ok(&json!({ "value": " a" }))
    );
    assert_eq!(shelf.held("tools/notes").map(|held| held.len()), Some(8));
    assert_eq!(shelf.held("tools/board"), None);
}

#[test]
fn a_later_run_and_a_headless_command_read_what_was_written() {
    let shelf = Arc::new(Memory::default());
    let mut first = Rig::new(granted("tools/notes"), Some(&shelf));
    first.act(&json!({ "write": ["inbox", { "unread": 3 }] }));
    drop(first);
    let mut later = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        later.act(&json!({ "read": "inbox" })),
        ok(&json!({ "value": { "unread": 3 } }))
    );
    assert_eq!(
        later.command(&json!({ "read": "inbox" })),
        ok(&json!({ "value": { "unread": 3 } }))
    );
    assert_eq!(
        later.command(&json!({ "write": ["inbox", 4] })),
        ok(&json!("written"))
    );
    assert_eq!(
        later.act(&json!({ "read": "inbox" })),
        ok(&json!({ "value": 4 }))
    );
}

#[test]
fn two_plugins_writing_one_key_each_read_and_list_their_own_value() {
    let shelf = Arc::new(Memory::default());
    let mut notes = Rig::new(granted("tools/notes"), Some(&shelf));
    let mut board = Rig::new(granted("other/notes"), Some(&shelf));
    notes.act(&json!({ "write": ["settings", "notes"] }));
    board.act(&json!({ "write": ["settings", "board"] }));
    board.act(&json!({ "write": ["layout", "board"] }));
    assert_eq!(
        notes.act(&json!({ "read": "settings" })),
        ok(&json!({ "value": "notes" }))
    );
    assert_eq!(
        board.act(&json!({ "read": "settings" })),
        ok(&json!({ "value": "board" }))
    );
    assert_eq!(notes.act(&json!({ "list": true })), keys(&["settings"]));
    board.act(&json!({ "remove": "settings" }));
    assert_eq!(
        notes.act(&json!({ "read": "settings" })),
        ok(&json!({ "value": "notes" }))
    );
}

#[test]
fn a_hand_edited_value_is_what_the_plugin_reads_and_it_is_its_own_copy() {
    let shelf = Arc::new(Memory::default());
    shelf.seed("tools/notes", "seeded", "{ \"list\": [1] }\n");
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        rig.act(&json!({ "mutate": "seeded" })),
        ok(&json!({ "list": [1, 2], "added": true }))
    );
    assert_eq!(
        rig.act(&json!({ "read": "seeded" })),
        ok(&json!({ "value": { "list": [1] } }))
    );
    assert_eq!(rig.act(&json!({ "list": true })), keys(&["seeded"]));
}

#[test]
fn a_number_reads_back_exactly() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    rig.act(&json!({ "special": "sum" }));
    assert_eq!(
        rig.act(&json!({ "read": "kept" })),
        ok(&json!({ "value": 0.1 + 0.2 }))
    );
}

#[test]
fn a_value_json_cannot_represent_is_rejected_and_the_stored_value_is_kept() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    rig.act(&json!({ "write": ["kept", "before"] }));
    for (special, problem) in [
        ("function", "value is a function"),
        ("cyclic", "value.self refers to a node that contains it"),
        ("undefined", "value is undefined"),
        ("nested", "value.list[1] is undefined"),
        ("nan", "value is not a finite number"),
        ("infinite", "value.deep.x is not a finite number"),
        ("sparse", "value[1] is undefined"),
        ("date", "value is an instance of Date"),
        ("map", "value is an instance of Map"),
        ("symbol", "value is a symbol"),
    ] {
        assert_eq!(
            rig.act(&json!({ "special": special })),
            error(
                &format!("tx.storage.write cannot store the value: {problem}"),
                "TypeError"
            ),
            "{special}"
        );
    }
    assert_eq!(
        rig.act(&json!({ "read": "kept" })),
        ok(&json!({ "value": "before" }))
    );
    for member in ["read", "write", "remove"] {
        assert_eq!(
            rig.act(&json!({ "badKey": member })),
            error(
                &format!("tx.storage.{member} expects a string key"),
                "TypeError"
            )
        );
    }
}

#[test]
fn a_key_past_its_bound_is_refused_without_changing_anything() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    rig.act(&json!({ "write": ["history", "before"] }));
    let longest = "k".repeat(KEY_BOUND);
    assert_eq!(
        rig.act(&json!({ "write": [longest, 1] })),
        ok(&json!("written"))
    );
    let long = "k".repeat(KEY_BOUND + 1);
    assert_eq!(
        rig.act(&json!({ "write": [long, 1] })),
        error(&long_key(KEY_BOUND + 1), "Error")
    );
    let wide = "é".repeat(KEY_BOUND / 2 + 1);
    assert_eq!(
        rig.act(&json!({ "write": [wide, 1] })),
        error(&long_key(KEY_BOUND + 2), "Error")
    );
    assert_eq!(
        shelf.held("tools/notes"),
        Some(texts(&[("history", "\"before\""), (&longest, "1")]))
    );
}

#[test]
fn the_number_of_keys_and_the_total_are_bounded_and_a_removal_never_refused() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    shelf.reports(Some(Sizes {
        keys: KEYS_BOUND,
        total: 0,
        replaced: None,
    }));
    assert_eq!(
        rig.act(&json!({ "write": ["more", 1] })),
        error(&many_keys(), "Error")
    );
    shelf.reports(Some(Sizes {
        keys: KEYS_BOUND,
        total: 100,
        replaced: Some(10),
    }));
    assert_eq!(
        rig.act(&json!({ "write": ["held", 1] })),
        ok(&json!("written"))
    );
    shelf.reports(Some(Sizes {
        keys: 1,
        total: TOTAL_BOUND - 5,
        replaced: None,
    }));
    assert_eq!(
        rig.act(&json!({ "write": ["abcd", 1] })),
        ok(&json!("written"))
    );
    assert_eq!(
        rig.act(&json!({ "write": ["abcd", 12] })),
        error(&large_total(TOTAL_BOUND + 1, TOTAL_BOUND), "Error")
    );
    shelf.reports(Some(Sizes {
        keys: 1,
        total: TOTAL_BOUND + 50,
        replaced: Some(55),
    }));
    assert_eq!(
        rig.act(&json!({ "write": ["abcd", 1] })),
        ok(&json!("written"))
    );
    assert_eq!(rig.act(&json!({ "remove": "abcd" })), ok(&json!("removed")));
    assert_eq!(shelf.held("tools/notes"), Some(texts(&[("held", "1")])));
}

#[test]
fn a_write_is_measured_as_replacing_the_value_under_its_key() {
    assert_eq!(admit(4, 6, TOTAL_BOUND, Sizes::default()), Ok(()));
    let full = Sizes {
        keys: 2,
        total: TOTAL_BOUND,
        replaced: Some(10),
    };
    assert_eq!(admit(4, 6, TOTAL_BOUND, full), Ok(()));
    assert_eq!(
        admit(4, 7, TOTAL_BOUND, full),
        Err(large_total(TOTAL_BOUND + 1, TOTAL_BOUND))
    );
    let crowded = Sizes {
        keys: KEYS_BOUND,
        total: 0,
        replaced: None,
    };
    assert_eq!(admit(1, 1, TOTAL_BOUND, crowded), Err(many_keys()));
    assert_eq!(
        admit(
            1,
            1,
            TOTAL_BOUND,
            Sizes {
                keys: KEYS_BOUND - 1,
                ..crowded
            }
        ),
        Ok(())
    );
    assert_eq!(
        admit(usize::MAX, usize::MAX, TOTAL_BOUND, Sizes::default()),
        Err(large_total(u64::MAX, TOTAL_BOUND))
    );
}

#[test]
fn a_failing_store_rejects_the_call_and_later_calls_proceed() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    shelf.breaks(Some("the disk is full"));
    for order in [
        json!({ "read": "k" }),
        json!({ "write": ["k", 1] }),
        json!({ "remove": "k" }),
        json!({ "list": true }),
    ] {
        assert_eq!(
            rig.act(&order),
            error("tx.storage failed: the disk is full", "Error")
        );
    }
    shelf.breaks(None);
    assert_eq!(
        rig.act(&json!({ "write": ["k", 1] })),
        ok(&json!("written"))
    );
    assert_eq!(rig.act(&json!({ "read": "k" })), ok(&json!({ "value": 1 })));
}

fn every_member() -> [Value; 5] {
    [
        json!({ "read": "k" }),
        json!({ "write": ["k", 1] }),
        json!({ "remove": "k" }),
        json!({ "list": true }),
        json!({ "list": "k" }),
    ]
}

#[test]
fn an_unapproved_plugin_stores_and_lists_nothing() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(Grant::default(), Some(&shelf));
    let refused = error(
        "tx.storage is refused: the plugin has not declared the storage capability, or it was not approved",
        "Error",
    );
    for order in every_member() {
        assert_eq!(rig.act(&order), refused);
        assert_eq!(rig.command(&order)["error"], refused["error"]);
    }
    assert_eq!(shelf.calls(), 0);
    assert!(shelf.scopes.lock().expect("the scopes").is_empty());
}

#[test]
fn an_engine_without_a_store_does_not_provide_storage() {
    let mut rig = Rig::new(granted("tools/notes"), None);
    for order in every_member() {
        assert_eq!(
            rig.act(&order),
            error(
                "tx.storage is refused: this target does not provide the storage capability",
                "Error"
            )
        );
    }
}

#[test]
fn a_store_that_reports_itself_absent_refuses_every_member() {
    let shelf = Arc::new(Memory::default());
    *shelf.absent.lock().expect("the switch") = Some(String::from(
        "this browser offers no IndexedDB to keep values in",
    ));
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    for order in every_member() {
        assert_eq!(
            rig.act(&order),
            error(
                "tx.storage is refused: this target does not provide the storage capability: this browser offers no IndexedDB to keep values in",
                "Error"
            )
        );
    }
    assert_eq!(shelf.calls(), 0);
}

#[test]
fn a_key_or_prefix_with_an_unpaired_surrogate_is_refused_before_the_store() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    for (member, what) in [
        ("read", "key"),
        ("write", "key"),
        ("remove", "key"),
        ("list", "prefix"),
    ] {
        let refused = error(
            &format!(
                "tx.storage.{member} is refused: the {what} contains an unpaired UTF-16 surrogate"
            ),
            "Error",
        );
        assert_eq!(rig.act(&json!({ "unpaired": member })), refused);
        assert_eq!(
            rig.command(&json!({ "unpaired": member }))["error"],
            refused["error"]
        );
    }
    assert_eq!(shelf.calls(), 0);
    assert!(shelf.scopes.lock().expect("the scopes").is_empty());
}

#[test]
fn a_bad_key_or_prefix_is_refused_before_the_store_is_looked_for() {
    let shelf = Arc::new(Memory::default());
    *shelf.absent.lock().expect("the switch") = Some(String::from(
        "this browser offers no IndexedDB to keep values in",
    ));
    for store in [Some(&shelf), None] {
        let mut rig = Rig::new(granted("tools/notes"), store);
        for (member, what) in [
            ("read", "key"),
            ("write", "key"),
            ("remove", "key"),
            ("list", "prefix"),
        ] {
            assert_eq!(
                rig.act(&json!({ "unpaired": member })),
                error(
                    &format!(
                        "tx.storage.{member} is refused: the {what} contains an unpaired UTF-16 surrogate"
                    ),
                    "Error",
                )
            );
        }
        assert_eq!(
            rig.act(&json!({ "write": ["k".repeat(KEY_BOUND + 1), 1] })),
            error(&long_key(KEY_BOUND + 1), "Error")
        );
    }
    assert_eq!(shelf.calls(), 0);
}

#[test]
fn a_value_holding_an_unpaired_surrogate_reads_back_exactly() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        rig.act(&json!({ "surrogateValue": true })),
        ok(&json!({ "same": true, "unit": 0xdc00, "named": 0xd83d }))
    );
    assert_eq!(
        shelf.held("tools/notes"),
        Some(texts(&[(
            "k",
            r#"{"list":["\udc00x",{"\ud83d":"z\ud800"}],"pair":"😀"}"#
        )]))
    );
}

#[test]
fn a_request_tx_did_not_form_is_malformed() {
    let shelf = Memory::default();
    let gate = Gate::new(granted("tools/notes"), Target::Desktop);
    for json in [
        "not json",
        "{}",
        r#"{"op": "read"}"#,
        r#"{"op": "read", "key": 1}"#,
        r#"{"op": "read", "key": "k", "value": 1}"#,
        r#"{"op": "read", "key": "k", "prefix": "p"}"#,
        r#"{"op": "write", "key": "k"}"#,
        r#"{"op": "remove", "key": "k", "value": 1}"#,
        r#"{"op": "list", "key": "k"}"#,
        r#"{"op": "list", "prefix": 1}"#,
        r#"{"op": "list", "value": 1}"#,
        r#"{"op": "move", "key": "k"}"#,
    ] {
        assert_eq!(
            block_on(stored(&gate, Some(&shelf), json)),
            Err(String::from("the plugin's storage request is malformed")),
            "{json}"
        );
    }
    assert_eq!(shelf.calls(), 0);
}

#[test]
fn a_value_too_deep_for_the_isolate_to_parse_rejects_the_read_and_the_plugin_continues() {
    let shelf = Arc::new(Memory::default());
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    shelf.seed("tools/notes", "shallow", "[1]");
    shelf.seed("tools/notes", "deep", &deep);
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        rig.act(&json!({ "nested": "deep" })),
        error("Maximum call stack size exceeded", "RangeError")
    );
    assert_eq!(rig.act(&json!({ "nested": "shallow" })), ok(&json!(true)));
}

#[test]
fn only_a_write_or_a_removal_alters_what_is_stored() {
    assert!(alters(r#"{"op":"write","key":"draft","value":"saved"}"#));
    assert!(alters(r#"{"op":"remove","key":"draft"}"#));
    assert!(!alters(r#"{"op":"read","key":"draft"}"#));
    assert!(!alters(r#"{"op":"list"}"#));
    assert!(!alters(r#"{"op":"write"}"#));
}

#[test]
fn a_later_run_reads_an_old_value_and_can_grow_it_past_four_mib() {
    let shelf = Arc::new(Memory::default());
    let length = 4 * 1024 * 1024 - 2;
    shelf.seed(
        "tools/notes",
        "history",
        &format!("\"{}\"", "x".repeat(length)),
    );
    let mut rig = Rig::new(
        Grant {
            storage_bounds: StorageBounds {
                value: 8 * 1024 * 1024,
                ..StorageBounds::default()
            },
            ..granted("tools/notes")
        },
        Some(&shelf),
    );
    assert_eq!(rig.act(&json!({ "length": "history" })), ok(&json!(length)));
    assert_eq!(
        rig.act(&json!({ "fill": length + 1, "key": "history" })),
        ok(&json!("written"))
    );
    assert_eq!(
        rig.act(&json!({ "length": "history" })),
        ok(&json!(length + 1))
    );
}

#[test]
fn a_full_value_survives_a_replacement_one_byte_over_the_bound() {
    let bound = 128 * 1024 * 1024;
    let shelf = Arc::new(Memory::default());
    let grant = Grant {
        storage_bounds: StorageBounds {
            value: 128 * 1024 * 1024,
            total: 512 * 1024 * 1024,
        },
        memory: Some(512 * 1024 * 1024),
        ..granted("tools/notes")
    };
    let limits = Limits {
        time: Duration::from_secs(60),
        ..Limits::default()
    };
    let mut rig = Rig::with_limits(grant, Some(&shelf), limits);
    assert_eq!(
        rig.act(&json!({ "fill": bound - 2 })),
        ok(&json!("written"))
    );
    assert_eq!(
        rig.act(&json!({ "fill": bound - 1 })),
        error(&large_value(bound + 1, bound), "Error")
    );
    assert_eq!(rig.act(&json!({ "length": "kept" })), ok(&json!(bound - 2)));
}

#[test]
fn a_lower_storage_bound_changes_writes_but_keeps_existing_data_accessible() {
    let shelf = Arc::new(Memory::default());
    shelf.seed(
        "tools/notes",
        "history",
        &format!("\"{}\"", "x".repeat(1024 * 1024)),
    );
    let grant = Grant {
        storage_bounds: StorageBounds {
            value: 1024 * 1024,
            total: 2 * 1024 * 1024,
        },
        ..granted("tools/notes")
    };
    let mut rig = Rig::new(grant, Some(&shelf));
    assert_eq!(
        rig.act(&json!({ "length": "history" })),
        ok(&json!(1024 * 1024))
    );
    assert_eq!(rig.act(&json!({ "list": true })), keys(&["history"]));
    assert_eq!(
        rig.act(&json!({ "fill": 1024 * 1024 - 1 })),
        error(&large_value(1024 * 1024 + 1, 1024 * 1024), "Error")
    );
    shelf.reports(Some(Sizes {
        keys: 1,
        total: 2 * 1024 * 1024,
        replaced: None,
    }));
    assert_eq!(
        rig.act(&json!({ "write": ["k", 1] })),
        error(&large_total(2 * 1024 * 1024 + 2, 2 * 1024 * 1024), "Error")
    );
    assert_eq!(
        rig.act(&json!({ "remove": "history" })),
        ok(&json!("removed"))
    );

    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        rig.act(&json!({ "fill": 4 * 1024 * 1024 - 1 })),
        error(&large_value(4 * 1024 * 1024 + 1, 4 * 1024 * 1024), "Error")
    );
}
