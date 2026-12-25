use std::{
    env, fs,
    net::TcpListener,
    os::unix::{fs::symlink, net::UnixListener},
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use rustix::{
    fs::{Mode, OFlags, open},
    io::Errno,
    process::{Signal, kill_process},
};
use tx_plugin::Value;

use crate::support::{Sandbox, Served, exited, finished, plugin, window_failed};

const COUNTER: &str = "let presses = 0;\ntx.mount({\n  view: () => ({ type: \"text\", text: `Enter pressed ${presses} times` }),\n  key: (key: Key) => {\n    if (key.key === \"enter\") {\n      presses += 1;\n    }\n  },\n});\n";

const RECORDER: &str = "const typed: string[] = [];\nconst pasted: string[] = [];\nlet views = 0;\nconst busy = (ms: number): void => {\n  const until = Date.now() + ms;\n  while (Date.now() < until) {}\n};\ntx.mount({\n  view: (size: Size) => {\n    views += 1;\n    return {\n      type: \"col\",\n      children: [\n        { type: \"text\", text: `keys ${typed.join(\",\")}` },\n        { type: \"text\", text: `size ${size.columns}x${size.rows}` },\n        { type: \"text\", text: `pasted ${pasted.length} ${pasted.join(\"|\")}` },\n      ],\n    };\n  },\n  key: (key: Key) => {\n    busy(20);\n    typed.push(`${key.char ?? key.key}@${views}`);\n  },\n  paste: (text: string) => {\n    pasted.push(text);\n  },\n});\n";

const STOPPER: &str = "tx.mount({ view: () => ({ type: \"text\", text: \"serving\" }) });\ntx.stopping(async () => {\n  await tx.storage.write(\"stopped\", true);\n});\n";

fn counted() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        &plugin("hello", "hello.ts"),
        &[("hello.ts", COUNTER)],
    );
    sandbox
}

fn stopper(sandbox: Sandbox) -> Sandbox {
    sandbox.marketplace(
        "tools",
        r#"{"name": "keeper", "entry": "keeper.ts", "capabilities": {"storage": true}}"#,
        &[("keeper.ts", STOPPER)],
    );
    sandbox.approved("tools");
    sandbox
}

fn stored(sandbox: &Sandbox, plugin: &str, key: &str) -> Option<Value> {
    let path = sandbox
        .data()
        .join(format!("tx/storage/tools/{plugin}/{key}.json"));
    let text = fs::read_to_string(path).ok()?;
    Some(serde_json::from_str(&text).expect("a stored value is JSON"))
}

fn lines(screen: &str) -> Vec<&str> {
    screen.lines().collect()
}

#[test]
fn a_plugin_screen_is_read_without_a_window() {
    let served = counted().serve(&["hello"]);
    assert_eq!(served.ok(&["key", "enter"]), "");
    let screen = served.screen();
    assert_eq!(screen.lines().count(), 24, "{screen}");
    assert!(
        lines(&screen).contains(&"Enter pressed 1 times"),
        "{screen}"
    );
    let stats = served.ok(&["stats"]);
    assert!(
        stats.lines().any(|line| line.starts_with("keys 1 ")),
        "{stats}"
    );
}

#[test]
fn typed_keys_reach_a_plugin_in_order_each_after_the_answer_to_the_one_before() {
    let sandbox = Sandbox::new();
    sandbox.marketplace("tools", &plugin("recorder", "r.ts"), &[("r.ts", RECORDER)]);
    let served = sandbox.serve(&["recorder"]);
    served.screen();
    served.ok(&["stats"]);
    assert_eq!(served.ok(&["type", "aBc"]), "");
    let screen = served.screen();
    let keys = screen.lines().next().expect("a first line");
    let recorded: Vec<(&str, u32)> = keys
        .trim_start_matches("keys ")
        .split(',')
        .map(|entry| {
            let (key, views) = entry.split_once('@').expect("a key and its views");
            (key, views.parse().expect("a count"))
        })
        .collect();
    let typed: Vec<&str> = recorded.iter().map(|(key, _)| *key).collect();
    assert_eq!(typed, ["a", "B", "c"], "{screen}");
    assert!(
        recorded.windows(2).all(|pair| pair[1].1 > pair[0].1),
        "{screen}"
    );
    let stats = served.ok(&["stats"]);
    let answered: Vec<&str> = stats
        .lines()
        .filter(|line| line.starts_with("key "))
        .collect();
    assert_eq!(answered.len(), 3, "{stats}");
    assert!(
        answered
            .iter()
            .all(|line| line.starts_with("key type aBc queued ")),
        "{stats}"
    );
    assert!(
        stats.lines().any(|line| line.starts_with("keys 3 median ")),
        "{stats}"
    );
}

#[test]
fn a_paste_reaches_its_screen_and_the_paste_shortcut_pastes_nothing() {
    let sandbox = Sandbox::new();
    sandbox.marketplace("tools", &plugin("recorder", "r.ts"), &[("r.ts", RECORDER)]);
    let served = sandbox.serve(&["recorder"]);
    assert_eq!(served.ok(&["paste", "hello world"]), "");
    assert!(served.screen().contains("pasted 1 hello world\n"));
    for shortcut in [
        &["key", "v", "ctrl"][..],
        &["key", "v", "ctrl", "shift"],
        &["key", "insert", "shift"],
    ] {
        assert_eq!(served.ok(shortcut), "");
    }
    let screen = served.screen();
    assert!(screen.starts_with("keys\n"), "{screen}");
    assert!(screen.contains("pasted 1 hello world\n"), "{screen}");
}

#[test]
fn size_changes_what_view_is_given() {
    let sandbox = Sandbox::new();
    sandbox.marketplace("tools", &plugin("recorder", "r.ts"), &[("r.ts", RECORDER)]);
    let served = sandbox.serve(&["recorder"]);
    assert!(served.screen().contains("size 80x24\n"));
    assert_eq!(served.ok(&["size", "100", "30"]), "");
    let screen = served.screen();
    assert!(screen.contains("size 100x30\n"), "{screen}");
    assert_eq!(screen.lines().count(), 30);
}

#[test]
fn quitting_runs_the_stop_handler_exits_0_and_removes_the_socket() {
    let mut served = stopper(Sandbox::in_memory()).serve(&["keeper"]);
    assert!(served.screen().starts_with("serving\n"));
    assert_eq!(served.ok(&["quit"]), "");
    let ran = served.exited();
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
    assert!(!served.socket.exists());
    assert_eq!(
        stored(&served.sandbox, "keeper", "stopped"),
        Some(Value::Bool(true))
    );
}

#[test]
fn f10_quits_like_closing_the_window() {
    let mut served = stopper(Sandbox::new()).serve(&["keeper"]);
    served.screen();
    assert_eq!(served.ok(&["key", "f10"]), "");
    let ran = served.exited();
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""), "{ran:?}");
    assert!(!served.socket.exists());
    assert_eq!(
        stored(&served.sandbox, "keeper", "stopped"),
        Some(Value::Bool(true))
    );
}

#[test]
fn a_signal_stops_the_driven_application_with_its_status_after_the_stop_handler() {
    for (signal, status) in [(Signal::INT, 130), (Signal::TERM, 143)] {
        let mut served = stopper(Sandbox::in_memory()).serve(&["keeper"]);
        served.screen();
        kill_process(served.pid(), signal).expect("the signal is sent");
        let ran = served.exited();
        assert_eq!((ran.code, ran.err.as_str()), (Some(status), ""), "{ran:?}");
        assert!(!served.socket.exists());
        assert_eq!(
            stored(&served.sandbox, "keeper", "stopped"),
            Some(Value::Bool(true))
        );
    }
}

#[test]
fn a_plugin_command_that_does_not_open_its_screen_exits_with_its_status_and_leaves_no_socket() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        &plugin("tool", "tool.ts"),
        &[("tool.ts", "tx.command((invocation: Invocation) => {\n  invocation.out(\"done\\n\");\n  return 3;\n});\n")],
    );
    let socket = sandbox.runtime().join("tx.sock");
    let ran = exited(&sandbox, &socket, &["tool"]);
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (Some(3), "done\n", ""),
        "{ran:?}"
    );
    assert!(!socket.exists());
    let ran = exited(&sandbox, &socket, &["nosuch"]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert!(
        ran.err.starts_with("tx: unknown command \"nosuch\""),
        "{ran:?}"
    );
    assert!(!socket.exists());
}

fn opened(served: &Served, name: &str) -> String {
    let wanted = format!("> {name} ");
    for _ in 0..20 {
        let screen = served.screen();
        if screen.contains(&wanted) {
            assert_eq!(served.ok(&["key", "enter"]), "");
            return served.screen();
        }
        assert_eq!(served.ok(&["key", "j"]), "");
    }
    panic!("the launcher never chose {name}");
}

#[test]
fn tx_demo_shows_its_opening_screen() {
    let sandbox = Sandbox::new();
    sandbox.with_demo();
    let served = sandbox.serve(&["demo"]);
    let screen = served.screen();
    assert!(
        screen.contains("> [x] describe a screen as a tree of nodes"),
        "{screen}"
    );
    assert!(screen.contains("80x24"), "{screen}");
}

#[test]
fn the_launcher_opens_on_the_home_screen_and_opens_a_plugin_from_it() {
    let sandbox = counted();
    sandbox.with_demo();
    let served = sandbox.serve(&[]);
    let screen = served.screen();
    assert!(screen.contains("j/k move   enter open"), "{screen}");
    let screen = opened(&served, "hello");
    assert!(screen.starts_with("Enter pressed 0 times\n"), "{screen}");
}

#[test]
fn f9_keeps_a_plugin_state_while_the_home_screen_is_shown() {
    let sandbox = counted();
    sandbox.with_demo();
    let served = sandbox.serve(&["hello"]);
    served.ok(&["key", "enter"]);
    served.ok(&["key", "enter"]);
    assert!(served.screen().starts_with("Enter pressed 2 times\n"));
    served.ok(&["key", "f9"]);
    assert!(served.screen().contains("j/k move   enter open"));
    let screen = opened(&served, "hello");
    assert!(screen.starts_with("Enter pressed 2 times\n"), "{screen}");
}

const SHOWN: &str = "let given: readonly string[] = [];\ntx.mount({\n  open: (args: readonly string[]) => {\n    given = args;\n  },\n  view: () => ({ type: \"text\", text: `given ${JSON.stringify(given)}` }),\n});\n";

const THROWING: &str =
    "tx.mount({\n  view: () => {\n    throw new Error(\"the view broke\");\n  },\n});\n";

const RUNAWAY: &str = "tx.mount({\n  view: () => ({ type: \"text\", text: \"waiting for x\" }),\n  key: (key: Key) => {\n    if (key.key === \"x\") {\n      for (;;) {}\n    }\n  },\n});\n";

const KEEPING: &str = "let kept: unknown = \"nothing yet\";\ntx.storage.read(\"note\").then((value: unknown) => {\n  kept = value ?? \"nothing stored\";\n});\ntx.mount({\n  view: () => ({ type: \"text\", text: `note ${String(kept)}` }),\n  key: (key: Key) => {\n    if (key.key === \"enter\") {\n      void tx.storage.write(\"note\", \"kept between runs\");\n    }\n  },\n});\n";

#[test]
fn a_screen_only_plugin_is_given_its_arguments() {
    let sandbox = Sandbox::new();
    sandbox.marketplace("tools", &plugin("shown", "s.ts"), &[("s.ts", SHOWN)]);
    let served = sandbox.serve(&["shown", "one", "two words"]);
    let screen = served.screen();
    assert!(
        screen.starts_with("given [\"one\",\"two words\"]\n"),
        "{screen}"
    );
}

#[test]
fn an_unapproved_plugin_shows_the_approval_screen_and_is_approved_by_keys() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        r#"{"name": "keeper", "entry": "keeper.ts", "home": true, "capabilities": {"storage": true}}"#,
        &[("keeper.ts", STOPPER)],
    );
    let served = sandbox.serve(&[]);
    let screen = served.screen();
    assert!(
        screen.starts_with("keeper needs your approval\n"),
        "{screen}"
    );
    assert!(
        screen.contains("Press y to approve what is shown"),
        "{screen}"
    );
    assert_eq!(served.ok(&["key", "y"]), "");
    let screen = served.screen();
    assert!(screen.starts_with("serving\n"), "{screen}");
    let listed = served.sandbox.run(&["marketplace", "list"]);
    assert!(!listed.out.contains("withheld"), "{listed:?}");
}

#[test]
fn f8_shows_an_edited_plugin() {
    let sandbox = counted();
    let entry = sandbox.data().join("tx/marketplaces/tools/hello.ts");
    let served = sandbox.serve(&["hello"]);
    assert!(served.screen().starts_with("Enter pressed 0 times\n"));
    fs::write(
        &entry,
        COUNTER.replace("Enter pressed", "Edited, enter pressed"),
    )
    .expect("the plugin is edited");
    assert_eq!(served.ok(&["key", "f8"]), "");
    let screen = served.screen();
    assert!(
        screen.starts_with("Edited, enter pressed 0 times\n"),
        "{screen}"
    );
}

#[test]
fn a_throwing_view_shows_the_failure_screen_with_its_file_and_line() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        &plugin("broken", "broken.ts"),
        &[("broken.ts", THROWING)],
    );
    let served = sandbox.serve(&["broken"]);
    let screen = served.screen();
    assert!(screen.contains("the view broke"), "{screen}");
    assert!(screen.contains("broken.ts:3"), "{screen}");
}

#[test]
fn a_runaway_plugin_is_stopped_by_the_time_bound_and_recovered_by_f8() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        &plugin("runaway", "runaway.ts"),
        &[("runaway.ts", RUNAWAY)],
    );
    let served = sandbox.serve(&["runaway"]);
    assert!(served.screen().starts_with("waiting for x\n"));
    assert_eq!(served.ok(&["key", "x"]), "");
    let screen = served.screen();
    assert!(!screen.starts_with("waiting for x\n"), "{screen}");
    assert!(screen.contains("runaway"), "{screen}");
    assert_eq!(served.ok(&["key", "f8"]), "");
    let screen = served.screen();
    assert!(screen.starts_with("waiting for x\n"), "{screen}");
}

#[test]
fn a_value_stored_in_one_driven_run_is_read_in_the_next() {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        r#"{"name": "keeping", "entry": "k.ts", "capabilities": {"storage": true}}"#,
        &[("k.ts", KEEPING)],
    );
    sandbox.approved("tools");
    let mut served = sandbox.serve(&["keeping"]);
    assert!(served.screen().starts_with("note nothing stored\n"));
    served.ok(&["key", "enter"]);
    served.screen();
    served.ok(&["quit"]);
    assert_eq!(served.exited().code, Some(0));
    let Served { sandbox, .. } = served;
    let served = sandbox.serve(&["keeping"]);
    let screen = served.screen();
    assert!(screen.starts_with("note kept between runs\n"), "{screen}");
}

const EFFECTS: &str = "let said: string[] = [\"nothing yet\"];\nconst tried = (act: () => void): string => {\n  try {\n    act();\n    return \"done\";\n  } catch (error) {\n    return (error as Error).message;\n  }\n};\ntx.mount({\n  view: () => ({\n    type: \"col\",\n    children: [\n      ...said.map((text: string): Node => ({ type: \"text\", text })),\n      { type: \"text\", text: \"a link\", href: \"https://example.com/linked\", focus: true },\n    ],\n  }),\n  key: (key: Key) => {\n    if (key.key === \"c\") {\n      said = [tried(() => tx.clipboard.write(\"hello\")), tried(() => tx.browse(\"https://example.com/\"))];\n    }\n    if (key.key === \"m\") {\n      said = [...said, tried(() => tx.browse(\"mailto:tx-test@example.com\"))];\n    }\n  },\n});\n";

const PICTURES: &str = "const framed = (title: string, image: ImageNode): Node => ({ type: \"box\", title, children: [image] });\ntx.mount({\n  view: () => ({\n    type: \"col\",\n    children: [\n      {\n        type: \"row\",\n        children: [\n      framed(\"a\", { type: \"image\", src: \"pipe.png\" }),\n      framed(\"b\", { type: \"image\", src: \"missing.png\" }),\n      framed(\"c\", { type: \"image\", src: \"huge.png\" }),\n      framed(\"d\", { type: \"image\", src: \"https://pictures.example.com/disc.png\" }),\n      framed(\"e\", { type: \"image\", svg: \"<svg xmlns='http://www.w3.org/2000/svg' width='400' height='100'/>\" }),\n        ],\n      },\n      { type: \"text\", text: \"below\" },\n    ],\n  }),\n});\n";

fn trapped(sandbox: &Sandbox) -> String {
    let trap = sandbox.path("trap");
    fs::create_dir_all(&trap).expect("a directory for the trap");
    let touch = ["/usr/bin/touch", "/bin/touch"]
        .into_iter()
        .find(|path| Path::new(path).exists())
        .expect("touch is installed");
    for name in [
        "xdg-open",
        "gio",
        "sensible-browser",
        "x-www-browser",
        "www-browser",
        "firefox",
        "chromium",
        "wl-copy",
        "xclip",
        "xsel",
    ] {
        symlink(touch, trap.join(name)).expect("the trap is laid");
    }
    format!(
        "{}:{}",
        trap.display(),
        env::var("PATH").unwrap_or_default()
    )
}

fn effects(capabilities: &str) -> Served {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        &format!(r#"{{"name": "effects", "entry": "e.ts"{capabilities}}}"#),
        &[("e.ts", EFFECTS)],
    );
    sandbox.approved("tools");
    let path = trapped(&sandbox);
    let socket = sandbox.runtime().join("tx.sock");
    Served::with(sandbox, socket, &["effects"], &[("PATH", path.as_str())])
}

fn untouched(served: &Served) {
    let left: Vec<_> = fs::read_dir(served.sandbox.path("work"))
        .expect("the working directory")
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn clipboard_writes_and_addresses_are_recorded_for_effects_and_performed_nowhere() {
    let served = effects(r#", "capabilities": {"clipboard": true, "browse": true}"#);
    assert!(served.screen().starts_with("nothing yet\na link\n"));
    assert_eq!(served.ok(&["key", "c"]), "");
    assert_eq!(served.ok(&["key", "m"]), "");
    let screen = served.screen();
    assert!(screen.starts_with("done\ndone\ndone\n"), "{screen}");
    assert_eq!(served.ok(&["key", "enter"]), "");
    served.screen();
    assert_eq!(
        served.ok(&["effects"]),
        "clipboard hello\nopen https://example.com/\nopen mailto:tx-test@example.com\nopen https://example.com/linked\n"
    );
    assert_eq!(served.ok(&["effects"]), "");
    untouched(&served);
}

#[test]
fn an_undeclared_clipboard_or_browse_is_refused_as_with_a_window_and_only_the_link_is_recorded() {
    let served = effects("");
    served.screen();
    assert_eq!(served.ok(&["key", "c"]), "");
    assert_eq!(served.ok(&["key", "m"]), "");
    let screen = served.screen();
    let said: Vec<&str> = screen.lines().take(3).collect();
    assert!(
        said[0].starts_with("tx.clipboard is refused: the plugin has not declared"),
        "{screen}"
    );
    assert!(
        said[1].starts_with("tx.browse is refused: the plugin has not declared"),
        "{screen}"
    );
    assert_eq!(said[1], said[2], "{screen}");
    assert_eq!(served.ok(&["key", "enter"]), "");
    served.screen();
    assert_eq!(served.ok(&["effects"]), "open https://example.com/linked\n");
    untouched(&served);
}

#[test]
fn no_picture_is_read_or_requested_and_every_image_is_laid_out_as_a_square() {
    let sandbox = Sandbox::new();
    let root = sandbox.marketplace(
        "tools",
        r#"{"name": "pictures", "entry": "p.ts", "capabilities": {"images": ["https://pictures.example.com"]}}"#,
        &[("p.ts", PICTURES)],
    );
    sandbox.approved("tools");
    let pipe = root.join("pipe.png");
    let made = Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    let huge = fs::File::create(root.join("huge.png")).expect("a huge picture");
    huge.set_len(1 << 30).expect("past every bound");
    let served = sandbox.serve(&["pictures"]);
    let screen = served.screen();
    let rows: Vec<&str> = screen.lines().take(4).collect();
    assert_eq!(
        rows,
        [
            "┌─a─┐┌─b─┐┌─c─┐┌─d─┐┌─e─┐",
            "│   ││   ││   ││   ││   │",
            "└───┘└───┘└───┘└───┘└───┘",
            "below",
        ],
        "{screen}"
    );
    let reader = open(&pipe, OFlags::WRONLY | OFlags::NONBLOCK, Mode::empty());
    assert_eq!(reader.err(), Some(Errno::NXIO));
}

struct Displays {
    wayland: UnixListener,
    x11: TcpListener,
    vars: [(String, String); 2],
}

impl Displays {
    fn laid(sandbox: &Sandbox) -> Self {
        let path = sandbox.path("wayland-trap");
        let wayland =
            UnixListener::bind(&path).expect("a Wayland display that records connections");
        let (x11, display) = (100..400)
            .find_map(|display: u16| {
                TcpListener::bind(("127.0.0.1", 6000 + display))
                    .ok()
                    .map(|listener| (listener, display))
            })
            .expect("a free X11 display port");
        wayland
            .set_nonblocking(true)
            .expect("the trap does not block");
        x11.set_nonblocking(true).expect("the trap does not block");
        Self {
            wayland,
            x11,
            vars: [
                (String::from("WAYLAND_DISPLAY"), path.display().to_string()),
                (String::from("DISPLAY"), format!("127.0.0.1:{display}")),
            ],
        }
    }

    fn vars(&self) -> Vec<(&str, &str)> {
        self.vars
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect()
    }

    fn reached(&self, index: usize) -> bool {
        if index == 0 {
            self.wayland.accept().is_ok()
        } else {
            self.x11.accept().is_ok()
        }
    }

    fn windowed(&self, sandbox: &Sandbox, index: usize) {
        let (name, value) = &self.vars[index];
        let mut child = sandbox
            .command(&["hello"])
            .env_remove("WAYLAND_DISPLAY")
            .env(name, value)
            .spawn()
            .expect("tx starts");
        let started = Instant::now();
        while !self.reached(index) {
            assert!(
                child.try_wait().expect("tx is checked").is_none(),
                "{name} was never reached"
            );
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "{name} was never reached"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let ran = finished(child);
        window_failed(&ran);
    }
}

#[test]
fn a_driven_run_needs_no_display_and_connects_to_none() {
    let sandbox = counted();
    let displays = Displays::laid(&sandbox);
    displays.windowed(&sandbox, 0);
    displays.windowed(&sandbox, 1);
    let socket = sandbox.runtime().join("tx.sock");
    let mut served = Served::with(sandbox, socket, &["hello"], &displays.vars());
    served.ok(&["key", "enter"]);
    assert!(served.screen().starts_with("Enter pressed 1 times\n"));
    served.ok(&["quit"]);
    assert_eq!(served.exited().code, Some(0));
    assert!(!displays.reached(0));
    assert!(!displays.reached(1));
}

const UNCLAIMED: &str = "tx: no plugin claims the home screen\nRun tx <plugin> [arguments] to open a plugin by name.\nRun tx marketplace add fx/tx to install a launcher.\n\nF8 reload   F9 home   F10 quit\n";

fn paged() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.marketplace(
        "tools",
        r#"{"name": "clock", "web": "clock.ts", "home": true}, {"name": "opener", "entry": "o.ts", "capabilities": {"plugins": true}}"#,
        &[
            ("clock.ts", "this is not TypeScript"),
            (
                "o.ts",
                "tx.mount({ view: () => ({ type: \"text\", text: \"opener\" }), key: () => { tx.plugins.open(\"clock\"); } });\n",
            ),
        ],
    );
    sandbox.approved("tools");
    sandbox
}

#[test]
fn a_fresh_installation_opens_on_a_notice_that_names_the_command_that_installs_a_launcher() {
    let screen = Sandbox::new().serve(&[]).screen();
    assert!(screen.starts_with(UNCLAIMED), "{screen}");
    assert_eq!(screen.trim_end(), UNCLAIMED.trim_end());
}

#[test]
fn a_plugin_with_only_a_browser_module_claims_no_home_screen_and_is_opened_as_its_diagnostic() {
    let served = paged().serve(&[]);
    let screen = served.screen();
    assert!(screen.starts_with(UNCLAIMED), "{screen}");
    let served = paged().serve(&["opener"]);
    assert!(served.screen().starts_with("opener\n"));
    served.ok(&["key", "enter"]);
    let screen = served.screen();
    assert!(
        screen.contains("clock has no screen or command: it declares only a browser module"),
        "{screen}"
    );
    served.ok(&["key", "f9"]);
    let screen = served.screen();
    assert!(screen.starts_with(UNCLAIMED), "{screen}");
}

#[test]
fn a_driven_run_of_a_plugin_with_only_a_browser_module_exits_1_and_leaves_no_socket() {
    let sandbox = paged();
    let socket = sandbox.runtime().join("tx.sock");
    let ran = exited(&sandbox, &socket, &["clock"]);
    assert_eq!(
        (ran.code, ran.err.as_str()),
        (
            Some(1),
            "tx: clock has no screen or command: it declares only a browser module\n"
        )
    );
    assert!(!socket.exists());
}
