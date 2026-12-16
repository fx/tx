use std::{
    cell::RefCell,
    fs, io,
    os::unix::{
        fs::{FileTypeExt, MetadataExt, PermissionsExt, symlink},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    slice,
};

use rustix::{
    fs::{CWD, Mode, OFlags, openat},
    io::Errno,
};
use tempfile::TempDir;
use tx_control::{Bound, Kind, Step, acceptable, admitted, replaceable, temporary, user};

fn private() -> TempDir {
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))
        .expect("the directory is the user's alone");
    directory
}

fn subdirectory(root: &Path, name: &str, mode: u32) -> PathBuf {
    let path = root.join(name);
    fs::create_dir(&path).expect("a directory");
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("its mode is set");
    path
}

fn refused(path: &Path) -> String {
    let refusal = Bound::bind(path, user())
        .err()
        .expect("the path is refused");
    assert!(
        refusal.starts_with(&format!("cannot serve {}: ", path.display())),
        "{refusal}"
    );
    refusal
}

fn opened(path: &Path) -> rustix::fd::OwnedFd {
    openat(
        CWD,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .expect("the directory opens")
}

fn stale(path: &Path) {
    drop(UnixListener::bind(path).expect("a socket nothing will answer on"));
    assert!(
        fs::symlink_metadata(path)
            .expect("a stale socket")
            .file_type()
            .is_socket()
    );
}

#[test]
fn the_socket_is_owner_only_answers_while_bound_and_is_removed_when_dropped() {
    let directory = private();
    let path = directory.path().join("tx.sock");
    let (bound, listener) = Bound::bind(&path, user()).expect("the socket is bound");
    let metadata = fs::symlink_metadata(&path).expect("the socket exists");
    assert!(metadata.file_type().is_socket());
    assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    assert_eq!(metadata.uid(), user());
    let client = UnixStream::connect(&path).expect("the socket answers");
    let (accepted, _) = listener.accept().expect("the connection is accepted");
    drop((client, accepted));
    drop(bound);
    assert!(!path.exists());
}

#[test]
fn binding_and_connecting_go_through_the_open_directory_however_its_path_changes() {
    let root = private();
    let first = subdirectory(root.path(), "first", 0o700);
    let directory = opened(&first);
    let moved = root.path().join("moved");
    fs::rename(&first, &moved).expect("the directory is renamed after it was opened");
    let (bound, _listener) =
        Bound::within(directory, "tx.sock".as_ref(), user(), &temporary, &|_| {
            Ok(())
        })
        .expect("the socket is bound");
    assert!(moved.join("tx.sock").exists());
    assert!(!first.exists());
    UnixStream::connect(moved.join("tx.sock")).expect("the socket answers at its new path");
    let again = opened(&moved);
    fs::rename(&moved, root.path().join("again")).expect("the directory moves once more");
    let live = Bound::within(again, "tx.sock".as_ref(), user(), &temporary, &|_| Ok(()))
        .err()
        .expect("a live socket is refused");
    assert_eq!(
        live,
        "cannot serve tx.sock: a socket that something answers on is there; it is left as it was"
    );
    drop(bound);
    assert!(!root.path().join("again/tx.sock").exists());
}

#[test]
fn a_name_that_fits_through_the_open_directory_binds_and_a_longer_one_is_refused() {
    let directory = private();
    let fits = directory.path().join("a".repeat(80));
    let (bound, _listener) = Bound::bind(&fits, user()).expect("an 80-byte name binds");
    drop(bound);
    let long = directory.path().join("b".repeat(93));
    assert!(refused(&long).ends_with(": the name is too long for a socket"));
    assert!(!long.exists());
}

#[test]
fn a_file_a_directory_and_links_in_the_way_are_left_as_they_were() {
    let directory = private();
    let file = directory.path().join("notes.sock");
    fs::write(&file, "notes").expect("a regular file");
    assert!(
        refused(&file).ends_with(": a file that is not a socket is there; it is left as it was")
    );
    assert_eq!(fs::read_to_string(&file).expect("the file"), "notes");
    let inner = subdirectory(directory.path(), "inner.sock", 0o700);
    assert!(refused(&inner).ends_with(": a directory is there; it is left as it was"));
    assert!(inner.is_dir());
    let target = directory.path().join("target.sock");
    stale(&target);
    let link = directory.path().join("link.sock");
    symlink(&target, &link).expect("a link to a socket");
    assert!(refused(&link).ends_with(": a symbolic link is there; it is left as it was"));
    assert_eq!(fs::read_link(&link).expect("the link"), target);
    assert!(
        fs::symlink_metadata(&target)
            .expect("its target")
            .file_type()
            .is_socket()
    );
    let dangling = directory.path().join("dangling.sock");
    symlink(directory.path().join("nothing"), &dangling).expect("a link to nothing");
    assert!(refused(&dangling).ends_with(": a symbolic link is there; it is left as it was"));
    assert!(fs::symlink_metadata(&dangling).is_ok());
    assert!(!directory.path().join("nothing").exists());
}

#[test]
fn a_live_socket_is_left_and_a_stale_one_is_replaced_owner_only() {
    let directory = private();
    let live = directory.path().join("live.sock");
    let (_served, _listener) = Bound::bind(&live, user()).expect("another tx serves it");
    let inode = fs::symlink_metadata(&live).expect("the live socket").ino();
    assert!(
        refused(&live)
            .ends_with(": a socket that something answers on is there; it is left as it was")
    );
    assert_eq!(
        fs::symlink_metadata(&live).expect("still there").ino(),
        inode
    );
    let path = directory.path().join("tx.sock");
    stale(&path);
    let old = fs::symlink_metadata(&path).expect("the stale socket").ino();
    let (_bound, _listener) = Bound::bind(&path, user()).expect("the stale socket is replaced");
    let replaced = fs::symlink_metadata(&path).expect("the new socket");
    assert_ne!(replaced.ino(), old);
    assert_eq!(replaced.permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_directory_that_is_missing_shared_or_not_the_users_is_refused_and_nothing_is_created() {
    let root = private();
    let missing = root.path().join("missing/tx.sock");
    assert!(refused(&missing).ends_with(": No such file or directory (os error 2)"));
    let shared = subdirectory(root.path(), "shared", 0o770);
    let path = shared.join("tx.sock");
    assert_eq!(
        refused(&path),
        format!(
            "cannot serve {}: the directory {} can be written by its group or others",
            path.display(),
            shared.display()
        )
    );
    assert!(!path.exists());
    let open = subdirectory(root.path(), "open", 0o757);
    assert!(refused(&open.join("tx.sock")).ends_with("can be written by its group or others"));
    let theirs = subdirectory(root.path(), "theirs", 0o700);
    let foreign = Bound::bind(&theirs.join("tx.sock"), user() + 1)
        .err()
        .expect("a directory of another user is refused");
    assert!(foreign.ends_with(&format!(
        "the directory {} is not owned by you",
        theirs.display()
    )));
    assert!(!theirs.join("tx.sock").exists());
    let tmp = Bound::bind(Path::new("/tmp/tx-control-test.sock"), user())
        .err()
        .expect("/tmp is refused");
    assert!(
        tmp.ends_with("the directory /tmp can be written by its group or others")
            || tmp.ends_with("the directory /tmp is not owned by you"),
        "{tmp}"
    );
}

#[test]
fn a_path_that_names_no_socket_is_refused() {
    for path in ["", "dir/", "dir/.", "dir/..", "/"] {
        let refusal = Bound::bind(Path::new(path), user())
            .err()
            .expect("the path is refused");
        assert_eq!(
            refusal,
            format!("cannot serve {path}: it does not name a socket")
        );
    }
}

#[test]
fn a_relative_path_and_one_at_the_root_resolve_their_directory() {
    let refusal = Bound::bind(Path::new("/tx-control-test.sock"), user())
        .err()
        .expect("the root is not the user's");
    assert!(refusal.contains("the directory /"), "{refusal}");
    let relative = Bound::bind(Path::new("tx-control-test-missing/tx.sock"), user())
        .err()
        .expect("a missing relative directory is refused");
    assert!(relative.ends_with("No such file or directory (os error 2)"));
    let current = Bound::bind(Path::new("tx-control-test.sock"), user() + 1)
        .err()
        .expect("the working directory is checked as the socket's directory");
    assert!(
        current.ends_with("the directory . is not owned by you"),
        "{current}"
    );
}

#[test]
fn at_exit_the_socket_is_removed_only_while_its_name_still_names_it() {
    let directory = private();
    let path = directory.path().join("tx.sock");
    let (bound, listener) = Bound::bind(&path, user()).expect("the socket is bound");
    drop(listener);
    fs::remove_file(&path).expect("something removes the socket");
    fs::write(&path, "kept").expect("and puts a file at its name");
    drop(bound);
    assert_eq!(fs::read_to_string(&path).expect("the file is kept"), "kept");
    fs::remove_file(&path).expect("the file is removed");
    let (bound, _listener) = Bound::bind(&path, user()).expect("the socket is bound again");
    fs::remove_file(&path).expect("something removes the socket");
    bound.remove();
    drop(bound);
    assert!(!path.exists());
}

#[test]
fn a_directory_relinked_while_serving_does_not_redirect_the_removal() {
    let root = private();
    let real = subdirectory(root.path(), "real", 0o700);
    let other = subdirectory(root.path(), "other", 0o700);
    stale(&other.join("tx.sock"));
    let run = root.path().join("run");
    symlink(&real, &run).expect("run links to real");
    let (bound, _listener) =
        Bound::bind(&run.join("tx.sock"), user()).expect("served through the link");
    fs::remove_file(&run).expect("the link is removed");
    symlink(&other, &run).expect("and points at the other directory");
    drop(bound);
    assert!(!real.join("tx.sock").exists());
    assert!(
        fs::symlink_metadata(other.join("tx.sock"))
            .expect("left as it was")
            .file_type()
            .is_socket()
    );
}

#[test]
fn the_decisions_are_functions_of_plain_values() {
    assert!(admitted(1000, 1000));
    assert!(!admitted(1001, 1000));
    assert_eq!(acceptable(1000, 0o40700, 1000), Ok(()));
    assert_eq!(acceptable(1000, 0o40755, 1000), Ok(()));
    assert_eq!(acceptable(1001, 0o40700, 1000), Err("is not owned by you"));
    assert_eq!(
        acceptable(1000, 0o40720, 1000),
        Err("can be written by its group or others")
    );
    assert_eq!(
        acceptable(1000, 0o41777, 1000),
        Err("can be written by its group or others")
    );
    let unreached = || -> io::Result<()> { panic!("only a socket of the user's is tried") };
    assert_eq!(
        replaceable(Kind::File, 1000, 1000, &unreached),
        Err(String::from("a file that is not a socket is there"))
    );
    assert_eq!(
        replaceable(Kind::Other, 1000, 1000, &unreached),
        Err(String::from("something that is not a socket is there"))
    );
    assert_eq!(
        replaceable(Kind::Socket, 1001, 1000, &unreached),
        Err(String::from("a socket of another user is there"))
    );
    assert_eq!(
        replaceable(Kind::Socket, 1000, 1000, &|| Err(Errno::CONNREFUSED.into())),
        Ok(())
    );
    assert_eq!(
        replaceable(Kind::Socket, 1000, 1000, &|| Ok(())),
        Err(String::from("a socket that something answers on is there"))
    );
    assert_eq!(
        replaceable(Kind::Socket, 1000, 1000, &|| Err(Errno::ACCESS.into())),
        Err(String::from("a socket that cannot be reached is there"))
    );
    assert_eq!(Kind::of(0o140_600), Kind::Socket);
    assert_eq!(Kind::of(0o120_777), Kind::Link);
    assert_eq!(Kind::of(0o040_700), Kind::Directory);
    assert_eq!(Kind::of(0o100_644), Kind::File);
    assert_eq!(Kind::of(0o010_644), Kind::Other);
}

fn entries(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .expect("the directory is read")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn a_failure_after_binding_leaves_nothing_of_the_socket_behind() {
    let root = private();
    let failed = Bound::within(
        opened(root.path()),
        "tx.sock".as_ref(),
        user(),
        &temporary,
        &|step| match step {
            Step::Listening(_) => Err(Errno::NOMEM.into()),
            _ => Ok(()),
        },
    )
    .err()
    .expect("a failure after binding is reported");
    assert!(failed.starts_with("cannot serve tx.sock: "), "{failed}");
    assert_eq!(entries(root.path()), Vec::<String>::new());
}

#[test]
fn a_name_taken_before_the_socket_is_put_there_is_left_and_nothing_of_ours_stays() {
    let root = private();
    let path = root.path().join("tx.sock");
    let filed = |step: Step<'_>| -> io::Result<()> {
        if let Step::Listening(_) = step {
            fs::write(&path, "put there by another process")?;
        }
        Ok(())
    };
    let refused = Bound::within(
        opened(root.path()),
        "tx.sock".as_ref(),
        user(),
        &temporary,
        &filed,
    )
    .err()
    .expect("a taken name is refused");
    assert_eq!(
        refused,
        "cannot serve tx.sock: something took the name before the socket was put there; it is left as it was"
    );
    assert_eq!(
        fs::read_to_string(&path).expect("the file"),
        "put there by another process"
    );
    assert_eq!(entries(root.path()), ["tx.sock"]);
    fs::remove_file(&path).expect("the file is cleared");
    let other: RefCell<Option<UnixListener>> = RefCell::new(None);
    let socketed = |step: Step<'_>| -> io::Result<()> {
        if let Step::Listening(_) = step {
            *other.borrow_mut() = Some(UnixListener::bind(&path)?);
        }
        Ok(())
    };
    let refused = Bound::within(
        opened(root.path()),
        "tx.sock".as_ref(),
        user(),
        &temporary,
        &socketed,
    );
    assert!(refused.is_err());
    let inode = fs::symlink_metadata(&path).expect("the other socket").ino();
    assert_eq!(entries(root.path()), ["tx.sock"]);
    drop(other);
    assert_eq!(
        fs::symlink_metadata(&path)
            .expect("the other socket is left")
            .ino(),
        inode
    );
}

#[test]
fn a_served_socket_appears_only_at_its_name_and_only_it_is_removed_at_exit() {
    let root = private();
    let (bound, _listener) = Bound::within(
        opened(root.path()),
        "tx.sock".as_ref(),
        user(),
        &temporary,
        &|_| Ok(()),
    )
    .expect("the socket is bound");
    assert_eq!(entries(root.path()), ["tx.sock"]);
    UnixStream::connect(root.path().join("tx.sock")).expect("it answers at its name");
    drop(bound);
    assert_eq!(entries(root.path()), Vec::<String>::new());
}

fn served(
    root: &Path,
    between: &dyn Fn(Step<'_>) -> io::Result<()>,
) -> Result<(Bound, UnixListener), String> {
    Bound::within(
        opened(root),
        "tx.sock".as_ref(),
        user(),
        &temporary,
        between,
    )
}

const UNCONFIRMED: &str = "cannot serve tx.sock: the socket made under a temporary name could not be confirmed as this process's own; what is there is left as it was";

#[test]
fn a_temporary_name_replaced_by_a_file_after_binding_is_left_and_nothing_is_linked() {
    let root = private();
    let hidden = RefCell::new(String::new());
    let replaced = |step: Step<'_>| -> io::Result<()> {
        if let Step::Listening(name) = step {
            let path = root.path().join(name);
            fs::remove_file(&path)?;
            fs::write(&path, "put there by another process")?;
            *hidden.borrow_mut() = name.to_string_lossy().into_owned();
        }
        Ok(())
    };
    assert_eq!(
        served(root.path(), &replaced).err().expect("refused"),
        UNCONFIRMED
    );
    let hidden = hidden.into_inner();
    assert_eq!(entries(root.path()), slice::from_ref(&hidden));
    assert_eq!(
        fs::read_to_string(root.path().join(&hidden)).expect("the file is left"),
        "put there by another process"
    );
}

#[test]
fn a_temporary_name_replaced_by_another_socket_after_binding_is_left_and_nothing_is_linked() {
    let root = private();
    let other: RefCell<Option<(UnixListener, UnixStream, u64, String)>> = RefCell::new(None);
    let replaced = |step: Step<'_>| -> io::Result<()> {
        if let Step::Listening(name) = step {
            let path = root.path().join(name);
            let waiting = UnixStream::connect(&path)?;
            fs::remove_file(&path)?;
            let listener = UnixListener::bind(&path)?;
            let inode = fs::symlink_metadata(&path)?.ino();
            let name = name.to_string_lossy().into_owned();
            *other.borrow_mut() = Some((listener, waiting, inode, name));
        }
        Ok(())
    };
    assert_eq!(
        served(root.path(), &replaced).err().expect("refused"),
        UNCONFIRMED
    );
    let (listener, _waiting, inode, hidden) = other.into_inner().expect("the name was replaced");
    assert_eq!(entries(root.path()), slice::from_ref(&hidden));
    assert_eq!(
        fs::symlink_metadata(root.path().join(&hidden))
            .expect("the other socket is left")
            .ino(),
        inode
    );
    drop(listener);
}

#[test]
fn a_temporary_name_swapped_once_the_socket_is_confirmed_changes_nothing_that_is_linked() {
    let root = private();
    let hidden = RefCell::new(String::new());
    let swapped = |step: Step<'_>| -> io::Result<()> {
        if let Step::Proven(name) = step {
            let path = root.path().join(name);
            fs::rename(&path, root.path().join("elsewhere"))?;
            fs::write(&path, "put there by another process")?;
            *hidden.borrow_mut() = name.to_string_lossy().into_owned();
        }
        Ok(())
    };
    let (bound, _listener) = served(root.path(), &swapped).expect("the confirmed socket is served");
    let hidden = hidden.into_inner();
    let socket = root.path().join("tx.sock");
    assert_eq!(
        fs::symlink_metadata(&socket).expect("the socket").ino(),
        fs::symlink_metadata(root.path().join("elsewhere"))
            .expect("the socket under the name it was moved to")
            .ino()
    );
    UnixStream::connect(&socket).expect("it answers at its name");
    drop(bound);
    assert!(!socket.exists());
    assert_eq!(
        fs::read_to_string(root.path().join(&hidden)).expect("the file is left"),
        "put there by another process"
    );
    let mut left = vec![String::from("elsewhere"), hidden];
    left.sort();
    assert_eq!(entries(root.path()), left);
}

#[test]
fn a_temporary_name_already_taken_is_passed_over_and_none_is_used_without_limit() {
    let root = private();
    let taken = root.path().join(".taken");
    fs::write(&taken, "left over").expect("a file under the first name tried");
    let tried = RefCell::new(0);
    let names = || -> io::Result<std::ffi::OsString> {
        *tried.borrow_mut() += 1;
        Ok(if *tried.borrow() == 1 {
            ".taken"
        } else {
            ".fresh"
        }
        .into())
    };
    let (bound, _listener) = Bound::within(
        opened(root.path()),
        "tx.sock".as_ref(),
        user(),
        &names,
        &|_| Ok(()),
    )
    .expect("a fresh name is used");
    assert_eq!(*tried.borrow(), 2);
    assert_eq!(entries(root.path()), [".taken", "tx.sock"]);
    drop(bound);
    let always = || -> io::Result<std::ffi::OsString> { Ok(".taken".into()) };
    let refusal = Bound::within(
        opened(root.path()),
        "tx.sock".as_ref(),
        user(),
        &always,
        &|_| Ok(()),
    )
    .err()
    .expect("a name that is always taken is refused");
    assert_eq!(
        refusal,
        "cannot serve tx.sock: every temporary name tried for the socket was taken; each is left as it was"
    );
    assert_eq!(entries(root.path()), [".taken"]);
    assert_eq!(fs::read_to_string(&taken).expect("the file"), "left over");
}

#[test]
fn temporary_names_are_hidden_and_unpredictable() {
    let first = temporary().expect("a name");
    let second = temporary().expect("another name");
    assert_ne!(first, second);
    for name in [first, second] {
        let name = name.into_string().expect("a readable name");
        let random = name.strip_prefix(".tx-drive-").expect("a hidden name");
        assert_eq!(random.len(), 32);
        assert!(random.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }
}

#[test]
fn connections_already_waiting_neither_confirm_the_socket_nor_stop_it_being_confirmed() {
    let root = private();
    let waiting: RefCell<Vec<UnixStream>> = RefCell::new(Vec::new());
    let early = |step: Step<'_>| -> io::Result<()> {
        if let Step::Listening(name) = step {
            let path = root.path().join(name);
            let mut silent = waiting.borrow_mut();
            silent.push(UnixStream::connect(&path)?);
            let mut guessing = UnixStream::connect(&path)?;
            io::Write::write_all(&mut guessing, &[0; 16])?;
            silent.push(guessing);
        }
        Ok(())
    };
    let (bound, _listener) = served(root.path(), &early).expect("the socket is confirmed");
    assert_eq!(entries(root.path()), ["tx.sock"]);
    drop(bound);
    assert_eq!(entries(root.path()), Vec::<String>::new());
}

#[test]
fn a_stale_socket_replaced_while_it_is_checked_is_left() {
    let root = private();
    let path = root.path().join("tx.sock");
    stale(&path);
    let replaced = |step: Step<'_>| -> io::Result<()> {
        if let Step::Checked(_) = step {
            fs::remove_file(&path)?;
            fs::write(&path, "put there by another process")?;
        }
        Ok(())
    };
    assert_eq!(
        served(root.path(), &replaced).err().expect("refused"),
        "cannot serve tx.sock: what is there changed while it was checked; it is left as it was"
    );
    assert_eq!(entries(root.path()), ["tx.sock"]);
    assert_eq!(
        fs::read_to_string(&path).expect("the file is left"),
        "put there by another process"
    );
}

#[test]
fn a_socket_whose_mode_is_not_owner_only_once_confirmed_is_refused_and_removed() {
    let root = private();
    let loosened = |step: Step<'_>| -> io::Result<()> {
        if let Step::Listening(name) = step {
            fs::set_permissions(root.path().join(name), fs::Permissions::from_mode(0o200))?;
        }
        Ok(())
    };
    assert_eq!(
        served(root.path(), &loosened).err().expect("refused"),
        "cannot serve tx.sock: the socket was created with mode 200, not 600"
    );
    assert_eq!(entries(root.path()), Vec::<String>::new());
}

#[test]
fn a_stale_socket_is_left_as_it_was_when_serving_fails_before_the_socket_is_in_place() {
    let root = private();
    let path = root.path().join("tx.sock");
    stale(&path);
    let inode = fs::symlink_metadata(&path).expect("the stale socket").ino();
    let failing = |step: Step<'_>| -> io::Result<()> {
        match step {
            Step::Listening(_) => Err(Errno::NOMEM.into()),
            _ => Ok(()),
        }
    };
    assert!(served(root.path(), &failing).is_err());
    let replaced = |step: Step<'_>| -> io::Result<()> {
        if let Step::Listening(name) = step {
            let hidden = root.path().join(name);
            fs::remove_file(&hidden)?;
            fs::write(&hidden, "put there by another process")?;
            fs::remove_file(&hidden)?;
        }
        Ok(())
    };
    assert_eq!(
        served(root.path(), &replaced).err().expect("refused"),
        UNCONFIRMED
    );
    assert_eq!(entries(root.path()), ["tx.sock"]);
    let left = fs::symlink_metadata(&path).expect("the stale socket is still there");
    assert!(left.file_type().is_socket());
    assert_eq!(left.ino(), inode);
    let (bound, _listener) =
        served(root.path(), &|_| Ok(())).expect("the stale socket is then replaced");
    assert_ne!(
        fs::symlink_metadata(&path).expect("the new socket").ino(),
        inode
    );
    drop(bound);
    assert_eq!(entries(root.path()), Vec::<String>::new());
}

fn held(directory: &Path) -> Vec<String> {
    let prefix = format!("{}/", directory.display());
    let mut found: Vec<String> = fs::read_dir("/proc/self/fd")
        .expect("this process's descriptors")
        .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
        .map(|target| target.to_string_lossy().into_owned())
        .filter(|target| target.starts_with(&prefix) && target.ends_with(" (deleted)"))
        .collect();
    found.sort();
    found
}

#[test]
fn a_stale_socket_removed_while_it_is_checked_stays_held_so_its_inode_cannot_be_reused() {
    let root = private();
    let path = root.path().join("tx.sock");
    stale(&path);
    let seen = RefCell::new(Vec::new());
    let renewed = |step: Step<'_>| -> io::Result<()> {
        if let Step::Checked(_) = step {
            fs::remove_file(&path)?;
            drop(UnixListener::bind(&path)?);
            *seen.borrow_mut() = held(root.path());
        }
        Ok(())
    };
    assert_eq!(
        served(root.path(), &renewed).err().expect("refused"),
        "cannot serve tx.sock: what is there changed while it was checked; it is left as it was"
    );
    assert_eq!(seen.into_inner(), [format!("{} (deleted)", path.display())]);
    assert_eq!(entries(root.path()), ["tx.sock"]);
    assert!(
        fs::symlink_metadata(&path)
            .expect("the new socket is left")
            .file_type()
            .is_socket()
    );
    assert_eq!(held(root.path()), Vec::<String>::new());
}

#[test]
fn the_served_socket_stays_held_until_it_is_removed_at_exit() {
    let root = private();
    let path = root.path().join("tx.sock");
    let (bound, listener) = served(root.path(), &|_| Ok(())).expect("the socket is bound");
    drop(listener);
    let pinned = held(root.path());
    assert_eq!(pinned.len(), 1, "{pinned:?}");
    assert!(
        pinned[0].starts_with(&format!("{}/.tx-drive-", root.path().display())),
        "{pinned:?}"
    );
    drop(bound);
    assert!(!path.exists());
    assert_eq!(held(root.path()), Vec::<String>::new());
}
