mod browser;
mod fixtures;
mod page;
mod scenarios;
mod server;
mod socket;
mod source;

use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
    thread,
};

use browser::{Browser, Graphics};
use scenarios::{Context, SCENARIOS};
use tx_loopback::Loopback;

const BUNDLE: &str = "target/web/bundle";
const BROWSERS: &str = "target/browsers";

fn prune(root: &Path) -> Result<usize, String> {
    for build in browser::prune(&root.join(BROWSERS))? {
        println!("removed {}, an incomplete browser install", build.display());
    }
    Ok(0)
}

fn serve(bundle: &Path) -> Result<usize, String> {
    if !bundle.join("index.html").is_file() {
        return Err(format!("no bundle at {}", bundle.display()));
    }
    let server = server::Server::start(bundle.to_path_buf(), bundle.join("marketplaces"))?;
    println!("serving {} at {}", bundle.display(), server.address(""));
    match source::listen(source::PORT) {
        Ok(address) => println!("streaming the demonstration source at {address}"),
        Err(reason) => println!("{reason}; serving the bundle without it"),
    }
    println!(
        "open {} for the demonstration plugin; stop with Ctrl-C",
        server.address("?plugin=demo")
    );
    loop {
        thread::park();
    }
}

fn stream() -> Result<usize, String> {
    let address = source::listen(source::PORT)?;
    println!("streaming the demonstration source at {address}; stop with Ctrl-C");
    loop {
        thread::park();
    }
}

fn run() -> Result<usize, String> {
    let root = env::current_dir().map_err(|error| error.to_string())?;
    if env::args_os().nth(1).is_some_and(|first| first == "prune") {
        return prune(&root);
    }
    if env::args_os().nth(1).is_some_and(|first| first == "stream") {
        return stream();
    }
    if env::args_os().nth(1).is_some_and(|first| first == "serve") {
        let bundle = env::args_os()
            .nth(2)
            .map_or_else(|| root.join(BUNDLE), PathBuf::from);
        return serve(&root.join(bundle));
    }
    let bundle = env::args_os()
        .nth(1)
        .map_or_else(|| root.join(BUNDLE), PathBuf::from);
    if !bundle.join("index.html").is_file() {
        return Err(format!(
            "no bundle at {}; run `mise run web:build`",
            bundle.display()
        ));
    }
    let executable = browser::executable(&root.join(BROWSERS))?;
    let deployment = fixtures::Deployment::write(&root)?;
    let server = server::Server::start(bundle, deployment.root())?;
    let pictures = Loopback::start().map_err(|error| error.to_string())?;
    let stranger = Loopback::start().map_err(|error| error.to_string())?;
    let mut failed = 0;
    for graphics in [Graphics::WebGpu, Graphics::WebGl2] {
        let mut ready = None;
        for (name, scenario) in SCENARIOS {
            let mut browser = match ready.take() {
                Some(browser) => browser,
                None => Browser::launch(&executable, graphics, pictures.fingerprint())?,
            };
            let mut context = Context {
                browser: &mut browser,
                server: &server,
                deployment: &deployment,
                pictures: &pictures,
                stranger: &stranger,
            };
            match scenario(&mut context) {
                Ok(notes) => {
                    println!("ok    {:<8} {name}", graphics.name());
                    for note in notes {
                        println!("        {note}");
                    }
                    ready = Some(browser);
                }
                Err(error) => {
                    failed += 1;
                    println!("FAIL  {:<8} {name}\n{error}", graphics.name());
                }
            }
        }
    }
    Ok(failed)
}

fn main() -> ExitCode {
    match run() {
        Ok(0) => ExitCode::SUCCESS,
        Ok(failed) => {
            eprintln!("{failed} browser scenarios failed");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("tx-browser: {error}");
            ExitCode::FAILURE
        }
    }
}
