use std::{env, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let summary = env::var_os("GITHUB_STEP_SUMMARY").map(PathBuf::from);
    let (code, lines) = tx_bundle::run(&arguments, summary.as_deref());
    for line in lines {
        println!("{line}");
    }
    ExitCode::from(code)
}
