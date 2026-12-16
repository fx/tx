use std::{
    env,
    io::{self, IsTerminal, Stdout, Write},
    os::fd::AsFd,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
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

enum Fed {
    Chunk(Option<Vec<u8>>),
    Stopped,
}

struct Standard {
    terminal: Terminal,
    sender: mpsc::Sender<Fed>,
    fed: mpsc::Receiver<Fed>,
    reader: Option<mpsc::Sender<()>>,
    stopped: Arc<AtomicBool>,
    _stopped: Listener,
}

fn chunk() -> Option<Vec<u8>> {
    let mut buffer = vec![0; CHUNK];
    let read = rustix::io::read(io::stdin().as_fd(), &mut buffer)
        .ok()
        .filter(|read| *read > 0)?;
    buffer.truncate(read);
    Some(buffer)
}

fn reader(sender: mpsc::Sender<Fed>) -> mpsc::Sender<()> {
    let (ask, asked) = mpsc::channel::<()>();
    thread::spawn(
        move || {
            while asked.recv().is_ok() && sender.send(Fed::Chunk(chunk())).is_ok() {}
        },
    );
    ask
}

impl Standard {
    fn new(terminal: Terminal, stopping: &Stopping) -> Self {
        let (sender, fed) = mpsc::channel();
        let told = sender.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let marked = Arc::clone(&stopped);
        let listener: Listener = Arc::new(move |_| {
            marked.store(true, Ordering::SeqCst);
            drop(told.send(Fed::Stopped));
        });
        stopping.listen(&listener);
        Self {
            terminal,
            sender,
            fed,
            reader: None,
            stopped,
            _stopped: listener,
        }
    }

    fn ask(&mut self) -> bool {
        let sender = self.sender.clone();
        let reader = self.reader.get_or_insert_with(|| reader(sender));
        reader.send(()).is_ok()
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
        let asked = !self.stopped.load(Ordering::SeqCst) && self.ask();
        asked.then_some(())?;
        match self.fed.recv().ok()? {
            Fed::Chunk(chunk) => chunk,
            Fed::Stopped => None,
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
