use std::{
    fs,
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::UnixListener,
    },
    path::Path,
    sync::{Mutex, MutexGuard},
};

use rustix::{
    fs::{Mode, fchmod},
    net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType, bind, socket_with},
    process::umask,
};
use tx_control::{Bound, user};

static MASK: Mutex<()> = Mutex::new(());

fn exclusive() -> MutexGuard<'static, ()> {
    MASK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn private() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))
        .expect("the directory is the user's alone");
    directory
}

fn under<T>(mask: u32, act: impl FnOnce() -> T) -> T {
    let _exclusive = exclusive();
    let before = umask(Mode::from_raw_mode(mask));
    let acted = act();
    umask(before);
    acted
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path)
        .expect("the file is there")
        .permissions()
        .mode()
        & 0o777
}

fn mode_under(mask: u32) -> Result<u32, String> {
    let directory = private();
    let path = directory.path().join("tx.sock");
    let bound = under(mask, || Bound::bind(&path, user()));
    let mode = bound.map(|_| mode(&path));
    assert!(!path.exists(), "nothing is left at {}", path.display());
    assert_eq!(
        fs::read_dir(directory.path())
            .expect("the directory")
            .count(),
        0
    );
    mode
}

fn kernel_mode_under(mask: u32) -> u32 {
    let directory = private();
    let path = directory.path().join("kernel.sock");
    let socket = socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC,
        None,
    )
    .expect("a socket");
    fchmod(&socket, Mode::from_raw_mode(0o600)).expect("its mode is set before binding");
    let address = SocketAddrUnix::new(path.as_path()).expect("an address");
    under(mask, || bind(&socket, &address)).expect("the socket is bound");
    mode(&path)
}

#[test]
fn the_kernel_masks_the_mode_set_before_binding_with_the_umask() {
    assert_eq!(kernel_mode_under(0o022), 0o600);
    assert_eq!(kernel_mode_under(0o077), 0o600);
    assert_eq!(kernel_mode_under(0o000), 0o600);
    assert_eq!(kernel_mode_under(0o277), 0o400);
    assert_eq!(kernel_mode_under(0o477), 0o200);
}

#[test]
fn a_umask_that_takes_the_owners_access_is_refused_and_any_other_gives_owner_only() {
    assert_eq!(mode_under(0o022), Ok(0o600));
    assert_eq!(mode_under(0o077), Ok(0o600));
    assert_eq!(mode_under(0o000), Ok(0o600));
    for (mask, mode) in [(0o277, "400"), (0o477, "200")] {
        let refused = mode_under(mask).expect_err("a socket its owner cannot use is refused");
        assert!(
            refused.ends_with(&format!(
                "the umask would create the socket with mode {mode}, not 600"
            )),
            "{refused}"
        );
    }
}

#[test]
fn a_stale_socket_is_left_as_it_was_when_the_umask_is_refused() {
    let directory = private();
    let path = directory.path().join("tx.sock");
    drop(UnixListener::bind(&path).expect("a socket nothing will answer on"));
    let inode = fs::symlink_metadata(&path).expect("the stale socket").ino();
    let refused = under(0o277, || Bound::bind(&path, user()))
        .err()
        .expect("the umask is refused");
    assert!(
        refused.ends_with("the umask would create the socket with mode 400, not 600"),
        "{refused}"
    );
    let left = fs::symlink_metadata(&path).expect("the stale socket is still there");
    assert!(std::os::unix::fs::FileTypeExt::is_socket(&left.file_type()));
    assert_eq!(left.ino(), inode);
    assert_eq!(
        fs::read_dir(directory.path())
            .expect("the directory")
            .count(),
        1
    );
}
