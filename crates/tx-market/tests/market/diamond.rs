use std::{cell::RefCell, sync::mpsc, thread, time::Duration};

use tx_market::{
    approval::{Admission, Record, admit},
    launch::Offering,
    manifest::{MANIFEST, Manifest},
    provided::{Granted, Graph},
};

use crate::support::{Sandbox, manifest};

const DEEP: usize = 30;

const SMALL_ASKED: &str = r"Marketplace deep declares access that needs your approval:
  user
    uses p0a ^1.0.0 of marketplace deep, which can reach:
      fetch: send HTTP requests to these origins
        https://example.com
      exec: run these programs from PATH; each runs with your permissions and environment
        git
    uses p0b ^1.0.0 of marketplace deep, which can reach:
      fetch: send HTTP requests to these origins
        https://example.com
      exec: run these programs from PATH; each runs with your permissions and environment
        git
  p0a
    uses p1a ^1.0.0 of marketplace deep, which can reach:
      fetch: send HTTP requests to these origins
        https://example.com
      exec: run these programs from PATH; each runs with your permissions and environment
        git
    uses p1b ^1.0.0 of marketplace deep, which can reach:
      fetch: send HTTP requests to these origins
        https://example.com
      exec: run these programs from PATH; each runs with your permissions and environment
        git
  p0b
    uses p1a ^1.0.0 of marketplace deep, which can reach:
      fetch: send HTTP requests to these origins
        https://example.com
      exec: run these programs from PATH; each runs with your permissions and environment
        git
    uses p1b ^1.0.0 of marketplace deep, which can reach:
      fetch: send HTTP requests to these origins
        https://example.com
      exec: run these programs from PATH; each runs with your permissions and environment
        git
  p1a
    uses p2a ^1.0.0 of marketplace deep, which can reach:
      exec: run these programs from PATH; each runs with your permissions and environment
        git
    uses p2b ^1.0.0 of marketplace deep, which can reach:
      fetch: send HTTP requests to these origins
        https://example.com
  p1b
    uses p2a ^1.0.0 of marketplace deep, which can reach:
      exec: run these programs from PATH; each runs with your permissions and environment
        git
    uses p2b ^1.0.0 of marketplace deep, which can reach:
      fetch: send HTTP requests to these origins
        https://example.com
  p2a
    exec: run these programs from PATH; each runs with your permissions and environment
      git
  p2b
    fetch: send HTTP requests to these origins
      https://example.com";

const SMALL_RECORDED: &str = r#"{"plugins": {"p0a": {"capabilities": {}, "uses": {"p1a": {"marketplace": "deep", "reach": {"fetch": ["https://example.com"], "exec": ["git"]}}, "p1b": {"marketplace": "deep", "reach": {"fetch": ["https://example.com"], "exec": ["git"]}}}}, "p0b": {"capabilities": {}, "uses": {"p1a": {"marketplace": "deep", "reach": {"fetch": ["https://example.com"], "exec": ["git"]}}, "p1b": {"marketplace": "deep", "reach": {"fetch": ["https://example.com"], "exec": ["git"]}}}}, "p1a": {"capabilities": {}, "uses": {"p2a": {"marketplace": "deep", "reach": {"exec": ["git"]}}, "p2b": {"marketplace": "deep", "reach": {"fetch": ["https://example.com"]}}}}, "p1b": {"capabilities": {}, "uses": {"p2a": {"marketplace": "deep", "reach": {"exec": ["git"]}}, "p2b": {"marketplace": "deep", "reach": {"fetch": ["https://example.com"]}}}}, "p2a": {"capabilities": {"exec": ["git"]}}, "p2b": {"capabilities": {"fetch": ["https://example.com"]}}, "user": {"capabilities": {}, "uses": {"p0a": {"marketplace": "deep", "reach": {"fetch": ["https://example.com"], "exec": ["git"]}}, "p0b": {"marketplace": "deep", "reach": {"fetch": ["https://example.com"], "exec": ["git"]}}}}}}"#;

const SMALL_GRANTED: &str = r#"user[exec [] fetch Listed([])](p0a=p0a[exec [] fetch Listed([])](p1a=p1a[exec [] fetch Listed([])](p2a=p2a[exec ["git"] fetch Listed([])]() p2b=p2b[exec [] fetch Listed(["https://example.com"])]()) p1b=p1b[exec [] fetch Listed([])](p2a=p2a[exec ["git"] fetch Listed([])]() p2b=p2b[exec [] fetch Listed(["https://example.com"])]())) p0b=p0b[exec [] fetch Listed([])](p1a=p1a[exec [] fetch Listed([])](p2a=p2a[exec ["git"] fetch Listed([])]() p2b=p2b[exec [] fetch Listed(["https://example.com"])]()) p1b=p1b[exec [] fetch Listed([])](p2a=p2a[exec ["git"] fetch Listed([])]() p2b=p2b[exec [] fetch Listed(["https://example.com"])]())))"#;

pub fn layered(depth: usize) -> String {
    let mut plugins = vec![String::from(
        r#"{"name": "user", "entry": "user.ts", "uses": {"p0a": "^1.0.0", "p0b": "^1.0.0"}}"#,
    )];
    for layer in 0..depth {
        for side in ["a", "b"] {
            let below = layer + 1;
            let uses = if below < depth {
                format!(r#", "uses": {{"p{below}a": "^1.0.0", "p{below}b": "^1.0.0"}}"#)
            } else if side == "a" {
                String::from(r#", "capabilities": {"exec": ["git"]}"#)
            } else {
                String::from(r#", "capabilities": {"fetch": ["https://example.com"]}"#)
            };
            plugins.push(format!(
                r#"{{"name": "p{layer}{side}", "entry": "p{layer}{side}.ts", "provides": {{"version": "1.0.0"}}{uses}}}"#
            ));
        }
    }
    plugins.join(",")
}

pub fn finishes<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || drop(sender.send(work())));
    receiver
        .recv_timeout(Duration::from_secs(20))
        .expect("the work finishes in time")
}

fn described(granted: &Granted<'_>) -> String {
    let uses: Vec<String> = granted
        .uses
        .iter()
        .map(|(name, used)| format!("{name}={}", described(used)))
        .collect();
    format!(
        "{}[exec {:?} fetch {:?}]({})",
        granted.found.plugin.name,
        granted.capabilities.exec,
        granted.capabilities.fetch,
        uses.join(" ")
    )
}

struct Resolved {
    asked: Vec<String>,
    recorded: String,
    granted: Option<String>,
    shared: bool,
}

fn resolved(depth: usize, describe: bool) -> Resolved {
    let parsed = Manifest::parse(manifest(&layered(depth)).as_bytes()).expect("a valid manifest");
    let offerings = [Offering {
        name: "deep",
        manifest: Some(&parsed),
        refusal: None,
    }];
    let stored = RefCell::new(Record::default());
    let read = |_: &str| Ok(stored.borrow().clone());
    let Admission::Withheld { request, .. } = admit(&offerings, "user", &read) else {
        panic!("the user waits for approval");
    };
    request
        .apply(&read, &mut |_: &str, record: &Record| {
            *stored.borrow_mut() = record.clone();
            Ok(())
        })
        .expect("the approval is recorded");
    let Admission::Granted(granted) = admit(&offerings, "user", &read) else {
        panic!("the user runs once approved");
    };
    let shared = std::ptr::eq(
        granted.uses[0].1.uses[0].1.found.plugin,
        granted.uses[1].1.uses[0].1.found.plugin,
    );
    Resolved {
        asked: request.text(),
        recorded: stored.borrow().to_text(),
        granted: describe.then(|| described(&granted)),
        shared,
    }
}

#[test]
fn a_small_diamond_is_asked_recorded_and_granted_as_before() {
    let small = resolved(3, true);
    assert_eq!(small.asked.join("\n"), SMALL_ASKED);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&small.recorded).expect("a record"),
        serde_json::from_str::<serde_json::Value>(SMALL_RECORDED).expect("a record")
    );
    assert_eq!(small.granted.as_deref(), Some(SMALL_GRANTED));
    assert!(small.shared);
}

#[test]
fn a_deep_diamond_resolves_approves_and_grants_quickly() {
    let (asked, recorded, shared) = finishes(|| {
        let deep = resolved(DEEP, false);
        let recorded = Record::parse(deep.recorded.as_bytes()).expect("a record");
        (deep.asked, recorded.plugins.len(), deep.shared)
    });
    assert_eq!(
        asked.iter().filter(|line| line.starts_with("  p")).count(),
        2 * DEEP
    );
    assert_eq!(
        asked.last().map(String::as_str),
        Some("      https://example.com")
    );
    assert_eq!(recorded, 2 * DEEP + 1);
    assert!(shared);
}

#[test]
fn a_deep_diamond_is_added_and_listed_quickly() {
    let (added, listed) = finishes(|| {
        let sandbox = Sandbox::new();
        let text = manifest(&layered(DEEP));
        let mut files = vec![
            (String::from(MANIFEST), text),
            (String::from("user.ts"), String::new()),
        ];
        for layer in 0..DEEP {
            for side in ["a", "b"] {
                files.push((format!("p{layer}{side}.ts"), String::new()));
            }
        }
        let borrowed: Vec<(&str, &str)> = files
            .iter()
            .map(|(name, contents)| (name.as_str(), contents.as_str()))
            .collect();
        sandbox.directory("work/deep", &borrowed);
        (
            sandbox.run(&["add", "--approve", "deep"]),
            sandbox.run(&["list"]),
        )
    });
    assert_eq!(added.code, 0, "{added:?}");
    assert!(added.out.contains("Approved user, p0a"), "{added:?}");
    assert_eq!(listed.code, 0, "{listed:?}");
    assert!(listed.out.contains("  user"), "{listed:?}");
}

fn widened(lone: &str, bottom: &str) -> Manifest {
    let plugins = layered(DEEP).replace(r#"["git"]"#, bottom);
    let text = format!(
        r#"{plugins},{{"name": "lone", "entry": "lone.ts", "capabilities": {{"exec": {lone}}}}}"#
    );
    Manifest::parse(manifest(&text).as_bytes()).expect("a valid manifest")
}

fn users_after(lone: &'static str, bottom: &'static str) -> (Vec<String>, usize) {
    let before = widened(r#"["ls"]"#, r#"["git"]"#);
    let stored = RefCell::new(Record::default());
    let read = |_: &str| Ok(stored.borrow().clone());
    let offerings = [Offering {
        name: "deep",
        manifest: Some(&before),
        refusal: None,
    }];
    Graph::new(&offerings, &read)
        .request("deep")
        .apply(&read, &mut |_: &str, record: &Record| {
            *stored.borrow_mut() = record.clone();
            Ok(())
        })
        .expect("the approval is recorded");
    let after = widened(lone, bottom);
    let offerings = [Offering {
        name: "deep",
        manifest: Some(&after),
        refusal: None,
    }];
    let request = Graph::new(&offerings, &read).request("deep");
    (
        request
            .plugins
            .iter()
            .map(|asked| asked.plugin.clone())
            .collect(),
        request.users.len(),
    )
}

#[test]
fn a_widening_beside_or_beneath_a_deep_diamond_finds_its_users_quickly() {
    let (beside, beneath) = finishes(|| {
        (
            users_after(r#"["ls", "cat"]"#, r#"["git"]"#),
            users_after(r#"["ls"]"#, r#"["git", "gh"]"#),
        )
    });
    assert_eq!(beside, (vec![String::from("lone")], 0));
    assert_eq!(beneath, (vec![String::from("p29a")], 116));
}
