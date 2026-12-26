use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Read},
    process::Stdio,
};

use rustix::{
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{Winsize, tcsetwinsize},
};

use crate::support::{Sandbox, plugin};

const PRINTS: &str = "const files = Array.from({ length: 30 }, (_, at) => [`file-${String(at).padStart(2, \"0\")}`]);\ntx.command((invocation: Invocation) => {\n  invocation.out(\"before\\n\");\n  if (invocation.args[0] === \"flow\") {\n    tx.grid.print({ layout: \"flow\", rows: files });\n  } else {\n    tx.grid.print({ headers: [\"name\", \"size\"], rows: [[\"a.txt\", { text: \"12\", align: \"end\" }], [{ text: \"notes\\u001b[2J\", variable: \"danger\" }, { text: \"3400\", align: \"end\" }]], summary: \"2 files\" });\n  }\n  invocation.out(\"after\\n\");\n});\n";

const TABLE: &str = "before\n\u{1b}[1mname\u{1b}[0m      \u{1b}[1msize\u{1b}[0m\na.txt       12\nnotes[2J  3400\n\n\u{1b}[2m2 files\u{1b}[0m\nafter\n";

const COLOURED: &str = "before\n\u{1b}[1mname\u{1b}[0m      \u{1b}[1msize\u{1b}[0m\na.txt       12\n\u{1b}[31mnotes[2J\u{1b}[0m  3400\n\n\u{1b}[2m2 files\u{1b}[0m\nafter\n";

fn installed(source: &str) -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        &plugin("tool", "index.ts"),
        &[("index.ts", source)],
    );
    sandbox
}

fn on_terminal(sandbox: &Sandbox, args: &[&str], columns: u16) -> (Option<i32>, String) {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a pseudo-terminal");
    grantpt(&master).expect("the terminal is granted");
    unlockpt(&master).expect("the terminal is unlocked");
    let name = ptsname(&master, Vec::new()).expect("the terminal has a name");
    let secondary = OpenOptions::new()
        .read(true)
        .write(true)
        .open(name.to_string_lossy().as_ref())
        .expect("the terminal opens");
    tcsetwinsize(
        &secondary,
        Winsize {
            ws_row: 24,
            ws_col: columns,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .expect("the width is set");
    let mut child = sandbox
        .command(args)
        .stdout(Stdio::from(secondary))
        .spawn()
        .expect("tx starts");
    let status = child.wait().expect("tx exits");
    drop(child);
    let mut output = String::new();
    let mut master = File::from(master);
    let mut buffer = [0; 1024];
    loop {
        match master.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => output.push_str(&String::from_utf8_lossy(&buffer[..read])),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    (status.code(), output.replace("\r\n", "\n"))
}

fn escapes(text: &str) -> Vec<String> {
    text.split('\u{1b}')
        .skip(1)
        .map(|after| after.chars().take_while(|found| *found != 'm').collect())
        .collect()
}

#[test]
fn a_command_prints_a_grid_in_order_with_its_other_output() {
    let ran = installed(PRINTS).run(&["tool"]);
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (Some(0), TABLE, "")
    );
}

#[test]
fn piped_output_matches_the_terminal_and_never_repaints() {
    let sandbox = installed(PRINTS);
    let piped = sandbox.run(&["tool", "flow"]);
    assert_eq!(piped.code, Some(0));
    assert_eq!(
        piped.out.lines().nth(1),
        Some("file-00  file-04  file-08  file-12  file-16  file-20  file-24  file-28")
    );
    let (code, shown) = on_terminal(&sandbox, &["tool", "flow"], 80);
    assert_eq!(code, Some(0));
    assert_eq!(shown, piped.out);
    let (_, narrow) = on_terminal(&sandbox, &["tool", "flow"], 20);
    assert_eq!(narrow.lines().count(), 17);
    let (_, table) = on_terminal(&sandbox, &["tool"], 80);
    assert_eq!(table, COLOURED);
    for sequence in escapes(&table) {
        assert!(
            ["[0", "[1", "[2", "[31"].contains(&sequence.as_str()),
            "{sequence:?}"
        );
    }
}

#[test]
fn the_colour_decision_never_drops_dim_or_bold() {
    let sandbox = installed(PRINTS);
    for (environment, printed) in [
        (&[("NO_COLOR", ""), ("FORCE_COLOR", "1")][..], TABLE),
        (&[("FORCE_COLOR", "1"), ("TERM", "dumb")][..], COLOURED),
        (&[("FORCE_COLOR", "0")][..], TABLE),
    ] {
        let mut command = sandbox.command(&["tool"]);
        command.envs(environment.iter().copied());
        let output = command.output().expect("tx runs");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            printed,
            "{environment:?}"
        );
    }
}

#[test]
fn a_grid_the_host_cannot_print_fails_the_command_with_its_reason() {
    let ran = installed(
        "tx.command(() => {\n  tx.grid.print({ rows: [[1]] } as unknown as GridRequest);\n});\n",
    )
    .run(&["tool"]);
    assert_eq!(ran.code, Some(1));
    assert_eq!(ran.out, "");
    assert_eq!(
        ran.err,
        "tx: tool failed: index.ts:2:11: TypeError: tx.grid.print was refused: request.rows[0][0] is a number, not a string or a cell\n"
    );
}
