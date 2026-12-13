// Release layout (plan/13): bin/shepherd-server finds ../share/shepherd/ui on its own.
mod daemon;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use daemon::{http, private_dir, spawn_command};

const INDEX: &str = "<!doctype html><html><body><div id=\"packaged-ui\"></div></body></html>";

/// `<root>/bin/shepherd-server`, plus `<root>/share/shepherd/ui` when `with_ui`.
fn install(with_ui: bool) -> (tempfile::TempDir, PathBuf) {
    // Inside target/, so the binary can be hard-linked rather than copied.
    let root = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    fs::create_dir(root.path().join("bin")).unwrap();
    let exe = root.path().join("bin/shepherd-server");
    let built = env!("CARGO_BIN_EXE_shepherd-server");
    if fs::hard_link(built, &exe).is_err() {
        fs::copy(built, &exe).unwrap();
    }
    if with_ui {
        let ui = root.path().join("share/shepherd/ui");
        fs::create_dir_all(&ui).unwrap();
        fs::write(ui.join("index.html"), INDEX).unwrap();
    }
    (root, exe)
}

fn serve(exe: &Path, cwd: &Path, data_dir: &Path, home: &Path) -> Command {
    let mut command = Command::new(exe);
    command
        .arg("--data-dir")
        .arg(data_dir)
        .args(["serve", "--port", "0"])
        .current_dir(cwd)
        .env("HOME", home)
        .env_remove("SHEPHERD_UI_DIR");
    command
}

fn expect_refusal(mut command: Command, data_dir: &Path, missing: &Path) {
    let output = command.output().expect("failed to run shepherd-server");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "must refuse to start: {stdout}");
    assert!(!stdout.contains("listening on"), "must not bind: {stdout}");
    assert!(
        stderr.contains(&missing.display().to_string()),
        "names the missing file: {stderr}"
    );
    assert!(stderr.contains("--ui-dir"), "names the override: {stderr}");
    assert!(
        !data_dir.exists(),
        "a broken install must not create the data directory"
    );
}

#[test]
fn packaged_layout_serves_ui_from_unrelated_cwd() {
    let (_root, exe) = install(true);
    let cwd = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();

    let daemon = spawn_command(serve(&exe, cwd.path(), data_dir.path(), home.path()));

    let response = http(&daemon.addr, "GET / HTTP/1.1\r\n", "");
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("packaged-ui"), "{response}");
}

#[test]
fn missing_ui_assets_fail_with_actionable_error() {
    let (root, exe) = install(false);
    let cwd = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let data_dir = root.path().join("data");
    let missing = root
        .path()
        .canonicalize()
        .unwrap()
        .join("share/shepherd/ui/index.html");

    expect_refusal(
        serve(&exe, cwd.path(), &data_dir, home.path()),
        &data_dir,
        &missing,
    );
}

#[test]
fn explicit_ui_dir_without_index_fails() {
    let (root, exe) = install(true);
    let cwd = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let empty = tempfile::tempdir().unwrap();
    let data_dir = root.path().join("data");

    // The packaged UI exists, but an explicit directory never falls back to it.
    let mut command = serve(&exe, cwd.path(), &data_dir, home.path());
    command.env("SHEPHERD_UI_DIR", empty.path());
    expect_refusal(command, &data_dir, &empty.path().join("index.html"));
}

#[test]
fn version_reports_schema_export_and_commit() {
    // No HOME: printing the version never resolves a data directory.
    let output = Command::new(env!("CARGO_BIN_EXE_shepherd-server"))
        .arg("version")
        .env_remove("HOME")
        .env_remove("XDG_DATA_HOME")
        .output()
        .expect("failed to run shepherd-server");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        metadata,
        serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "schema_version": shepherd_core::storage::SCHEMA_VERSION,
            "export_version": shepherd_core::storage::EXPORT_VERSION,
            "commit": option_env!("SHEPHERD_SOURCE_COMMIT").unwrap_or("unknown"),
        })
    );
}
