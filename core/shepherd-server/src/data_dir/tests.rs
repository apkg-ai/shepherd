use std::ffi::OsString;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use super::{default_data_dir, ensure_private_dir};

fn os(value: &str) -> Option<OsString> {
    Some(OsString::from(value))
}

#[cfg(not(target_os = "macos"))]
#[test]
fn an_absolute_xdg_data_home_wins_without_home() {
    assert_eq!(
        default_data_dir(None, os("/xdg")).unwrap(),
        PathBuf::from("/xdg/shepherd/v1")
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn unset_empty_or_relative_xdg_data_home_falls_back_to_home() {
    for xdg in [None, os(""), os("relative/share")] {
        assert_eq!(
            default_data_dir(os("/home/u"), xdg.clone()).unwrap(),
            PathBuf::from("/home/u/.local/share/shepherd/v1"),
            "XDG_DATA_HOME={xdg:?}"
        );
    }
}

#[test]
fn a_missing_or_relative_home_without_xdg_is_refused() {
    for home in [None, os(""), os("relative")] {
        let err = default_data_dir(home.clone(), None).unwrap_err();
        assert!(
            err.to_string().contains("--data-dir"),
            "HOME={home:?}: {err}"
        );
    }
}

#[test]
fn missing_directories_are_created_private() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("share/shepherd/v1");
    ensure_private_dir(dir.clone()).unwrap();
    for created in [root.path().join("share"), dir] {
        let mode = fs::metadata(&created).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "{}", created.display());
    }
}

#[test]
fn an_existing_shared_directory_is_refused_and_left_unchanged() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("shared");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, Permissions::from_mode(0o755)).unwrap();

    let err = ensure_private_dir(dir.clone()).unwrap_err();
    assert!(err.to_string().contains("chmod 700"), "{err}");
    let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);
}

#[test]
fn an_existing_private_directory_is_accepted() {
    let root = tempfile::tempdir().unwrap();
    fs::set_permissions(root.path(), Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        ensure_private_dir(root.path().to_path_buf()).unwrap(),
        root.path()
    );
}
