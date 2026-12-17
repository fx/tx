use std::{
    env,
    fs::OpenOptions,
    io::{self, Write},
    path::Path,
    process::{Command, ExitCode},
};

const LOG: &str = "TX_RECORD_LOG";
const USER: &str = "TX_RECORD_UID";
const FAILING: &str = "TX_RECORD_FAIL";
const FRONTEND: &str = "DEBIAN_FRONTEND";

fn record(name: &str, arguments: &[String]) -> io::Result<()> {
    let mut line =
        env::var(FRONTEND).map_or_else(|_| String::new(), |value| format!("{FRONTEND}={value} "));
    line.push_str(name);
    for argument in arguments {
        line.push(' ');
        line.push_str(argument);
    }
    line.push('\n');
    let log = env::var_os(LOG).ok_or(io::ErrorKind::NotFound)?;
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?
        .write_all(line.as_bytes())
}

fn run(command: &[String], assignments: &[String]) -> ExitCode {
    let status = Command::new(command.first().map_or("", String::as_str))
        .args(command.iter().skip(1))
        .envs(assignments.iter().filter_map(|pair| pair.split_once('=')))
        .status();
    match status {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

fn main() -> ExitCode {
    let mut arguments = env::args();
    let program = arguments.next().unwrap_or_default();
    let name = Path::new(&program)
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let rest: Vec<String> = arguments.collect();
    let failing = env::var(FAILING).is_ok_and(|failing| failing == name);
    match (record(&name, &rest), name.as_str()) {
        (Err(_), _) => ExitCode::FAILURE,
        (Ok(()), "id") => {
            println!("{}", env::var(USER).unwrap_or_default());
            ExitCode::SUCCESS
        }
        (Ok(()), "sudo" | "doas") => run(&rest, &[]),
        (Ok(()), "env") => {
            let command = rest
                .iter()
                .position(|argument| !argument.contains('='))
                .unwrap_or(rest.len());
            let (assignments, command) = rest.split_at(command);
            run(command, assignments)
        }
        (Ok(()), _) if failing => ExitCode::FAILURE,
        (Ok(()), _) => ExitCode::SUCCESS,
    }
}
