mod browser;
mod faces;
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
const TX: &str = "target/debug/tx";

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

fn each<B, S>(
    graphics: Graphics,
    scenarios: &[(&str, S)],
    mut launch: impl FnMut() -> Result<B, String>,
    mut play: impl FnMut(&mut B, &S) -> Result<Vec<String>, String>,
) -> Result<usize, String> {
    let mut failed = 0;
    let mut ready = None;
    for (name, scenario) in scenarios {
        let mut browser = match ready.take() {
            Some(browser) => browser,
            None => launch()?,
        };
        match play(&mut browser, scenario) {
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
    Ok(failed)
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
    if env::args_os().nth(1).is_some_and(|first| first == "faces") {
        let tx = env::args_os()
            .nth(2)
            .map_or_else(|| root.join(TX), PathBuf::from);
        let browser = browser::executable(&root.join(BROWSERS))?;
        return faces::check(&tx, &browser, &root);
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
        failed += each(
            graphics,
            SCENARIOS,
            || Browser::launch(&executable, graphics, pictures.fingerprint()),
            |browser, scenario| {
                scenario(&mut Context {
                    browser,
                    server: &server,
                    deployment: &deployment,
                    pictures: &pictures,
                    stranger: &stranger,
                })
            },
        )?;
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

#[cfg(test)]
mod tests {
    use super::{Graphics, each};

    #[test]
    fn only_a_scenario_after_a_failure_gets_a_newly_launched_browser() {
        let mut launched = 0;
        let mut played = Vec::new();
        let failed = each(
            Graphics::WebGl2,
            &[
                ("first", true),
                ("second", false),
                ("third", false),
                ("fourth", true),
                ("fifth", true),
            ],
            || {
                launched += 1;
                Ok((launched, 0))
            },
            |(browser, scenarios), passes| {
                *scenarios += 1;
                played.push((*browser, *scenarios, *passes));
                if *passes {
                    Ok(Vec::new())
                } else {
                    Err(String::from("it failed"))
                }
            },
        );
        assert_eq!(failed, Ok(2));
        assert_eq!(
            played,
            [
                (1, 1, true),
                (1, 2, false),
                (2, 1, false),
                (3, 1, true),
                (3, 2, true),
            ]
        );
        assert_eq!(launched, 3);
    }
}
