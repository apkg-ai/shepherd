use std::fs;
use std::path::{Path, PathBuf};

use super::resolve;

/// `<root>/bin/shepherd-server`, with the release UI when `with_ui`.
fn install(root: &Path, with_ui: bool) -> PathBuf {
    fs::create_dir_all(root.join("bin")).unwrap();
    let exe = root.join("bin/shepherd-server");
    fs::write(&exe, "").unwrap();
    if with_ui {
        fs::create_dir_all(root.join("share/shepherd/ui")).unwrap();
        fs::write(root.join("share/shepherd/ui/index.html"), "").unwrap();
    }
    exe
}

#[test]
fn default_is_the_ui_beside_bin() {
    let root = tempfile::tempdir().unwrap();
    let exe = install(root.path(), true);
    let expected = root
        .path()
        .canonicalize()
        .unwrap()
        .join("share/shepherd/ui");
    assert_eq!(resolve(None, &exe).unwrap(), expected);
}

#[test]
fn a_symlinked_executable_finds_its_own_install() {
    let root = tempfile::tempdir().unwrap();
    let exe = install(&root.path().join("install"), true);
    let link = root.path().join("shepherd-server");
    std::os::unix::fs::symlink(&exe, &link).unwrap();
    let expected = root
        .path()
        .canonicalize()
        .unwrap()
        .join("install/share/shepherd/ui");
    assert_eq!(resolve(None, &link).unwrap(), expected);
}

#[test]
fn an_explicit_dir_wins_over_the_release_layout() {
    let root = tempfile::tempdir().unwrap();
    let exe = install(root.path(), true);
    let dev = tempfile::tempdir().unwrap();
    fs::write(dev.path().join("index.html"), "").unwrap();
    assert_eq!(
        resolve(Some(dev.path().to_path_buf()), &exe).unwrap(),
        dev.path()
    );
}

#[test]
fn missing_assets_name_the_path_and_the_override() {
    let root = tempfile::tempdir().unwrap();
    let exe = install(root.path(), false);
    let empty = tempfile::tempdir().unwrap();
    let cases = [
        (
            None,
            root.path()
                .canonicalize()
                .unwrap()
                .join("share/shepherd/ui"),
        ),
        (Some(empty.path().to_path_buf()), empty.path().to_path_buf()),
    ];
    for (explicit, dir) in cases {
        let message = resolve(explicit, &exe).unwrap_err().to_string();
        let index = dir.join("index.html");
        assert!(message.contains(&index.display().to_string()), "{message}");
        assert!(message.contains("--ui-dir"), "{message}");
    }
}
