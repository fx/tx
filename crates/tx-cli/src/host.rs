use std::{
    cell::RefCell,
    future,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, OnceLock, mpsc},
    thread,
};

use tx_market::{
    git::{Environment, SystemGit},
    library, storage,
    store::Store,
};
use tx_plugin::{
    Admit, Clocked, Desktop, DesktopIsolate, Engine, Failure, Library, Limits, Listener, Listing,
    MarketplaceFile, Notify, Plugin, Routed, Shelf, Shelved, Shelving, Signal, Sizes, Stocked,
    Stopping, Ticket, Updating, Value,
};
use tx_update::{Named, Shared, Told, Updated, update_one};

pub struct Storage(Result<Store, String>);

fn answered<T: 'static>(result: Result<T, String>) -> Shelving<T> {
    Box::pin(future::ready(result))
}

impl Storage {
    pub fn locate(environment: &Environment) -> Self {
        Self(Store::locate(environment))
    }

    fn directory(&self, scope: &str) -> Result<PathBuf, String> {
        self.0
            .as_ref()
            .map(|store| store.storage().join(scope))
            .map_err(String::clone)
    }
}

impl Shelf for Storage {
    fn read(&self, scope: &str, key: &str) -> Shelving<Option<String>> {
        answered(
            self.directory(scope)
                .and_then(|directory| storage::read(&directory, key)),
        )
    }

    fn write(&self, scope: &str, key: &str, value: &str, admit: Admit) -> Shelving<()> {
        answered(self.directory(scope).and_then(|directory| {
            let measured = storage::measure(&directory, key)?;
            admit(Sizes {
                keys: measured.keys,
                total: measured.total,
                replaced: measured.replaced,
            })?;
            storage::write(&directory, key, value)
        }))
    }

    fn remove(&self, scope: &str, key: &str) -> Shelving<()> {
        answered(
            self.directory(scope)
                .and_then(|directory| storage::remove(&directory, key)),
        )
    }

    fn keys(&self, scope: &str) -> Shelving<Vec<String>> {
        answered(
            self.directory(scope)
                .and_then(|directory| storage::keys(&directory)),
        )
    }
}

struct Job {
    named: Named,
    ticket: Arc<Ticket>,
    done: Updating,
}

pub struct Installed {
    environment: Environment,
    shared: Shared,
    jobs: OnceLock<mpsc::Sender<Job>>,
}

fn told(updated: Result<Updated, Told>) -> Result<Value, String> {
    let updated = updated.map_err(|told| told.plugin)?;
    let mut members = vec![
        ("commit", Value::from(updated.commit)),
        ("moved", updated.moved_to.is_some().into()),
    ];
    members.extend(updated.detail.map(|told| ("detail", told.plugin.into())));
    Ok(members.into_iter().collect())
}

fn work(environment: &Environment, jobs: &mpsc::Receiver<Job>) {
    for job in jobs {
        if !job.ticket.abandoned() {
            let begin = || job.ticket.begin();
            let updated = update_one(&SystemGit, environment, crate::VERSION, job.named, &begin);
            (job.done)(told(updated));
        }
    }
}

impl Installed {
    pub fn new(environment: Environment) -> Self {
        Self {
            environment,
            shared: Shared::default(),
            jobs: OnceLock::new(),
        }
    }

    fn jobs(&self) -> &mpsc::Sender<Job> {
        self.jobs.get_or_init(|| {
            let (sender, receiver) = mpsc::channel();
            let environment = self.environment.clone();
            thread::spawn(move || work(&environment, &receiver));
            sender
        })
    }

    fn library(&self) -> Result<library::Library<'_>, String> {
        Ok(library::Library {
            store: Store::locate(&self.environment)?,
            git: &SystemGit,
            environment: &self.environment,
            running: crate::VERSION,
        })
    }
}

impl Library for Installed {
    fn list(&self) -> Result<Value, String> {
        self.library()?.list()
    }

    fn read(&self, file: &MarketplaceFile) -> Result<Vec<u8>, String> {
        self.library()?
            .read(&file.marketplace, &file.path, file.commit.as_deref())
    }

    fn update(&self, marketplace: &str, ticket: Arc<Ticket>, done: Updating) {
        match Named::find(&self.environment, marketplace) {
            Err(told) => done(Err(told.plugin)),
            Ok(named) => drop(self.jobs().send(Job {
                named: self.shared.share(named),
                ticket,
                done,
            })),
        }
    }
}

pub type Routing = Routed<Host>;

pub struct Wiring {
    pub warnings: Vec<(PathBuf, String)>,
    pub waker: Notify,
    pub listing: Listing,
    pub shelf: Shelved,
    pub library: Stocked,
    pub stopping: Arc<Stopping>,
    pub clock: Clocked,
}

pub fn routed(wiring: Wiring) -> Routing {
    let signal = Arc::new(Signal::default());
    let raised = Arc::clone(&signal);
    let woken = Arc::clone(&wiring.waker);
    let notify: Notify = Arc::new(move || {
        raised.raise();
        woken();
    });
    let told = Arc::clone(&signal);
    let stopped: Listener = Arc::new(move |_| told.raise());
    wiring.stopping.listen(&stopped);
    let desktop = Desktop::new(crate::VERSION, Limits::default())
        .serving(Some(notify), wiring.listing)
        .storing(wiring.shelf)
        .reading(wiring.library)
        .timing(wiring.clock)
        .stopping(Arc::clone(&wiring.stopping));
    let host = Host {
        desktop,
        warnings: Rc::new(RefCell::new(wiring.warnings)),
        _stopped: stopped,
    };
    Routed::new(host)
        .halting(wiring.stopping)
        .notifying(wiring.waker, signal)
}

#[derive(Clone)]
pub struct Host {
    desktop: Desktop,
    warnings: Rc<RefCell<Vec<(PathBuf, String)>>>,
    _stopped: Listener,
}

impl Engine for Host {
    type Isolate = DesktopIsolate;

    fn start(&self, plugin: &Plugin) -> impl Future<Output = Result<DesktopIsolate, Failure>> {
        let mut warnings = self.warnings.borrow_mut();
        if let Some(index) = warnings
            .iter()
            .position(|(marketplace, _)| *marketplace == plugin.marketplace)
        {
            let (_, warning) = warnings.swap_remove(index);
            eprintln!("tx: {warning}");
        }
        future::ready(self.desktop.start(plugin))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process::Command,
        sync::{Arc, mpsc},
    };

    use serde_json::json;
    use tempfile::TempDir;
    use tx_market::git::Environment;
    use tx_plugin::{Admit, Library, Shelf, Ticket, Value, block_on};
    use tx_update::Named;

    use super::{Installed, Job, Storage, work};

    struct Shop {
        root: TempDir,
        environment: Environment,
    }

    impl Shop {
        fn new() -> Self {
            let root = tempfile::tempdir().expect("a directory");
            let environment = [
                ("PATH", env::var_os("PATH").unwrap_or_default()),
                ("XDG_DATA_HOME", root.path().into()),
                ("GIT_CONFIG_NOSYSTEM", "1".into()),
                ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
                ("GIT_AUTHOR_NAME", "tx test".into()),
                ("GIT_AUTHOR_EMAIL", "tx-test@example.invalid".into()),
                ("GIT_COMMITTER_NAME", "tx test".into()),
                ("GIT_COMMITTER_EMAIL", "tx-test@example.invalid".into()),
            ]
            .into_iter()
            .collect();
            let shop = Self { root, environment };
            let author = shop.author();
            fs::create_dir_all(author.join(".tx")).expect("a directory");
            fs::create_dir_all(shop.root.path().join("tx/marketplaces")).expect("a directory");
            fs::write(
                author.join(".tx/config.json"),
                r#"{"plugins": [{"name": "notes", "entry": "n.ts"}]}"#,
            )
            .expect("a manifest");
            shop.git(&author, &["init", "--quiet", "--initial-branch=main"]);
            shop.commit("first");
            let [from, to] = [author, shop.installed()].map(|path| path.display().to_string());
            shop.git(shop.root.path(), &["clone", "--quiet", &from, &to]);
            shop
        }

        fn author(&self) -> PathBuf {
            self.root.path().join("author")
        }

        fn installed(&self) -> PathBuf {
            self.root.path().join("tx/marketplaces/tools")
        }

        fn git(&self, directory: &Path, arguments: &[&str]) -> String {
            let output = Command::new("git")
                .args(arguments)
                .current_dir(directory)
                .env_clear()
                .envs(self.environment.iter())
                .output()
                .expect("git runs");
            assert!(output.status.success(), "{arguments:?}: {output:?}");
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }

        fn commit(&self, text: &str) -> String {
            let author = self.author();
            fs::write(author.join("n.ts"), text).expect("an entry");
            self.git(&author, &["add", "--all"]);
            self.git(&author, &["commit", "--quiet", "-m", text]);
            self.git(&author, &["rev-parse", "HEAD"])
        }

        fn open(&self) -> usize {
            let root = self.root.path().canonicalize().expect("a path");
            let git = root.join("tx/marketplaces/tools/.git");
            fs::read_dir("/proc/self/fd")
                .expect("the descriptors")
                .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
                .filter(|link| link.to_string_lossy().starts_with(&*git.to_string_lossy()))
                .count()
        }

        fn run(&self, jobs: Vec<Job>) {
            let (sender, receiver) = mpsc::channel();
            for job in jobs {
                sender.send(job).expect("the queue");
            }
            drop(sender);
            work(&self.environment, &receiver);
        }
    }

    fn job(
        shop: &Shop,
        done: impl FnOnce(Result<Value, String>) + Send + 'static,
    ) -> (Arc<Ticket>, Job) {
        let ticket = Arc::new(Ticket::default());
        let job = Job {
            named: Named::find(&shop.environment, "tools").expect("installed"),
            ticket: Arc::clone(&ticket),
            done: Box::new(done),
        };
        (ticket, job)
    }

    fn answering(
        answers: mpsc::Sender<Result<Value, String>>,
    ) -> impl FnOnce(Result<Value, String>) + Send + 'static {
        move |updated| answers.send(updated).expect("the test")
    }

    #[test]
    fn updates_run_in_the_order_asked_each_from_what_the_last_one_left() {
        let shop = Arc::new(Shop::new());
        let second = shop.commit("second");
        let (answers, answered) = mpsc::channel();
        let (other, first) = (Arc::clone(&shop), answering(answers.clone()));
        let (_, one) = job(&shop, move |updated| {
            other.commit("third");
            first(updated);
        });
        let (abandoned, two) = job(&shop, answering(answers.clone()));
        abandoned.abandon();
        let (_, three) = job(&shop, answering(answers));
        shop.run(vec![one, two, three]);
        let third = shop.git(&shop.author(), &["rev-parse", "HEAD"]);
        let answers: Vec<_> = answered.iter().collect();
        assert_eq!(
            answers,
            [&second, &third].map(|commit| Ok(json!({ "commit": commit, "moved": true })))
        );
        let left = shop.git(
            &shop.installed(),
            &["for-each-ref", "--format=%(objectname)", "refs/tx/held/"],
        );
        assert!(left.contains(&second), "{left}");
    }

    #[test]
    fn a_waiting_update_is_refused_when_its_marketplace_was_replaced() {
        for again in [false, true] {
            let shop = Arc::new(Shop::new());
            let other = Arc::clone(&shop);
            let (_, one) = job(&shop, move |_| {
                fs::remove_dir_all(other.installed()).expect("removed");
                if again {
                    let [from, to] =
                        [other.author(), other.installed()].map(|path| path.display().to_string());
                    other.git(other.root.path(), &["clone", "--quiet", &from, &to]);
                    other.commit("later");
                }
            });
            let (answers, answered) = mpsc::channel();
            let (_, two) = job(&shop, answering(answers));
            shop.run(vec![one, two]);
            assert_eq!(
                answered.recv().expect("an answer"),
                Err(String::from("no marketplace of that name is installed"))
            );
            if again {
                let later = shop.git(&shop.author(), &["rev-parse", "HEAD"]);
                let refs = shop.git(&shop.installed(), &["for-each-ref"]);
                assert!(!refs.contains(&later), "{refs}");
            }
        }
    }

    #[test]
    fn an_update_asked_for_is_queued_or_refused_at_once() {
        let shop = Shop::new();
        shop.git(&shop.installed(), &["config", "tx.pin", "main"]);
        let next = shop.commit("second");
        let installed = Installed::new(shop.environment.clone());
        let asked = |name: &str| {
            let (answers, answered) = mpsc::channel();
            installed.update(name, Arc::default(), Box::new(answering(answers)));
            answered.recv().expect("an answer")
        };
        assert_eq!(
            asked("tools"),
            Ok(json!({ "commit": next, "moved": true, "detail": "pinned" }))
        );
        assert_eq!(
            asked("gone"),
            Err(String::from("no marketplace of that name is installed"))
        );
    }

    fn occupied(installed: &Installed) -> mpsc::Sender<()> {
        let (reached, reaching) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let done = move |_| {
            reached.send(()).expect("the test");
            released.recv().expect("the end of the wait");
        };
        installed.update("tools", Arc::default(), Box::new(done));
        reaching.recv().expect("an update that is not over");
        release
    }

    #[test]
    fn updates_that_wait_for_one_clone_hold_it_open_once() {
        let shop = Shop::new();
        let installed = Installed::new(shop.environment.clone());
        let release = occupied(&installed);
        let (answers, answered) = mpsc::channel();
        for asked in 1..=64 {
            let ticket = Arc::new(Ticket::default());
            let done = answering(answers.clone());
            installed.update("tools", Arc::clone(&ticket), Box::new(done));
            if asked % 32 != 0 {
                ticket.abandon();
            }
        }
        drop(answers);
        assert_eq!(shop.open(), 1);
        release.send(()).expect("the update that is not over");
        let first = shop.git(&shop.author(), &["rev-parse", "HEAD"]);
        let answers: Vec<_> = answered.iter().collect();
        assert_eq!(
            answers,
            [(); 2].map(|()| Ok(json!({ "commit": first, "moved": false })))
        );
        assert_eq!(shop.open(), 0);
    }

    #[test]
    fn a_clone_replaced_between_two_waiting_updates_is_told_apart() {
        let shop = Shop::new();
        let installed = Installed::new(shop.environment.clone());
        let release = occupied(&installed);
        let (answers, answered) = mpsc::channel();
        let ask = || {
            let done = answering(answers.clone());
            installed.update("tools", Arc::default(), Box::new(done));
        };
        ask();
        fs::remove_dir_all(shop.installed()).expect("removed");
        let [from, to] = [shop.author(), shop.installed()].map(|path| path.display().to_string());
        shop.git(shop.root.path(), &["clone", "--quiet", &from, &to]);
        ask();
        ask();
        assert_eq!(shop.open(), 2);
        release.send(()).expect("the update that is not over");
        let first = shop.git(&shop.author(), &["rev-parse", "HEAD"]);
        let current = Ok(json!({ "commit": first, "moved": false }));
        let absent = Err(String::from("no marketplace of that name is installed"));
        for expected in [absent, current.clone(), current] {
            assert_eq!(answered.recv().expect("an answer"), expected);
        }
        assert_eq!(shop.open(), 0);
    }

    fn refused() -> Admit {
        Box::new(|_| Err(String::from("refused")))
    }

    #[test]
    fn without_a_data_directory_storage_fails_with_the_reason() {
        let storage = Storage::locate(&Environment::default());
        let reason = String::from(
            "cannot locate the data directory: neither XDG_DATA_HOME nor HOME is an absolute path",
        );
        assert_eq!(
            block_on(storage.read("tools/notes", "k")),
            Err(reason.clone())
        );
        assert_eq!(
            block_on(storage.write("tools/notes", "k", "1", refused())),
            Err(reason.clone())
        );
        assert_eq!(
            block_on(storage.remove("tools/notes", "k")),
            Err(reason.clone())
        );
        assert_eq!(block_on(storage.keys("tools/notes")), Err(reason));
    }

    #[test]
    fn a_refused_write_and_a_path_in_the_way_change_nothing() {
        let data = tempfile::tempdir().expect("a data directory");
        let storage = Storage::locate(
            &[("XDG_DATA_HOME", data.path().as_os_str())]
                .into_iter()
                .collect::<Environment>(),
        );
        assert_eq!(
            block_on(storage.write("tools/notes", "k", "1", refused())),
            Err(String::from("refused"))
        );
        assert_eq!(block_on(storage.keys("tools/notes")), Ok(Vec::new()));
        let marketplace = data.path().join("tx/storage/tools");
        fs::create_dir_all(&marketplace).expect("the marketplace's directory");
        fs::write(marketplace.join("notes"), "in the way").expect("a file in the way");
        assert!(block_on(storage.write("tools/notes", "k", "1", refused())).is_err());
        assert_eq!(
            fs::read_to_string(marketplace.join("notes")).expect("the file in the way"),
            "in the way"
        );
    }
}
