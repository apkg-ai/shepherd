use std::fs::File;
use std::os::fd::OwnedFd;

use super::*;

/// A reservation of a real scratch file whose bytes go to `sink`, so a failing write or sync can be staged.
fn staged(sink: File) -> (tempfile::TempDir, PathBuf, Reserved) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lease");
    fs::write(&path, "complete").unwrap();
    let reserved = Reserved {
        path: path.clone(),
        file: Some(sink),
    };
    (dir, path, reserved)
}

#[test]
fn failed_writes_remove_the_incomplete_file() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let (_dir, path, reserved) = staged(File::from(OwnedFd::from(writer)));

    let detail = reserved.fill(b"secret").unwrap_err();

    assert!(detail.ends_with("the file was removed"), "{detail}");
    assert!(!path.exists());
}

#[test]
fn failed_syncs_keep_the_complete_file() {
    let (_reader, writer) = std::io::pipe().unwrap();
    let (_dir, path, reserved) = staged(File::from(OwnedFd::from(writer)));

    let detail = reserved.fill(b"secret").unwrap_err();

    assert!(detail.contains("not synced to disk"), "{detail}");
    assert!(detail.ends_with("the complete file was kept"), "{detail}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "complete");
}

#[test]
fn filled_files_hold_the_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lease");
    Reserved::create(&path).unwrap().fill(b"secret\n").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "secret\n");
}
