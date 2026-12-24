use tx_plugin::Value;

use crate::support::{Sandbox, git, plugin};

const READER: &str = "tx.command(async (invocation: Invocation) => {\n  const [marketplace, path, commit] = invocation.args;\n  try {\n    if (path === undefined) {\n      invocation.out(JSON.stringify(await tx.marketplaces.list()));\n    } else {\n      const file = commit === undefined ? { marketplace, path } : { marketplace, path, commit };\n      const bytes = await tx.marketplaces.read(file);\n      invocation.out(String.fromCharCode(...bytes));\n    }\n  } catch (error) {\n    invocation.out(`error: ${(error as Error).message}`);\n  }\n});\n";

const DECLARED: &str =
    r#"{"name": "reader", "entry": "r.ts", "capabilities": {"marketplaces": true}}"#;

#[test]
fn an_approved_command_lists_and_reads_what_is_installed() {
    let sandbox = Sandbox::new();
    let root = sandbox.marketplace("tools", DECLARED, &[("r.ts", READER)]);
    sandbox.marketplace("other", &plugin("notes", "n.ts"), &[("n.ts", "")]);
    git(&root, &["init", "--quiet"]);
    git(&root, &["add", "--all"]);
    git(&root, &["commit", "--quiet", "-m", "first"]);
    let commit = git(&root, &["rev-parse", "HEAD"]);
    let withheld = sandbox.run(&["reader"]);
    assert_eq!(withheld.code, Some(1), "{withheld:?}");
    sandbox.approved("tools");
    let ran = sandbox.run(&["reader"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let listed: Value = ran.out.trim_end().parse().expect("JSON");
    assert_eq!(listed[0]["name"], "other");
    assert_eq!(listed[1]["name"], "tools");
    assert_eq!(listed[1]["commit"], commit.as_str());
    assert_eq!(listed[1]["withheld"], Value::Array(Vec::new()));
    let read = sandbox.run(&["reader", "tools", "r.ts", &commit]);
    assert_eq!(read.out, READER, "{read:?}");
    let refused = sandbox.run(&["reader", "tools", "../r.ts"]);
    assert!(
        refused.out.starts_with(
            "error: tx.marketplaces.read failed: the path must be parts joined by `/`"
        ),
        "{refused:?}"
    );
}
