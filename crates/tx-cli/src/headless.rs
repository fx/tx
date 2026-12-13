use std::{
    env,
    io::{self, IsTerminal, Read, Stdout, Write},
};

use tx_plugin::{
    Ending, Engine, Failure, Handle, Invocation, Isolate, Streams, Terminal, Value, block_on,
};
use tx_ui::{First, Launch, printed};

use crate::host::{Host, Routing};

const CHUNK: usize = 64 * 1024;

pub enum Outcome {
    Exit(u8),
    Open(Box<First<Handle<Host>>>),
}

struct Standard {
    terminal: Terminal,
}

impl Streams for Standard {
    fn out(&mut self, text: &str) {
        let mut out = io::stdout().lock();
        let _ = out.write_all(text.as_bytes());
        let _ = out.flush();
    }

    fn err(&mut self, text: &str) {
        let _ = io::stderr().lock().write_all(text.as_bytes());
    }

    fn print(&mut self, request: &Value) -> Result<(), String> {
        let text = printed(request, &self.terminal, |name| env::var_os(name))?;
        self.out(&text);
        Ok(())
    }

    fn read(&mut self) -> Option<Vec<u8>> {
        let mut buffer = vec![0; CHUNK];
        match io::stdin().lock().read(&mut buffer) {
            Ok(0) | Err(_) => None,
            Ok(read) => {
                buffer.truncate(read);
                Some(buffer)
            }
        }
    }
}

fn width(stdout: &Stdout) -> Option<u16> {
    rustix::termios::tcgetwinsize(stdout)
        .ok()
        .map(|size| size.ws_col)
        .filter(|columns| *columns > 0)
}

fn terminal() -> Terminal {
    let stdout = io::stdout();
    let attached = stdout.is_terminal();
    Terminal {
        stdin: io::stdin().is_terminal(),
        stdout: attached,
        stderr: io::stderr().is_terminal(),
        columns: attached.then(|| width(&stdout)).flatten(),
    }
}

fn invocation(args: &[String]) -> Invocation {
    Invocation {
        args: args.to_vec(),
        cwd: env::current_dir()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        terminal: terminal(),
    }
}

fn failed(name: &str, failure: &Failure) -> Outcome {
    eprintln!("tx: {name} failed: {failure}");
    Outcome::Exit(1)
}

pub fn run(engine: &Routing, launch: Launch) -> Outcome {
    let mut isolate = match block_on(engine.start(&launch.plugin)) {
        Ok(isolate) => isolate,
        Err(failure) => return failed(&launch.name, &failure),
    };
    if !isolate.offered().command {
        return Outcome::Open(Box::new(First::Running { launch, isolate }));
    }
    let invocation = invocation(&launch.args);
    let streams = Standard {
        terminal: invocation.terminal,
    };
    match isolate.command(&invocation, Box::new(streams)) {
        Ok(Ending::Status(code)) => Outcome::Exit(code),
        Ok(Ending::Open(args)) => Outcome::Open(Box::new(First::Running {
            launch: Launch { args, ..launch },
            isolate,
        })),
        Err(failure) => failed(&launch.name, &failure),
    }
}
