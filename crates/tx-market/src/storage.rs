use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};

use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde_json::value::RawValue;

use crate::{describe, store::Store};

const SUFFIX: &str = ".json";
const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
const COMPLETE: &str = ".removed";

fn kept(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

#[must_use]
pub fn escaped(key: &str) -> String {
    let mut name = String::with_capacity(key.len());
    for byte in key.bytes() {
        if kept(byte) {
            name.push(char::from(byte));
        } else {
            name.push('%');
            name.push(char::from(DIGITS[usize::from(byte >> 4)]));
            name.push(char::from(DIGITS[usize::from(byte & 15)]));
        }
    }
    name
}

#[must_use]
pub fn file_name(key: &str) -> String {
    format!("{}{SUFFIX}", escaped(key))
}

#[must_use]
pub fn key_of(name: &str) -> Option<String> {
    let stem = name.strip_suffix(SUFFIX)?;
    let mut bytes = Vec::with_capacity(stem.len());
    let mut rest = stem.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte == b'%' {
            let digits = after.get(..2)?;
            let digits = std::str::from_utf8(digits).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
            rest = &after[2..];
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    let key = String::from_utf8(bytes).ok()?;
    (escaped(&key) == stem).then_some(key)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measured {
    pub keys: usize,
    pub total: u64,
    pub replaced: Option<u64>,
}

fn absent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound | ErrorKind::InvalidFilename
    )
}

fn length(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

pub fn values(directory: &Path) -> Result<Vec<(String, u64)>, String> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return describe(
                Err(error),
                format_args!("cannot read {}", directory.display()),
            );
        }
    };
    let mut values = Vec::new();
    for entry in entries {
        let entry = describe(entry, format_args!("cannot read {}", directory.display()))?;
        let Some(key) = entry.file_name().to_str().and_then(key_of) else {
            continue;
        };
        if let Ok(metadata) = fs::metadata(entry.path())
            && metadata.is_file()
        {
            values.push((key, metadata.len()));
        }
    }
    values.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    Ok(values)
}

pub fn keys(directory: &Path) -> Result<Vec<String>, String> {
    Ok(values(directory)?.into_iter().map(|(key, _)| key).collect())
}

pub fn measure(directory: &Path, key: &str) -> Result<Measured, String> {
    let mut measured = Measured::default();
    for (held, size) in values(directory)? {
        let size = length(held.len()).saturating_add(size);
        measured.keys += 1;
        measured.total = measured.total.saturating_add(size);
        if held == key {
            measured.replaced = Some(size);
        }
    }
    Ok(measured)
}

pub fn read(directory: &Path, key: &str) -> Result<Option<String>, String> {
    let path = directory.join(file_name(key));
    let bytes = match fs::read(&path) {
        Err(error) if absent(&error) => return Ok(None),
        read => describe(read, format_args!("cannot read {}", path.display()))?,
    };
    let text = String::from_utf8(bytes).map_err(|error| {
        format!(
            "{} is not valid JSON: {}",
            path.display(),
            error.utf8_error()
        )
    })?;
    serde_json::from_str::<&RawValue>(&text)
        .map_err(|error| format!("{} is not valid JSON: {error}", path.display()))?;
    Ok(Some(text))
}

pub fn write(directory: &Path, key: &str, text: &str) -> Result<(), String> {
    let path = directory.join(file_name(key));
    let written = fs::create_dir_all(directory)
        .and_then(|()| {
            tempfile::Builder::new()
                .prefix(".tx-")
                .suffix(".tmp")
                .tempfile_in(directory)
        })
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.as_file().sync_all()?;
            file.persist(&path)
                .map(drop)
                .map_err(|failure| failure.error)
        });
    describe(written, format_args!("cannot write {}", path.display()))
}

pub fn remove(directory: &Path, key: &str) -> Result<(), String> {
    let path = directory.join(file_name(key));
    match fs::remove_file(&path) {
        Err(error) if absent(&error) => Ok(()),
        removed => describe(removed, format_args!("cannot remove {}", path.display())),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Aside {
    from: PathBuf,
    holder: PathBuf,
    moved: PathBuf,
}

impl Aside {
    #[must_use]
    pub fn holder(&self) -> &Path {
        &self.holder
    }
}

fn holder(removed: &Path, name: &str) -> io::Result<PathBuf> {
    let mut number = 1_u64;
    loop {
        let candidate = removed.join(format!("{name}.{number}"));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

pub fn set_aside(store: &Store, name: &str) -> Result<Option<Aside>, String> {
    let from = store.storage().join(name);
    let cannot = |error: io::Error| {
        format!(
            "cannot move the values stored by the plugins of marketplace {name} out of {}: {error}",
            from.display()
        )
    };
    match fs::symlink_metadata(&from) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        metadata => metadata.map_err(cannot)?,
    };
    let removed = store.removed();
    let holder = fs::create_dir_all(&removed)
        .and_then(|()| holder(&removed, name))
        .map_err(cannot)?;
    let moved = holder.join(name);
    if let Err(error) = fs::rename(&from, &moved) {
        drop(fs::remove_dir(&holder));
        return Err(cannot(error));
    }
    Ok(Some(Aside {
        from,
        holder,
        moved,
    }))
}

#[must_use]
pub fn undo(aside: Option<Aside>) -> String {
    let Some(aside) = aside else {
        return String::new();
    };
    match renameat_with(CWD, &aside.moved, CWD, &aside.from, RenameFlags::NOREPLACE) {
        Ok(()) => {
            drop(fs::remove_dir(&aside.holder));
            String::new()
        }
        Err(error) => format!(
            "; the values its plugins stored could not be moved back to {} and are kept in {}: {}",
            aside.from.display(),
            aside.moved.display(),
            io::Error::from(error)
        ),
    }
}

fn deleted(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        _ => fs::remove_file(path),
    }
}

fn holds_values(path: &Path) -> bool {
    match fs::read_dir(path) {
        Ok(entries) => entries.flatten().any(|entry| entry.file_name() != COMPLETE),
        Err(error) => error.kind() != ErrorKind::NotFound,
    }
}

fn empty(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
        && fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
}

fn completed(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
        && fs::symlink_metadata(path.join(COMPLETE)).is_ok_and(|metadata| metadata.is_file())
}

fn emptied(holder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(holder)? {
        let path = entry?.path();
        if path.file_name() != Some(COMPLETE.as_ref()) {
            deleted(&path)?;
        }
    }
    fs::remove_file(holder.join(COMPLETE))?;
    fs::remove_dir(holder)
}

#[must_use]
pub fn sweep(store: &Store) -> Vec<String> {
    let removed = store.removed();
    let entries = match fs::read_dir(&removed) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            return vec![format!(
                "cannot read {} to delete the values of removed marketplaces: {error}",
                removed.display()
            )];
        }
    };
    let mut left = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if empty(&path) {
            drop(fs::remove_dir(&path));
            continue;
        }
        if !completed(&path) {
            continue;
        }
        if let Err(error) = emptied(&path)
            && holds_values(&path)
        {
            left.push(format!(
                "the values stored by a removed marketplace are left in {}, which could not be deleted: {error}",
                path.display()
            ));
        }
    }
    left.sort();
    left
}

#[must_use]
pub fn finish(store: &Store, aside: Option<Aside>) -> Vec<String> {
    let unmarked = aside.and_then(|aside| {
        fs::File::create_new(aside.holder.join(COMPLETE))
            .err()
            .map(|error| (aside.holder, error))
    });
    let mut left = sweep(store);
    if let Some((holder, error)) = unmarked
        && !completed(&holder)
        && holds_values(&holder)
    {
        left.insert(
            0,
            format!(
                "the values stored by the removed marketplace are left in {}, which could not be marked for deletion and is kept until you delete it: {error}",
                holder.display()
            ),
        );
    }
    left
}
