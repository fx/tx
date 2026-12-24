use std::{cell::RefCell, future, path::PathBuf, rc::Rc, sync::Arc};

use tx_market::{
    git::{Environment, SystemGit},
    library, storage,
    store::Store,
};
use tx_plugin::{
    Admit, Clocked, Desktop, DesktopIsolate, Engine, Failure, Library, Limits, Listener, Listing,
    MarketplaceFile, Notify, Plugin, Routed, Shelf, Shelved, Shelving, Signal, Sizes, Stocked,
    Stopping, Value,
};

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

pub struct Installed(pub Environment);

impl Installed {
    fn library(&self) -> Result<library::Library<'_>, String> {
        Ok(library::Library {
            store: Store::locate(&self.0)?,
            git: &SystemGit,
            environment: &self.0,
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
    use std::fs;

    use tx_market::git::Environment;
    use tx_plugin::{Admit, Shelf, block_on};

    use super::Storage;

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
