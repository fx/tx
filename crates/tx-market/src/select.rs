use crate::{
    checkout::Checkout,
    compatibility::{excluding, unsatisfied},
    manifest::{Declaration, ManifestError, Release},
    version::Version,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    Tip,
    History {
        commit: String,
        version: String,
        tip: String,
        range: String,
    },
    Nothing {
        tip: String,
        range: String,
        reason: Option<String>,
    },
}

#[must_use]
pub fn describe(checkout: &Checkout<'_>, commit: &str, version: Option<&Version>) -> String {
    match version {
        Some(version) => version.to_string(),
        None => checkout.label(commit).unwrap_or(commit.to_owned()),
    }
}

#[must_use]
pub fn compatible(checkout: &Checkout<'_>, commit: &str, running: &str) -> bool {
    checkout
        .manifest_at(commit)
        .is_ok_and(|manifest| unsatisfied(&manifest, running).is_none())
}

fn candidate<'a>(declaration: &'a Declaration, running: &str) -> Option<&'a Release> {
    let running = Version::parse(running)?;
    declaration
        .versions
        .iter()
        .filter(|release| !release.version.has_prerelease() && release.tx.range.matches(&running))
        .max_by(|left, right| left.version.precedence(&right.version))
}

fn usable(checkout: &Checkout<'_>, release: &Release, running: &str) -> Result<(), String> {
    let claim = format!(
        "versions names {} as supporting tx {}",
        release.version, release.tx.text
    );
    if !checkout.contains(&release.commit) && checkout.fetch_commit(&release.commit).is_err() {
        return Err(format!(
            "{claim}, but the remote does not serve its commit {}",
            release.commit
        ));
    }
    let manifest = checkout.manifest_at(&release.commit).map_err(|error| {
        let problem = match error {
            ManifestError::Content(_) => "is invalid",
            ManifestError::Missing | ManifestError::Path(_) | ManifestError::Unread { .. } => {
                "cannot be read"
            }
        };
        format!("{claim}, but the manifest of its commit {problem}: {error}")
    })?;
    match unsatisfied(&manifest, running) {
        None => Ok(()),
        Some(range) => Err(format!("{claim}, but its commit declares tx {range}")),
    }
}

#[must_use]
pub fn select(checkout: &Checkout<'_>, tip: &str, running: &str) -> Selection {
    let Ok(declaration) = checkout.declaration_at(tip) else {
        return Selection::Tip;
    };
    let Some(range) = excluding(declaration.tx.as_ref(), running) else {
        return Selection::Tip;
    };
    let described = describe(checkout, tip, declaration.version.as_ref());
    let Some(release) = candidate(&declaration, running) else {
        return Selection::Nothing {
            tip: described,
            range: range.to_owned(),
            reason: None,
        };
    };
    match usable(checkout, release, running) {
        Ok(()) => Selection::History {
            commit: release.commit.clone(),
            version: release.version.to_string(),
            tip: described,
            range: range.to_owned(),
        },
        Err(reason) => Selection::Nothing {
            tip: described,
            range: range.to_owned(),
            reason: Some(reason),
        },
    }
}
