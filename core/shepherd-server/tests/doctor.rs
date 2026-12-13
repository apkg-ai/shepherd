mod daemon;

use std::path::Path;

use daemon::{http, private_dir, run_cli, spawn_daemon, ui_dir};
use serde_json::Value;

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn doctor(data_dir: &Path, home: &Path, args: &[&str]) -> Run {
    let mut argv = vec!["doctor"];
    argv.extend_from_slice(args);
    let output = run_cli(data_dir, home, home, &argv);
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// A data directory whose daemon created a project, then died.
fn used_install(home: &Path) -> (tempfile::TempDir, String) {
    let data_dir = private_dir();
    let ui_dist = ui_dir();
    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), home, &[]);
    let token = std::fs::read_to_string(data_dir.path().join("owner-token")).unwrap();
    let head = format!(
        "POST /api/v1/projects HTTP/1.1\r\nAuthorization: Bearer {}\r\n\
         Idempotency-Key: {}\r\nContent-Type: application/json\r\n",
        token.trim(),
        uuid::Uuid::now_v7(),
    );
    let created = http(&daemon.addr, &head, "{\"name\":\"P\"}");
    assert!(created.starts_with("HTTP/1.1 201"), "{created}");

    let running = doctor(data_dir.path(), home, &[]);
    assert_eq!(running.code, Some(1));
    assert!(
        running.stderr.contains("stop it first"),
        "{}",
        running.stderr
    );
    assert_eq!(
        running.stdout, "",
        "no report while the daemon owns the files"
    );
    drop(daemon);
    (data_dir, token.trim().to_string())
}

#[test]
fn doctor_passes_a_stopped_install_in_text_and_json() {
    let home = tempfile::tempdir().unwrap();
    let (data_dir, token) = used_install(home.path());

    let text = doctor(data_dir.path(), home.path(), &[]);
    assert_eq!(text.code, Some(0), "{}{}", text.stdout, text.stderr);
    assert!(text.stdout.starts_with("doctor: pass\n"), "{}", text.stdout);
    assert!(
        text.stdout.contains("migrations applied"),
        "{}",
        text.stdout
    );

    let json = doctor(data_dir.path(), home.path(), &["--json"]);
    assert_eq!(json.code, Some(0), "{}", json.stderr);
    let report: Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(report["status"], "pass");
    assert_eq!(report["issues"], serde_json::json!([]));
    assert_eq!(
        report["schema"]["migrations_pending"],
        serde_json::json!([])
    );
    assert!(report["storage"]["page_count"].as_i64().unwrap() > 0);
    for output in [&text.stdout, &json.stdout] {
        assert!(!output.contains(&token), "the owner token never prints");
    }
}

#[tokio::test]
async fn doctor_fails_with_the_broken_row_and_what_to_do() {
    let home = tempfile::tempdir().unwrap();
    let (data_dir, token) = used_install(home.path());
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(data_dir.path().join("shepherd.db"))
        .foreign_keys(false);
    let mut conn = sqlx::ConnectOptions::connect(&options).await.unwrap();
    sqlx::query(
        "INSERT INTO goals (id, revision, created_at, updated_at, project_id, title, \
         description, archived) VALUES ('goal-7', 1, 'x', 'x', 'gone', 'g', '', 0)",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    sqlx::Connection::close(conn).await.unwrap();

    let text = doctor(data_dir.path(), home.path(), &[]);
    assert_eq!(text.code, Some(1), "{}", text.stderr);
    assert!(
        text.stdout.contains(
            "FAIL foreign key: goals goal-7 project_id references a missing projects row\n     \
             restore a backup with `shepherd-server restore --from <dir>`"
        ),
        "{}",
        text.stdout
    );
    let json = doctor(data_dir.path(), home.path(), &["--json"]);
    assert_eq!(json.code, Some(1));
    let report: Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(report["status"], "fail");
    assert_eq!(report["issues"][0]["id"], "goal-7");
    for output in [&text.stdout, &json.stdout] {
        assert!(!output.contains(&token), "the owner token never prints");
    }
}

#[test]
fn doctor_reports_a_missing_data_dir_without_creating_it() {
    let home = tempfile::tempdir().unwrap();
    let missing = home.path().join("absent");
    let run = doctor(&missing, home.path(), &[]);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(
        run.stdout.contains("FAIL data dir: does not exist"),
        "{}",
        run.stdout
    );
    assert!(!missing.exists());
}
