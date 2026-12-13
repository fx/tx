use std::{env, path::Path, process::ExitCode};

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let (verdict, lines) = tx_lint::run(&arguments, Path::new("."));
    for line in lines {
        eprintln!("{line}");
    }
    ExitCode::from(verdict.code())
}
