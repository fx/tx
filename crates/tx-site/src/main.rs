use std::{env, process::ExitCode};

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let root = env::current_dir().unwrap_or_default();
    let (code, lines) = tx_site::run(&arguments, &root);
    for line in lines {
        println!("{line}");
    }
    ExitCode::from(code)
}
