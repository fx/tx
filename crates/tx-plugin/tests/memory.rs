use std::fs;

use tx_plugin::{Cause, Desktop, Limits, Offer, Plugin};

const MIB: u64 = 1024 * 1024;
const TRUNCATED: &str = " [truncated]";

fn peak() -> u64 {
    let status = fs::read_to_string("/proc/self/status").expect("the process status is read");
    let kib: u64 = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|value| value.trim().strip_suffix("kB"))
        .and_then(|value| value.trim().parse().ok())
        .expect("the peak resident size is reported");
    kib * 1024
}

#[test]
fn many_large_rejections_in_one_run_stay_within_a_bounded_host_allocation() {
    let marketplace = tempfile::tempdir().expect("a temporary directory");
    fs::write(
        marketplace.path().join("index.ts"),
        "const big = \"x\".repeat(1 << 20);\ntx.command(() => {\n  for (let index = 0; index < 512; index += 1) {\n    void Promise.reject(new Error(big));\n  }\n  return 1;\n});\n",
    )
    .expect("the plugin is written");
    let limits = Limits {
        memory: 16 * 1024 * 1024,
        ..Limits::default()
    };
    let mut isolate = Desktop::new("3.0.0-test", limits)
        .start(&Plugin {
            marketplace: marketplace.path().to_path_buf(),
            entry: Some("index.ts".to_owned()),
            grant: tx_plugin::Grant::default(),
            ..Plugin::default()
        })
        .expect("the plugin starts");
    let before = peak();
    let failure = isolate
        .call(Offer::Command, "", &[])
        .expect_err("the rejections are not handled");
    let grown = peak().saturating_sub(before);
    assert!(grown < 64 * MIB, "the host grew by {grown} bytes");
    assert_eq!(failure.cause, Cause::Exception);
    assert!(
        failure.message.starts_with("Error: xxx"),
        "{}",
        &failure.message[..32]
    );
    assert!(failure.message.ends_with(TRUNCATED));
    assert_eq!(
        failure.message.len(),
        "Error: ".len() + 16 * 1024 + TRUNCATED.len()
    );
}
