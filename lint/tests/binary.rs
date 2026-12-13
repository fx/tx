use std::process::Command;

use tx_lint::USAGE;

#[test]
fn the_binary_reports_usage_and_exits_with_the_error_code() {
    let output = Command::new(env!("CARGO_BIN_EXE_tx-lint"))
        .output()
        .expect("tx-lint runs");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains(USAGE));
}
