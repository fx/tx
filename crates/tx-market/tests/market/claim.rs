use std::{
    ffi::OsStr,
    fs::{self, TryLockError},
    io,
    os::unix::fs::symlink,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use rustix::fs::{CWD, FileType, Mode, mknodat};
use tx_market::{
    claim::{Claim, Entry, Refused},
    git::{Git, SystemGit},
};

use crate::support::Sandbox;

fn repository(sandbox: &Sandbox, name: &str) -> std::path::PathBuf {
    let path = sandbox.store().path(name);
    fs::create_dir_all(path.join(".git")).expect("a repository");
    path
}

fn said(refused: Result<(), Refused>) -> String {
    refused.map_or_else(|refused| refused.to_string(), |()| String::new())
}

const BUSY: &str = "it is being updated or removed by another tx; run it again";
const REPLACED: &str = "it was removed or installed again meanwhile; run it again";

#[test]
fn a_claim_is_taken_once() {
    let sandbox = Sandbox::new();
    let path = repository(&sandbox, "tools");
    let [one, two] = [(), ()].map(|()| Claim::of(&path).expect("a claim"));
    assert_eq!(said(one.take()), "");
    assert_eq!(said(one.take()), "");
    assert_eq!(said(two.take()), BUSY);
    drop(one);
    assert_eq!(said(two.take()), "");
    assert_eq!(fs::read_dir(path.join(".git")).expect("empty").count(), 0);
}

#[test]
fn a_claim_on_what_became_a_reference_is_refused() {
    let sandbox = Sandbox::new();
    let path = repository(&sandbox, "tools");
    let claim = Claim::of(&path).expect("a claim");
    assert_eq!(said(claim.check()), "");
    let away = sandbox.path("away");
    fs::rename(&path, &away).expect("the marketplace goes");
    symlink(&away, &path).expect("a reference to it");
    assert_eq!(said(claim.check()), REPLACED);
    assert_eq!(said(claim.take()), REPLACED);
}

#[test]
fn a_claim_on_what_is_no_directory_is_refused_at_once() {
    let sandbox = Sandbox::new();
    let path = sandbox.store().path("tools");
    fs::create_dir_all(&path).expect("a directory");
    let git = path.join(".git");
    mknodat(CWD, &git, FileType::Fifo, Mode::RWXU, 0).expect("a pipe");
    assert_eq!(
        said(Claim::of(&path).map(drop)),
        "its .git directory cannot be locked: Not a directory (os error 20)"
    );
}

#[test]
fn a_claim_on_what_is_gone_is_refused() {
    let sandbox = Sandbox::new();
    let path = repository(&sandbox, "tools");
    let claim = Claim::of(&path).expect("a claim");
    fs::remove_dir_all(&path).expect("removed");
    assert_eq!(said(claim.take()), REPLACED);
    repository(&sandbox, "tools");
    assert_eq!(said(claim.take()), REPLACED);
    fs::remove_dir_all(&path).expect("removed");
    assert_eq!(
        said(Claim::of(&path).map(drop)),
        "its .git directory cannot be locked: No such file or directory (os error 2)"
    );
    assert_eq!(
        said(Err(Refused::Lock(TryLockError::Error(io::Error::other(
            "no locks"
        ))))),
        "its .git directory cannot be locked: no locks"
    );
}

#[test]
fn only_what_was_looked_up_is_secured() {
    let sandbox = Sandbox::new();
    let path = repository(&sandbox, "tools");
    let look = || Entry::look(path.clone()).expect("an entry");
    let secured = |found: &Entry| found.secure().map(|claim| claim.is_some());
    let cloned = look();
    assert!(matches!(secured(&cloned), Ok(true)));
    fs::remove_dir_all(&path).expect("removed");
    assert!(matches!(secured(&cloned), Err(Refused::Replaced)));
    repository(&sandbox, "tools");
    assert!(matches!(secured(&cloned), Err(Refused::Replaced)));
    fs::remove_dir_all(&path).expect("removed");
    symlink(sandbox.path("work"), &path).expect("a reference");
    let referenced = look();
    assert!(matches!(secured(&referenced), Ok(false)));
    assert!(matches!(secured(&cloned), Err(Refused::Replaced)));
    fs::remove_file(&path).expect("removed");
    symlink(sandbox.path("work"), &path).expect("the reference again");
    assert!(matches!(secured(&referenced), Err(Refused::Replaced)));
    fs::remove_file(&path).expect("removed");
    fs::create_dir(&path).expect("a directory");
    assert!(matches!(secured(&look()), Ok(false)));
}

fn leader(argument: &Path) -> Option<String> {
    let wanted = argument.as_os_str().as_encoded_bytes();
    fs::read_dir("/proc")
        .expect("the processes")
        .filter_map(Result::ok)
        .find_map(|entry| {
            let line = fs::read(entry.path().join("cmdline")).ok()?;
            line.split(|byte| *byte == 0)
                .any(|argument| argument == wanted)
                .then_some(())?;
            let status = fs::read_to_string(entry.path().join("stat")).ok()?;
            let (_, fields) = status.rsplit_once(") ")?;
            let process = entry.file_name().into_string().ok()?;
            (fields.split(' ').nth(2)? == process).then_some(process)
        })
}

fn until<T>(mut found: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(found) = found() {
            return found;
        }
        assert!(Instant::now() < end, "it did not happen in time");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_git_that_is_carried_holds_the_lock_in_a_group_of_its_own() {
    let sandbox = Sandbox::new();
    let path = repository(&sandbox, "tools");
    let pipe = sandbox.path("pipe");
    mknodat(CWD, &pipe, FileType::Fifo, Mode::RWXU, 0).expect("a pipe");
    let claim = Claim::of(&path).expect("a claim");
    let other = Claim::of(&path).expect("another claim");
    claim.take().expect("the lock");
    let lock = claim.lock().try_clone().expect("a descriptor");
    let environment = sandbox.environment();
    let (directory, file) = (sandbox.path("work"), pipe.clone());
    let running = thread::spawn(move || {
        let arguments = ["config", "--list", "--file"].map(OsStr::new);
        let arguments: Vec<_> = arguments.into_iter().chain([file.as_os_str()]).collect();
        SystemGit.carry(&directory, &arguments, &environment, &lock)
    });
    let process = until(|| leader(&pipe));
    let descriptor = Path::new("/proc").join(process);
    assert_eq!(
        fs::read_link(descriptor.join("fd/0")).expect("its input"),
        path.join(".git").canonicalize().expect("a path")
    );
    let held = fs::read_to_string(descriptor.join("fdinfo/0")).expect("its input");
    assert!(held.contains("FLOCK"), "{held}");
    assert_eq!(said(other.take()), BUSY);
    fs::write(&pipe, "[broken").expect("the end of the wait");
    let output = running.join().expect("no panic").expect("git ran");
    assert!(!output.status.success());
    let printed = String::from_utf8_lossy(&output.stderr);
    assert!(printed.contains("bad config line"), "{printed}");
    drop(claim);
    assert_eq!(said(other.take()), "");
}
