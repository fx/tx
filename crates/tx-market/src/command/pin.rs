use std::path::PathBuf;

use super::Context;
use crate::{
    checkout::{Checkout, is_repository},
    compatibility::unsatisfied,
    store::{Kind, Store},
};

fn checkout_of(store: &Store, name: &str) -> Result<PathBuf, String> {
    let installed = store
        .installed()
        .map_err(|error| format!("cannot read {}: {error}", store.marketplaces().display()))?;
    let found = installed
        .into_iter()
        .find(|installed| installed.name == name)
        .ok_or_else(|| format!("marketplace {name} is not installed"))?;
    match found.kind {
        Kind::Checkout if is_repository(&found.path) => Ok(found.path),
        Kind::Reference(_) => Err(format!(
            "marketplace {name} references a local directory, which is live; there is no version to pin it to"
        )),
        Kind::Checkout | Kind::Unrecognised => Err(format!(
            "marketplace {name} is neither a Git checkout nor a reference to a directory"
        )),
    }
}

impl Context<'_> {
    fn pin(&mut self, store: &Store, name: &str, reference: &str) -> Result<(), String> {
        let path = checkout_of(store, name)?;
        let environment = self.environment.clone();
        let checkout = Checkout::new(self.git, &path, &environment);
        let kept = "its pin was left as it is";
        checkout.fetch().map_err(|message| {
            format!("cannot fetch the remote of marketplace {name}: {message}; {kept}")
        })?;
        let resolved = checkout.resolve(reference).ok_or_else(|| {
            format!(
                "the remote of marketplace {name} publishes no tag, branch or commit named {reference}; {kept}"
            )
        })?;
        let label = checkout.label(&resolved.commit)?;
        checkout.set_pin(reference)?;
        self.say(&format!(
            "Pinned marketplace {name} to {reference} ({label}); `tx update` moves it there."
        ));
        if let Ok(manifest) = checkout.manifest_at(&resolved.commit)
            && let Some(range) = unsatisfied(&manifest, &self.version)
        {
            self.warn(&format!(
                "warning: marketplace {name} at {reference} requires tx {range}, but this is tx {}; its plugins will be refused under this tx",
                self.version
            ));
        }
        Ok(())
    }

    pub(super) fn command_pin(&mut self, store: &Store, arguments: &[String]) -> u8 {
        let [name, reference] = arguments else {
            return self.usage();
        };
        if reference.is_empty() {
            return self.fail("the ref to pin to must not be empty");
        }
        match self.pin(store, name, reference) {
            Ok(()) => 0,
            Err(message) => self.fail(&message),
        }
    }

    pub(super) fn command_unpin(&mut self, store: &Store, arguments: &[String]) -> u8 {
        let [name] = arguments else {
            return self.usage();
        };
        let cleared = checkout_of(store, name)
            .and_then(|path| Checkout::new(self.git, &path, &self.environment).clear_pin());
        match cleared {
            Ok(true) => {
                self.say(&format!(
                    "Unpinned marketplace {name}; `tx update` tracks its remote's default branch again."
                ));
                0
            }
            Ok(false) => {
                self.say(&format!("Marketplace {name} is not pinned."));
                0
            }
            Err(message) => self.fail(&message),
        }
    }
}
