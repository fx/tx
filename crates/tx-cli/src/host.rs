use std::{cell::RefCell, future, path::PathBuf, rc::Rc};

use tx_plugin::{Desktop, DesktopIsolate, Engine, Failure, Limits, Listing, Notify, Plugin};

#[derive(Clone)]
pub struct Host {
    desktop: Desktop,
    warnings: Rc<RefCell<Vec<(PathBuf, String)>>>,
}

impl Host {
    pub fn new(warnings: Vec<(PathBuf, String)>, notify: Notify, listing: Listing) -> Self {
        Self {
            desktop: Desktop::new(crate::VERSION, Limits::default()).serving(Some(notify), listing),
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
