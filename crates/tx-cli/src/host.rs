use std::{
    cell::RefCell,
    future,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use tx_market::{document, git::Environment, store::Store};
use tx_plugin::{
    Change, Desktop, DesktopIsolate, Engine, Entry, Failure, Limits, Listing, Notify, Plugin,
    Routed, Shelf, Shelved, Signal,
};

pub struct Document(Result<PathBuf, String>);

impl Document {
    pub fn locate(environment: &Environment) -> Self {
        Self(Store::locate(environment).map(|store| store.document()))
    }

    fn path(&self) -> Result<&Path, String> {
        self.0.as_deref().map_err(String::clone)
    }
}

impl Shelf for Document {
    fn entry(&self, scope: &str) -> Result<Entry, String> {
        document::entry(self.path()?, scope)
    }

    fn change(&self, scope: &str, change: Change<'_>) -> Result<(), String> {
        document::change_entry(self.path()?, scope, change)
    }
}

pub type Routing = Routed<Host>;

pub fn routed(
    warnings: Vec<(PathBuf, String)>,
    waker: Notify,
    listing: Listing,
    shelf: Shelved,
) -> Routing {
    let signal = Arc::new(Signal::default());
    let raised = Arc::clone(&signal);
    let woken = Arc::clone(&waker);
    let notify: Notify = Arc::new(move || {
        raised.raise();
        woken();
    });
    Routed::new(Host::new(warnings, notify, listing, shelf)).notifying(waker, signal)
}

#[derive(Clone)]
pub struct Host {
    desktop: Desktop,
    warnings: Rc<RefCell<Vec<(PathBuf, String)>>>,
}

impl Host {
    pub fn new(
        warnings: Vec<(PathBuf, String)>,
        notify: Notify,
        listing: Listing,
        shelf: Shelved,
    ) -> Self {
        Self {
            desktop: Desktop::new(crate::VERSION, Limits::default())
                .serving(Some(notify), listing)
                .storing(shelf),
            warnings: Rc::new(RefCell::new(warnings)),
        }
    }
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
    use tx_market::git::Environment;
    use tx_plugin::Shelf;

    use super::Document;

    #[test]
    fn without_a_data_directory_storage_fails_with_the_reason() {
        let document = Document::locate(&Environment::default());
        let reason =
            "cannot locate the data directory: neither XDG_DATA_HOME nor HOME is an absolute path";
        assert_eq!(document.entry("tools/notes"), Err(reason.to_owned()));
        assert_eq!(
            document.change("tools/notes", &mut |_| true),
            Err(reason.to_owned())
        );
    }
}
