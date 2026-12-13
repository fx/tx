use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    rc::Rc,
    sync::{Arc, Mutex, mpsc},
};

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Change, Desktop, DesktopIsolate, Ending, Entry, Gate, Grant, Invocation, Limits, Name, Offer,
    Plugin, Reply, STORAGE_BOUND, Shelf, Streams, Target, Terminal, kept, oversized_storage,
    rewritten, stored, stored_size,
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
let result: unknown = null;
const act = (order: any): Promise<unknown> => {
  if (order.read !== undefined) {
    return tx.storage.read(order.read).then((value) => value === undefined ? { absent: true } : { value });
  }
  if (order.write !== undefined) return tx.storage.write(order.write[0], order.write[1]).then((done) => done === undefined ? "written" : done);
  if (order.special !== undefined) return tx.storage.write("kept", special[order.special]()).then(() => "written");
  if (order.fill !== undefined) return tx.storage.write("kept", "x".repeat(order.fill)).then(() => "written");
  if (order.remove !== undefined) return tx.storage.remove(order.remove).then((done) => done === undefined ? "removed" : done);
  if (order.badKey !== undefined) return (tx.storage as any)[order.badKey](5, 1);
  if (order.unpaired !== undefined) {
    const value = { list: ["\udc00x", { "\ud83d": "z\ud800" }], pair: "\ud83d\ude00" };
    return tx.storage.write("k\ud800", value)
      .then(() => Promise.all([tx.storage.read("k\ud800"), tx.storage.read("k\ud801"), tx.storage.read("k")]))
      .then(([back, other, plain]: any[]) => ({
        same: JSON.stringify(back) === JSON.stringify(value),
        unit: back.list[0].charCodeAt(0),
        named: Object.keys(back.list[1])[0].charCodeAt(0),
        others: [other, plain].every((read) => read === undefined),
      }));
  }
  if (order.unpairedRead !== undefined) {
    return tx.storage.read("k\ud800").then((back) => JSON.stringify(back));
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

#[derive(Default)]
struct Memory {
    entries: Mutex<HashMap<String, Entry>>,
    broken: Mutex<Option<String>>,
}

impl Memory {
    fn held(&self, scope: &str) -> Option<Value> {
        self.entries
            .lock()
            .expect("the entries")
            .get(scope)
            .map(|entry| serde_json::from_str(&entry.compact()).expect("JSON"))
    }

    fn seed(&self, scope: &str, entry: &Value) {
        let entry = Entry::parse(&entry.to_string())
            .expect("JSON")
            .expect("an object");
        self.entries
            .lock()
            .expect("the entries")
            .insert(scope.to_owned(), entry);
    }

    fn breaks(&self, reason: Option<&str>) {
        *self.broken.lock().expect("the switch") = reason.map(str::to_owned);
    }

    fn working(&self) -> Result<(), String> {
        self.broken
            .lock()
            .expect("the switch")
            .clone()
            .map_or(Ok(()), Err)
    }
}

impl Shelf for Memory {
    fn entry(&self, scope: &str) -> Result<Entry, String> {
        self.working()?;
        Ok(self
            .entries
            .lock()
            .expect("the entries")
            .get(scope)
            .cloned()
            .unwrap_or_default())
    }

    fn change(&self, scope: &str, change: Change<'_>) -> Result<(), String> {
        let mut entry = self.entry(scope)?;
        if change(&mut entry) {
            self.entries
                .lock()
                .expect("the entries")
                .insert(scope.to_owned(), entry);
        }
        Ok(())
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
        let market = tempfile::tempdir().expect("a temporary directory");
        fs::write(market.path().join("index.ts"), SCREEN).expect("the entry is written");
        let (wake, woken) = mpsc::channel();
        let mut engine = Desktop::new("3.0.0-test", Limits::default()).serving(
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
                entry: String::from("index.ts"),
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

#[test]
fn a_value_is_read_written_and_removed_under_its_key() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        rig.act(&json!({ "read": "settings" })),
        ok(&json!({ "absent": true }))
    );
    let settings = json!({ "pageSize": 40, "list": [1, "two", null, true], "nested": {} });
    assert_eq!(
        rig.act(&json!({ "write": ["settings", settings] })),
        ok(&json!("written"))
    );
    assert_eq!(
        rig.act(&json!({ "read": "settings" })),
        ok(&json!({ "value": settings }))
    );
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
    assert_eq!(
        rig.act(&json!({ "read": "settings" })),
        ok(&json!({ "absent": true }))
    );
    assert_eq!(
        rig.act(&json!({ "remove": "settings" })),
        ok(&json!("removed"))
    );
    assert_eq!(shelf.held("tools/notes"), Some(json!({})));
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
    assert_eq!(
        rig.act(&json!({ "read": "a" })),
        ok(&json!({ "absent": true }))
    );
    assert_eq!(
        rig.act(&json!({ "read": " a" })),
        ok(&json!({ "value": " a" }))
    );
    assert_eq!(
        shelf
            .held("tools/notes")
            .map(|entry| entry.as_object().map(serde_json::Map::len)),
        Some(Some(8))
    );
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
fn two_plugins_writing_one_key_each_read_their_own_value() {
    let shelf = Arc::new(Memory::default());
    let mut notes = Rig::new(granted("tools/notes"), Some(&shelf));
    let mut board = Rig::new(granted("other/notes"), Some(&shelf));
    notes.act(&json!({ "write": ["settings", "notes"] }));
    board.act(&json!({ "write": ["settings", "board"] }));
    assert_eq!(
        notes.act(&json!({ "read": "settings" })),
        ok(&json!({ "value": "notes" }))
    );
    assert_eq!(
        board.act(&json!({ "read": "settings" })),
        ok(&json!({ "value": "board" }))
    );
    board.act(&json!({ "remove": "settings" }));
    assert_eq!(
        notes.act(&json!({ "read": "settings" })),
        ok(&json!({ "value": "notes" }))
    );
}

#[test]
fn a_hand_edited_value_is_what_the_plugin_reads_and_it_is_its_own_copy() {
    let shelf = Arc::new(Memory::default());
    shelf.seed("tools/notes", &json!({ "seeded": { "list": [1] } }));
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        rig.act(&json!({ "mutate": "seeded" })),
        ok(&json!({ "list": [1, 2], "added": true }))
    );
    assert_eq!(
        rig.act(&json!({ "read": "seeded" })),
        ok(&json!({ "value": { "list": [1] } }))
    );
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
fn a_write_past_the_bound_is_rejected_without_changing_anything() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    let mut empty = Entry::default();
    empty.set(Name::of("kept"), String::from("\"\""));
    let framing = stored_size(&empty);
    assert_eq!(
        rig.act(&json!({ "fill": STORAGE_BOUND - framing })),
        ok(&json!("written"))
    );
    let full = shelf.held("tools/notes");
    assert_eq!(
        rig.act(&json!({ "fill": STORAGE_BOUND - framing + 1 })),
        error(&oversized_storage(), "Error")
    );
    assert_eq!(shelf.held("tools/notes"), full);
    assert_eq!(
        rig.act(&json!({ "write": ["more", 1] })),
        error(&oversized_storage(), "Error")
    );
    assert_eq!(rig.act(&json!({ "remove": "kept" })), ok(&json!("removed")));
    assert_eq!(
        rig.act(&json!({ "write": ["more", 1] })),
        ok(&json!("written"))
    );
}

#[test]
fn a_failing_store_rejects_the_call_and_later_calls_proceed() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    shelf.breaks(Some("the document is not valid JSON"));
    for order in [
        json!({ "read": "k" }),
        json!({ "write": ["k", 1] }),
        json!({ "remove": "k" }),
    ] {
        assert_eq!(
            rig.act(&order),
            error("tx.storage failed: the document is not valid JSON", "Error")
        );
    }
    shelf.breaks(None);
    assert_eq!(
        rig.act(&json!({ "write": ["k", 1] })),
        ok(&json!("written"))
    );
    assert_eq!(rig.act(&json!({ "read": "k" })), ok(&json!({ "value": 1 })));
}

#[test]
fn an_unapproved_plugin_stores_nothing() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(Grant::default(), Some(&shelf));
    let refused = error(
        "tx.storage is refused: the plugin has not declared the storage capability, or it was not approved",
        "Error",
    );
    for order in [
        json!({ "read": "k" }),
        json!({ "write": ["k", 1] }),
        json!({ "remove": "k" }),
    ] {
        assert_eq!(rig.act(&order), refused);
        assert_eq!(rig.command(&order)["error"], refused["error"]);
    }
    assert!(shelf.entries.lock().expect("the entries").is_empty());
}

#[test]
fn an_engine_without_a_store_does_not_provide_storage() {
    let mut rig = Rig::new(granted("tools/notes"), None);
    assert_eq!(
        rig.act(&json!({ "read": "k" })),
        error(
            "tx.storage is refused: this target does not provide the storage capability",
            "Error"
        )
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
        r#"{"op": "write", "key": "k"}"#,
        r#"{"op": "remove", "key": "k", "value": 1}"#,
        r#"{"op": "list", "key": "k"}"#,
    ] {
        assert_eq!(
            stored(&gate, Some(&shelf), json),
            Err(String::from("the plugin's storage request is malformed")),
            "{json}"
        );
    }
    assert!(shelf.entries.lock().expect("the entries").is_empty());
}

#[test]
fn browser_text_is_an_object_or_absent() {
    assert_eq!(kept(None), Ok(Entry::default()));
    assert_eq!(
        kept(Some(r#"{"k": 1, "\ud800": "\udc00"}"#)).map(|entry| entry.compact()),
        Ok(String::from(r#"{"k":1,"\ud800":"\udc00"}"#))
    );
    for text in ["[]", "1", "not json"] {
        assert_eq!(
            kept(Some(text)),
            Err(String::from(
                "the values this browser keeps for the plugin are not a JSON object"
            ))
        );
    }
    let mut add = |entry: &mut Entry| {
        entry.set(Name::of("k"), String::from("2"));
        true
    };
    assert_eq!(
        rewritten(Some(r#"{"j": 1}"#), &mut add),
        Ok(Some(String::from(r#"{"j":1,"k":2}"#)))
    );
    assert_eq!(rewritten(None, &mut |_| false), Ok(None));
    assert!(rewritten(Some("[]"), &mut |_| true).is_err());
}

#[test]
fn a_key_or_value_holding_an_unpaired_surrogate_reads_back_exactly() {
    let shelf = Arc::new(Memory::default());
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        rig.act(&json!({ "unpaired": true })),
        ok(&json!({ "same": true, "unit": 0xdc00, "named": 0xd83d, "others": true }))
    );
    drop(rig);
    let mut later = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        later.command(&json!({ "unpairedRead": true })),
        ok(&json!(
            r#"{"list":["\udc00x",{"\ud83d":"z\ud800"}],"pair":"😀"}"#
        ))
    );
}

#[test]
fn a_value_too_deep_for_the_isolate_to_parse_rejects_the_read_and_the_plugin_continues() {
    let shelf = Arc::new(Memory::default());
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    shelf.seed("tools/notes", &json!({ "shallow": [1] }));
    shelf
        .change("tools/notes", &mut |entry| {
            entry.set(Name::of("deep"), deep.clone());
            true
        })
        .expect("the entry is seeded");
    let mut rig = Rig::new(granted("tools/notes"), Some(&shelf));
    assert_eq!(
        rig.act(&json!({ "nested": "deep" })),
        error("Maximum call stack size exceeded", "RangeError")
    );
    assert_eq!(rig.act(&json!({ "nested": "shallow" })), ok(&json!(true)));
}
