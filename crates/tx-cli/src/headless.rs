use std::{
    env,
    io::{self, IsTerminal, Read, Stdout, Write},
    sync::{Arc, mpsc},
    thread,
};

use tx_plugin::{
    Ending, Engine, Failure, Handle, Identity, Invocation, Isolate, Listener, Stopping, Streams,
    Terminal, Value, block_on,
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
    sender: mpsc::Sender<Option<Vec<u8>>>,
    fed: mpsc::Receiver<Option<Vec<u8>>>,
    reading: bool,
    _stopped: Listener,
}

fn chunk() -> Option<Vec<u8>> {
    let mut buffer = vec![0; CHUNK];
    match io::stdin().lock().read(&mut buffer) {
        Ok(0) | Err(_) => None,
        Ok(read) => {
            buffer.truncate(read);
            Some(buffer)
        }
    }
}

fn feed(sender: &mpsc::Sender<Option<Vec<u8>>>) {
    loop {
        let read = chunk();
        let ended = read.is_none();
        if sender.send(read).is_err() || ended {
            return;
        }
    }
}

impl Standard {
    fn new(terminal: Terminal, stopping: &Stopping) -> Self {
        let (sender, fed) = mpsc::channel();
        let told = sender.clone();
        let stopped: Listener = Arc::new(move |_| drop(told.send(None)));
        stopping.listen(&stopped);
        Self {
            terminal,
            sender,
            fed,
            reading: false,
            _stopped: stopped,
        }
    }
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
        if !self.reading {
            self.reading = true;
            let sender = self.sender.clone();
            thread::spawn(move || feed(&sender));
        }
        self.fed.recv().ok().flatten()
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

fn finished(
    engine: &Routing,
    stopping: &Stopping,
    about: Option<&Identity>,
    code: Option<u8>,
) -> Outcome {
    engine.stop(about);
    Outcome::Exit(stopping.status().or(code).unwrap_or(1))
}

pub fn run(engine: &Routing, launch: Launch, stopping: &Stopping) -> Outcome {
    let mut isolate = match block_on(engine.start(&launch.plugin)) {
        Ok(isolate) => isolate,
        Err(failure) if !stopping.asked() => return failed(&launch.name, &failure),
        Err(_) => return finished(engine, stopping, None, None),
    };
    if !isolate.offered().command && stopping.asked() {
        return finished(engine, stopping, None, None);
    }
    if !isolate.offered().command {
        return Outcome::Open(Box::new(First::Running { launch, isolate }));
    }
    let invocation = invocation(&launch.args);
    let streams = Standard::new(invocation.terminal, stopping);
    let code = match isolate.command(&invocation, Box::new(streams)) {
        Ok(Ending::Open(args)) if !stopping.asked() => {
            return Outcome::Open(Box::new(First::Running {
                launch: Launch { args, ..launch },
                isolate,
            }));
        }
        Ok(Ending::Status(code)) => Some(code),
        Err(failure) if !stopping.asked() => {
            eprintln!("tx: {} failed: {failure}", launch.name);
            Some(1)
        }
        Ok(_) | Err(_) => None,
    };
    let about = launch.plugin.identity;
    stopping.command(&about);
    finished(engine, stopping, Some(&about), code)
}
