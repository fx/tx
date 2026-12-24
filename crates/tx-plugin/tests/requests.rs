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
            entry: Some(String::from("index.ts")),
            grant: tx_plugin::Grant::default(),
            ..Plugin::default()
        })
        .expect("the plugin starts");
    Started {
        _directory: directory,
        isolate,
    }
}

fn showing(source: &str) -> Started {
    let mut started = start(source);
    assert_eq!(started.isolate.show(true), Ok(()));
    started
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
    let mut started = showing(ASKING);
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
    let mut started = showing(ASKING);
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
    let mut started = showing(ASKING);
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
fn the_screen_a_command_hands_over_to_may_show_a_dialog() {
    let mut started = start(ASKING);
    let isolate = &mut started.isolate;
    assert_eq!(
        isolate.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!(
            "tx.select is refused: a command cannot show a dialog"
        )))
    );
    assert_eq!(isolate.show(true), Ok(()));
    key(isolate, "i");
    assert_eq!(
        isolate
            .requests()
            .map(|asked| asked.into_iter().map(|request| request.member).collect()),
        Ok(vec![String::from("input")])
    );
}

#[test]
fn a_continuation_that_fails_fails_the_plugin_and_later_calls_report_it() {
    let mut started = showing(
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
    assert_eq!(isolate.show(true), Err(failure.clone()));
    assert_eq!(isolate.settle(1, Settlement::Fulfil(None)), Err(failure));
}

#[test]
fn an_unhandled_refusal_fails_the_plugin() {
    let mut started = showing(ASKING);
    let isolate = &mut started.isolate;
    key(isolate, "u");
    let failure = isolate
        .settle(1, Settlement::Reject(String::from("refused")))
        .expect_err("nothing handles the rejection");
    assert_eq!(failure.message, "Error: refused");
}

#[test]
fn a_plugin_that_replaces_globals_still_hands_over_exactly_what_it_asked() {
    let mut started = showing(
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

const EVALUATING: &str = "Object.defineProperty(Object.prototype, \"showing\", { value: true });\nlet seen = \"none\";\nconst note = (error: unknown): void => { seen = error instanceof Error ? error.message : \"?\"; };\ntx.mount({ view: () => ({ type: \"text\", text: seen }) });\ntx.select({ message: \"Pick\", options: [{ label: \"a\", value: 1 }] }).then(() => { seen = \"shown\"; }, note);\n";

#[test]
fn a_dialog_asked_for_while_the_entry_module_evaluates_is_refused() {
    let mut started = start(EVALUATING);
    let isolate = &mut started.isolate;
    assert_eq!(isolate.requests(), Ok(Vec::new()));
    assert_eq!(isolate.show(true), Ok(()));
    assert_eq!(
        shown(isolate),
        json!("tx.select is refused: the plugin's screen is not being shown")
    );
    assert_eq!(isolate.requests(), Ok(Vec::new()));
}

#[test]
fn a_plugin_that_offers_no_screen_cannot_show_a_dialog() {
    let mut started = start(
        "let seen = \"none\";\ntx.input({ message: \"Name\" }).then(() => { seen = \"shown\"; }, (error: unknown) => { seen = error instanceof Error ? error.message : \"?\"; });\ntx.command(() => seen);\n",
    );
    let isolate = &mut started.isolate;
    assert_eq!(isolate.show(true), Ok(()));
    assert_eq!(
        isolate.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!(
            "tx.input is refused: the plugin offers no screen"
        )))
    );
    assert_eq!(isolate.requests(), Ok(Vec::new()));
}

#[test]
fn a_command_cannot_show_a_dialog_from_its_first_line_or_its_continuations() {
    let mut started = showing(
        "tx.mount({ view: () => ({ type: \"text\", text: \"\" }) });\ntx.command(async () => {\n  const reasons: string[] = [];\n  const note = (error: unknown): void => { reasons.push(error instanceof Error ? error.message : \"?\"); };\n  const first = tx.select({ message: \"Pick\", options: [{ label: \"a\", value: 1 }] });\n  await first.then(undefined, note);\n  await Promise.resolve();\n  await tx.input({ message: \"Name\" }).then(undefined, note);\n  return reasons;\n});\n",
    );
    let isolate = &mut started.isolate;
    assert_eq!(
        isolate.call(Offer::Command, "", &[]),
        Ok(Reply::Value(json!([
            "tx.select is refused: a command cannot show a dialog",
            "tx.input is refused: a command cannot show a dialog",
        ])))
    );
    assert_eq!(isolate.requests(), Ok(Vec::new()));
}

#[test]
fn a_shown_screen_asks_from_its_handlers_and_their_continuations_until_it_is_hidden() {
    let mut started = start(
        "let seen = \"none\";\nconst note = (error: unknown): void => { seen = error instanceof Error ? error.message : \"?\"; };\ntx.mount({\n  view: () => ({ type: \"text\", text: seen }),\n  key: async () => {\n    try {\n      const first = await tx.input({ message: \"First\" });\n      const second = await tx.input({ message: `after ${first ?? \"nothing\"}` });\n      seen = second ?? \"cancelled\";\n    } catch (error) { note(error); }\n  },\n});\n",
    );
    let isolate = &mut started.isolate;
    key(isolate, "a");
    assert_eq!(isolate.requests(), Ok(Vec::new()));
    assert_eq!(
        shown(isolate),
        json!("tx.input is refused: the plugin's screen is not being shown")
    );
    assert_eq!(isolate.show(true), Ok(()));
    key(isolate, "a");
    let asked = isolate.requests().expect("the requests are read");
    assert_eq!(
        asked
            .iter()
            .map(|asked| asked.argument.clone())
            .collect::<Vec<_>>(),
        [json!({ "message": "First" })]
    );
    assert_eq!(
        isolate.settle(asked[0].id, Settlement::Fulfil(Some(json!("one")))),
        Ok(())
    );
    let asked = isolate.requests().expect("the continuation asks again");
    assert_eq!(
        asked
            .iter()
            .map(|asked| asked.argument.clone())
            .collect::<Vec<_>>(),
        [json!({ "message": "after one" })]
    );
    assert_eq!(
        isolate.settle(asked[0].id, Settlement::Fulfil(Some(json!("two")))),
        Ok(())
    );
    assert_eq!(shown(isolate), json!("two"));
    assert_eq!(isolate.show(false), Ok(()));
    key(isolate, "a");
    assert_eq!(isolate.requests(), Ok(Vec::new()));
    assert_eq!(
        shown(isolate),
        json!("tx.input is refused: the plugin's screen is not being shown")
    );
}

const REENTRANT: &str = "const notes: string[] = [];\nconst note = (label: string) => (outcome: unknown): void => { notes.push(`${label} ${outcome instanceof Error ? outcome.message : JSON.stringify(outcome) ?? \"undefined\"}`); };\nconst inner = (): void => { tx.select({ message: \"Inner\", options: [{ label: \"b\", value: 2 }] }).then(note(\"inner\"), note(\"inner\")); };\ntx.mount({\n  view: () => ({ type: \"text\", text: notes.join(\" | \") }),\n  key: (key: Key) => {\n    if (key.key === \"g\") { tx.select({ get message() { inner(); return \"Outer\"; }, options: [{ label: \"a\", value: 1 }] }).then(note(\"outer\"), note(\"outer\")); }\n    if (key.key === \"t\") { tx.input({ get message(): string { throw new Error(\"getter broke\"); } }).then(note(\"thrown\"), note(\"thrown\")); }\n    if (key.key === \"i\") { tx.input({ message: \"Later\" }).then(note(\"later\"), note(\"later\")); }\n  },\n});\n";

#[test]
fn a_dialog_asked_for_while_a_request_is_copied_is_refused_and_the_first_is_kept() {
    let mut started = showing(REENTRANT);
    let isolate = &mut started.isolate;
    key(isolate, "g");
    assert_eq!(
        isolate.requests(),
        Ok(vec![HostRequest {
            id: 1,
            member: String::from("select"),
            argument: json!({ "message": "Outer", "options": [{ "label": "a", "value": 1 }] }),
        }])
    );
    assert_eq!(
        shown(isolate),
        json!("inner tx.select is refused: a dialog is already open")
    );
    let result = json!({ "selected": [1], "value": 1, "values": {} });
    assert_eq!(isolate.settle(1, Settlement::Fulfil(Some(result))), Ok(()));
    assert_eq!(
        shown(isolate),
        json!(
            "inner tx.select is refused: a dialog is already open | outer {\"selected\":[1],\"value\":1,\"values\":{}}"
        )
    );
    assert_eq!(isolate.requests(), Ok(Vec::new()));
}

#[test]
fn a_request_whose_copy_throws_is_rejected_and_frees_the_dialog() {
    let mut started = showing(REENTRANT);
    let isolate = &mut started.isolate;
    key(isolate, "t");
    assert_eq!(isolate.requests(), Ok(Vec::new()));
    assert_eq!(shown(isolate), json!("thrown getter broke"));
    key(isolate, "i");
    assert_eq!(
        isolate.requests(),
        Ok(vec![HostRequest {
            id: 1,
            member: String::from("input"),
            argument: json!({ "message": "Later" }),
        }])
    );
}

const SELECTING: &str = "let shown = \"none\";\nconst written = (value: unknown): string => Array.isArray(value) ? `[${value.map((item: unknown) => `${written(item)}`).join(\",\")}]` : JSON.stringify(value) ?? \"undefined\";\nconst members = (result: unknown): string => {\n  if (typeof result !== \"object\" || result === null) { return String(result); }\n  const held = result as Record<string, unknown>;\n  return Object.keys(held).sort().map((name) => `${name}=${written(held[name])}`).join(\" \");\n};\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  key: (key: Key) => {\n    if (key.key === \"s\") { tx.select({ message: \"Pick\", multiple: true, options: [{ label: \"a\", value: undefined }, { label: \"b\", value: 1 }] }).then((result) => { shown = members(result); }); }\n    if (key.key === \"g\") { tx.grid.select({ message: \"Hosts\", rows: [{ cells: [\"a\"], value: undefined, actions: [{ label: \"go\", value: undefined }] }] }).then((result) => { shown = members(result); }); }\n  },\n  event: (happened: NodeEvent) => { shown = `${happened.id} ${members(happened.type === \"submit\" ? happened.result : undefined)}`; },\n});\n";

#[test]
fn a_selection_member_the_host_marks_undefined_reaches_the_plugin_present_and_undefined() {
    let marked = |members: Value| {
        let mut result = members.as_object().cloned().unwrap_or_default();
        result.insert(String::from(tx_plugin::UNDEFINED), json!(["action"]));
        Value::Object(result)
    };
    let mut started = showing(SELECTING);
    let isolate = &mut started.isolate;
    key(isolate, "g");
    let asked = isolate.requests().expect("the requests are read");
    assert_eq!(
        asked.first().map(|asked| asked.argument.clone()),
        Some(
            json!({ "message": "Hosts", "rows": [{ "cells": ["a"], "actions": [{ "label": "go" }] }] })
        )
    );
    let result = marked(json!({ "value": "r" }));
    assert_eq!(isolate.settle(1, Settlement::Fulfil(Some(result))), Ok(()));
    assert_eq!(shown(isolate), json!("action=undefined value=\"r\""));
    key(isolate, "g");
    let both = json!({ tx_plugin::UNDEFINED: ["action", "value"] });
    assert_eq!(isolate.settle(2, Settlement::Fulfil(Some(both))), Ok(()));
    assert_eq!(shown(isolate), json!("action=undefined value=undefined"));
    let event = json!({ "id": "fleet", "type": "submit", "result": marked(json!({ "value": { tx_plugin::UNDEFINED: ["n"] } })) });
    isolate
        .call(Offer::Screen, "event", &[event])
        .expect("the event is handled");
    assert_eq!(
        shown(isolate),
        json!(format!(
            "fleet action=undefined value={{\"{}\":[\"n\"]}}",
            tx_plugin::UNDEFINED
        ))
    );
}

#[test]
fn a_select_result_keeps_an_undefined_value_and_undefined_ticks() {
    let mut started = showing(SELECTING);
    let isolate = &mut started.isolate;
    key(isolate, "s");
    assert_eq!(isolate.requests().map(|asked| asked.len()), Ok(1));
    let result = json!({
        "values": {},
        "selected": [null, 1, null],
        tx_plugin::UNDEFINED: ["value", ["selected", 0], ["selected", 7], ["values", 0], ["absent", 0], 3],
    });
    assert_eq!(isolate.settle(1, Settlement::Fulfil(Some(result))), Ok(()));
    assert_eq!(
        shown(isolate),
        json!("selected=[undefined,1,null] value=undefined values={}")
    );
}

const UNREADABLE: &str = "let shown = \"none\";\ntx.mount({\n  view: () => ({ type: \"text\", text: shown }),\n  key: () => { tx.select({ message: \"Pick \\ud800\", options: [{ label: \"a\", value: 1 }] }).then(() => { shown = \"settled\"; }); },\n});\n";

#[test]
fn a_request_list_the_host_cannot_read_fails_the_plugin_instead_of_vanishing() {
    let mut started = showing(UNREADABLE);
    let isolate = &mut started.isolate;
    key(isolate, "d");
    let failure = isolate
        .requests()
        .expect_err("the request list cannot be read");
    assert_eq!(failure.cause, Cause::Exception);
    assert!(
        failure.message.starts_with(
            "the host cannot read the requests the plugin made: unexpected end of hex escape"
        ),
        "{failure:?}"
    );
    let size: Value = serde_json::from_str(SIZE).expect("a size");
    assert_eq!(
        isolate.call(Offer::Screen, "view", &[size]),
        Err(failure.clone())
    );
    assert_eq!(isolate.requests(), Err(failure));
}
