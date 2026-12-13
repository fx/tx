use crate::support::{Sandbox, plugin, window_failed};

#[test]
fn bare_invocation_without_a_display_is_reported_and_exits_1() {
    let sandbox = Sandbox::new();
    let ran = sandbox.run(&[]);
    window_failed(&ran);
    assert_eq!(ran.out, "");
}

#[test]
fn bare_invocation_resolves_the_home_claim_before_the_window_opens() {
    let claimed = Sandbox::new();
    claimed.marketplace(
        "alpha",
        r#"{"name": "launcher", "entry": "l.ts", "home": true}"#,
        &[(
            "l.ts",
            "tx.mount({ view: () => ({ type: \"text\", text: \"home\" }) });\n",
        )],
    );
    window_failed(&claimed.run(&[]));
    let withheld = Sandbox::new();
    withheld.marketplace(
        "alpha",
        r#"{"name": "launcher", "entry": "l.ts", "home": true, "capabilities": {"plugins": true}}"#,
        &[("l.ts", "")],
    );
    window_failed(&withheld.run(&[]));
    let unsupported = Sandbox::new();
    unsupported.marketplace(
        "alpha",
        r#"{"name": "launcher", "entry": "l.ts", "home": true, "provides": {"version": "1.0.0"}}"#,
        &[("l.ts", "")],
    );
    window_failed(&unsupported.run(&[]));
    let overridden = Sandbox::new();
    overridden.raw_marketplace(
        "alpha",
        &format!(
            r#"{{"tx": "^99.0.0", "plugins": [{}]}}"#,
            plugin("launcher", "l.ts")
        ),
        &[],
    );
    let ran: crate::support::Ran = overridden
        .command(&[])
        .env("TX_IGNORE_COMPATIBILITY", "1")
        .output()
        .expect("tx runs")
        .into();
    window_failed(&ran);
    let unlocatable: crate::support::Ran = Sandbox::new()
        .command(&[])
        .env_remove("XDG_DATA_HOME")
        .env("HOME", "relative")
        .output()
        .expect("tx runs")
        .into();
    window_failed(&unlocatable);
}
