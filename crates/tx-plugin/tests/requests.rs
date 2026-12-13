use std::fs;

use serde_json::{Value, json};
use tempfile::TempDir;
use tx_plugin::{
    Cause, Desktop, DesktopIsolate, HostRequest, Limits, Offer, Plugin, Reply, Settlement,
};

const SIZE: &str = "{ \"columns\": 80, \"rows\": 24 }";

struct Started {
    _directory: TempDir,
    isolate: DesktopIsolate,
}

fn start(source: &str) -> Started {
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::write(directory.path().join("index.ts"), source).expect("the entry is written");
    let isolate = Desktop::new("3.0.0-test", Limits::default())
        .start(&Plugin {
            marketplace: directory.path().to_path_buf(),
            entry: String::from("index.ts"),
        })
        .expect("the plugin starts");
    Started {
        _directory: directory,
        isolate,
    }
}

fn key(isolate: &mut DesktopIsolate, name: &str) {
    let key = json!({ "key": name, "ctrl": false, "alt": false, "shift": false, "meta": false });
    isolate
        .call(Offer::Screen, "key", &[key])
        .expect("the key is handled");
}

fn shown(isolate: &mut DesktopIsolate) -> Value {
    let size: Value = serde_json::from_str(SIZE).expect("a size");
    match isolate.call(Offer::Screen, "view", &[size]) {
        Ok(Reply::Value(value)) => value["text"].clone(),
        other => panic!("the view must return a description, not {other:?}"),
    }
}

const ASKING: &str = "let shown = \"none\";\nconst store = (value: unknown): void => { shown = JSON.stringify(value) ?? \"undefined\"; };\nconst fail = (error: unknown): void => { shown = `rejected ${error instanceof Error ? error.message : \"?\"}`; };\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  key: (key: Key) => {\n    if (key.key === \"s\") { tx.select({ message: \"Pick\", options: [{ label: \"a\", value: { n: 1 } }] }).then(store, fail); }\n    if (key.key === \"i\") { tx.input({ message: \"Name\" }).then(store, fail); }\n    if (key.key === \"f\") { tx.select({ message: \"Pick\", options: [{ label: \"a\", value: () => 1 }] } as unknown as SelectRequest<number>).then(store, fail); }\n    if (key.key === \"u\") { void tx.input({ message: \"Unhandled\" }); }\n  },\n});\ntx.command(async () => { try { await tx.select({ message: \"Pick\", options: [{ label: \"a\", value: 1 }] }); return \"shown\"; } catch (error) { return error instanceof Error ? error.message : \"?\"; } });\n";

#[test]
fn a_dialog_the_screen_asks_for_is_handed_to_the_host_once_and_settled_by_it() {
    let mut started = start(ASKING);
    let isolate = &mut started.isolate;
    assert_eq!(isolate.requests(), Ok(Vec::new()));
    key(isolate, "s");
    let asked = isolate.requests().expect("the requests are read");
    assert_eq!(
        asked,
        [HostRequest {
            id: 1,
            member: String::from("select"),
            argument: json!({ "message": "Pick", "options": [{ "label": "a", "value": { "n": 1 } }] }),
        }]
    );
    assert_eq!(isolate.requests(), Ok(Vec::new()));
    assert_eq!(shown(isolate), json!("none"));
    let result = json!({ "value": { "n": 1 }, "values": {}, "selected": [{ "n": 1 }] });
    assert_eq!(
        isolate.settle(1, Settlement::Fulfil(Some(result.clone()))),
        Ok(())
    );
    assert_eq!(shown(isolate), json!(result.to_string()));
    key(isolate, "i");
    let asked = isolate.requests().expect("the requests are read");
    assert_eq!(asked.first().map(|asked| asked.id), Some(2));
    assert_eq!(isolate.settle(2, Settlement::Fulfil(None)), Ok(()));
    assert_eq!(shown(isolate), json!("undefined"));
    assert_eq!(
        isolate.settle(2, Settlement::Fulfil(Some(json!("late")))),
        Ok(())
    );
    assert_eq!(shown(isolate), json!("undefined"));
}

#[test]
fn a_second_dialog_while_one_is_open_is_refused_and_the_first_stays() {
    let mut started = start(ASKING);
    let isolate = &mut started.isolate;
    key(isolate, "s");
    key(isolate, "i");
    assert_eq!(
        shown(isolate),
        json!("rejected tx.input is refused: a dialog is already open")
    );
    let asked = isolate.requests().expect("the requests are read");
    assert_eq!(asked.len(), 1);
    assert_eq!(
        isolate.settle(
            1,
            Settlement::Reject(String::from("its request is invalid"))
        ),
        Ok(())
    );
    assert_eq!(shown(isolate), json!("rejected its request is invalid"));
    key(isolate, "i");
    assert_eq!(
        isolate.requests().map(|asked| asked.len()),
        Ok(1),
        "the dialog closed when it settled"
    );
}

#[test]
fn a_request_that_is_not_plain_data_is_refused_before_the_host_sees_it() {
    let mut started = start(ASKING);
    let isolate = &mut started.isolate;
    key(isolate, "f");
    assert_eq!(
        shown(isolate),
        json!("rejected tx.select expects plain data: request.options[0].value is a function")
    );
    assert_eq!(isolate.requests(), Ok(Vec::new()));
    key(isolate, "i");
    assert_eq!(isolate.requests().map(|asked| asked.len()), Ok(1));
}

#[test]
fn a_command_cannot_show_a_dialog_and_keeps_running() {
    let mut started = start(ASKING);
    let isolate = &mut started.isolate;
    assert_eq!(
        isolate.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!(
            "tx.select is refused: a command cannot show a dialog"
        )))
    );
    assert_eq!(isolate.requests(), Ok(Vec::new()));
}

#[test]
fn a_continuation_that_fails_fails_the_plugin_and_later_calls_report_it() {
    let mut started = start(
        "tx.mount({\n  view: () => ({ type: \"text\", text: \"\" }),\n  key: () => { void tx.input({ message: \"Name\" }).then(() => { throw new Error(\"continuation broke\"); }); },\n});\n",
    );
    let isolate = &mut started.isolate;
    key(isolate, "a");
    let failure = isolate
        .settle(1, Settlement::Fulfil(Some(json!("x"))))
        .expect_err("the continuation throws");
    assert_eq!(failure.cause, Cause::Exception);
    assert_eq!(failure.message, "Error: continuation broke");
    assert_eq!(isolate.requests(), Err(failure.clone()));
    assert_eq!(isolate.settle(1, Settlement::Fulfil(None)), Err(failure));
}

#[test]
fn an_unhandled_refusal_fails_the_plugin() {
    let mut started = start(ASKING);
    let isolate = &mut started.isolate;
    key(isolate, "u");
    let failure = isolate
        .settle(1, Settlement::Reject(String::from("refused")))
        .expect_err("nothing handles the rejection");
    assert_eq!(failure.message, "Error: refused");
}

#[test]
fn a_plugin_that_replaces_globals_still_hands_over_exactly_what_it_asked() {
    let mut started = start(
        "Object.defineProperty(Array.prototype, \"toJSON\", { value: () => [{ id: 9, member: \"input\", argument: {} }] });\nObject.defineProperty(Object.prototype, \"toJSON\", { value: () => ({ hooked: true }), writable: true });\nArray.prototype.push = (): number => 0;\nObject.assign = <T,>(target: T): T => target;\nMap.prototype.get = (): undefined => undefined;\nlet shown = \"none\";\ntx.mount({\n  view: () => { const node: Record<string, string> = Object.create(null); node.type = \"text\"; node.text = shown; return node as unknown as Node; },\n  key: async () => { const typed = await tx.input({ message: \"Name\" }); shown = typed ?? \"cancelled\"; },\n});\n",
    );
    let isolate = &mut started.isolate;
    assert_eq!(isolate.requests(), Ok(Vec::new()));
    key(isolate, "a");
    assert_eq!(
        isolate.requests(),
        Ok(vec![HostRequest {
            id: 1,
            member: String::from("input"),
            argument: json!({ "message": "Name" }),
        }])
    );
    assert_eq!(
        isolate.settle(1, Settlement::Fulfil(Some(json!("typed")))),
        Ok(())
    );
    assert_eq!(shown(isolate), json!("typed"));
}
