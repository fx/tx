use std::{env, process::ExitCode};

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let root = env::current_dir().unwrap_or_default();
    let requested = env::var("TX_RELEASE_VERSION").ok();
    let (code, lines) = tx_release::run(&arguments, &root, requested.as_deref());
    for line in lines {
        println!("{line}");
    }
    ExitCode::from(code)
}
