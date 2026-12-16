use std::{fs, os::unix::fs::PermissionsExt};

use rustix::{fs::Mode, process::umask};
use tx_control::{Bound, user};

fn private() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("a temporary directory");
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))
        .expect("the directory is the user's alone");
    directory
}

fn mode_under(mask: u32) -> Result<u32, String> {
    let directory = private();
    let path = directory.path().join("tx.sock");
    let before = umask(Mode::from_raw_mode(mask));
    let bound = Bound::bind(&path, user());
    umask(before);
    let mode = bound.map(|_| {
        fs::symlink_metadata(&path)
            .expect("the socket is there while it is bound")
            .permissions()
            .mode()
            & 0o777
    });
    assert!(!path.exists(), "nothing is left at {}", path.display());
    assert_eq!(
        fs::read_dir(directory.path())
            .expect("the directory")
            .count(),
        0
    );
    mode
}

#[test]
fn the_mode_set_before_binding_is_masked_by_the_umask_and_checked_after() {
    assert_eq!(mode_under(0o022), Ok(0o600));
    assert_eq!(mode_under(0o077), Ok(0o600));
    assert_eq!(mode_under(0o000), Ok(0o600));
    let refused = mode_under(0o277).expect_err("a socket its owner cannot write is refused");
    assert!(
        refused.ends_with("the umask would create the socket with mode 400, not 600"),
        "{refused}"
    );
}
