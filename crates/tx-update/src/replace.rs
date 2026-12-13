use std::{
    ffi::OsStr,
    fmt::Write as _,
    fs,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
};

use reqwest::blocking::Client;
use sha2::{Digest, Sha256};
use tx_market::git::Environment;

use crate::{
    Outcome,
    programs::Programs,
    release::{self, Release},
};

pub struct Replacement<'a> {
    pub client: &'a Client,
    pub release: &'a Release,
    pub platform: &'a str,
    pub programs: &'a dyn Programs,
    pub location: &'a Path,
    pub environment: &'a Environment,
}

struct Hashing<'a> {
    file: &'a mut dyn Write,
    hasher: Sha256,
}

impl Write for Hashing<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.file.write(bytes)?;
        self.hasher.update(&bytes[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[must_use]
pub fn checksum<'a>(sums: &'a str, asset: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (sum, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim_start();
        (name.strip_prefix('*').unwrap_or(name) == asset).then_some(sum)
    })
}

fn version(
    programs: &dyn Programs,
    path: &Path,
    environment: &Environment,
) -> Result<String, String> {
    let output = release::reason(
        programs.run(path.as_os_str(), &[OsStr::new("--version")], environment),
        format_args!("{} could not be run", path.display()),
    )?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(format!("{} exited with {}", path.display(), output.status))
    }
}

pub fn replace(replacement: &Replacement<'_>) -> Outcome {
    match attempt(replacement) {
        Ok(outcome) | Err(outcome) => outcome,
    }
}

fn failed(message: String) -> Outcome {
    Outcome::Failed(message)
}

fn attempt(replacement: &Replacement<'_>) -> Result<Outcome, Outcome> {
    let Replacement {
        client,
        release,
        platform,
        programs,
        location,
        environment,
    } = replacement;
    let tag = &release.tag;
    let asset = format!("tx-{platform}");
    let sums_url = release
        .asset("SHA256SUMS")
        .ok_or(failed(format!("release {tag} publishes no SHA256SUMS")))?;
    let sums = release::fetch(client, sums_url).map_err(failed)?;
    let expected = checksum(&sums, &asset)
        .ok_or(failed(format!(
            "the SHA256SUMS of release {tag} lists no {asset}"
        )))?
        .to_ascii_lowercase();
    let url = release
        .asset(&asset)
        .ok_or(failed(format!("release {tag} publishes no {asset}")))?;
    let directory = location.parent().unwrap_or(location);
    let mut staged = release::reason(
        tempfile::Builder::new()
            .prefix(".tx-update-")
            .tempfile_in(directory),
        format_args!(
            "cannot write the new executable beside {}; tx does not acquire privileges, so run the update as a user who can write to {}",
            location.display(),
            directory.display()
        ),
    )
    .map_err(failed)?;
    let mut hashing = Hashing {
        file: staged.as_file_mut(),
        hasher: Sha256::new(),
    };
    release::download(client, url, &mut hashing).map_err(failed)?;
    release::reason(hashing.flush(), "cannot write the new executable").map_err(failed)?;
    let actual = hashing
        .hasher
        .finalize()
        .iter()
        .fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        });
    if actual != expected {
        return Err(failed(format!(
            "the downloaded {asset} does not match its published checksum: SHA256SUMS lists {expected}, the download hashes to {actual}"
        )));
    }
    release::reason(
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755)),
        "cannot make the new executable executable",
    )
    .map_err(failed)?;
    let staged = staged.into_temp_path();
    let published = format!("tx {}", release.version);
    let reported = version(*programs, &staged, environment).map_err(failed)?;
    if reported != published {
        return Err(failed(format!(
            "the downloaded {asset} reports {reported:?} rather than {published:?}; nothing was replaced"
        )));
    }
    staged.persist(location).map_err(|failure| {
        failed(format!(
            "cannot move the new executable onto {}: {}",
            location.display(),
            failure.error
        ))
    })?;
    Ok(match version(*programs, location, environment) {
        Ok(observed) => Outcome::Applied(
            format!("updated; {} now reports {observed}", location.display()),
            Vec::new(),
        ),
        Err(message) => Outcome::Applied(
            format!(
                "replaced {}, but its version could not be read: {message}",
                location.display()
            ),
            Vec::new(),
        ),
    })
}
