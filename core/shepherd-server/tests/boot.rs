use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Daemon {
    child: KillOnDrop,
    addr: String,
    // Kept open so later daemon prints cannot EPIPE, and so tests can drain
    // everything printed after the listen line.
    stdout: std::io::Lines<BufReader<std::process::ChildStdout>>,
}

impl Daemon {
    /// Kills the daemon and returns everything it printed after the listen
    /// line, plus all of stderr.
    fn kill_and_collect_output(mut self) -> String {
        let _ = self.child.0.kill();
        let _ = self.child.0.wait();
        let mut collected = String::new();
        for line in self.stdout.by_ref() {
            let Ok(line) = line else { break };
            collected.push_str(&line);
            collected.push('\n');
        }
        if let Some(mut err) = self.child.0.stderr.take() {
            let _ = err.read_to_string(&mut collected);
        }
        collected
    }
}

fn spawn_daemon(data_dir: &Path, ui_dir: &Path, home: &Path, extra: &[&str]) -> Daemon {
    let ui = ui_dir.to_str().unwrap();
    let data = data_dir.to_str().unwrap();
    let mut args = vec!["--data-dir", data, "serve", "--port", "0", "--ui-dir", ui];
    args.extend_from_slice(extra);
    let child = Command::new(env!("CARGO_BIN_EXE_shepherd-server"))
        .args(&args)
        .env("HOME", home)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn shepherd-server");
    let mut child = KillOnDrop(child);

    let stdout = child.0.stdout.take().unwrap();
    let mut lines = BufReader::new(stdout).lines();
    // Startup may print e.g. the reissue notice before the listen line.
    let listen_line = lines
        .by_ref()
        .map(|line| line.unwrap())
        .find(|line| line.contains("listening on"))
        .expect("server exited without printing a listen line");
    let addr = listen_line
        .split("http://")
        .nth(1)
        .expect("listen line must contain the bound address")
        .trim()
        .to_string();
    Daemon {
        child,
        addr,
        stdout: lines,
    }
}

fn http(addr: &str, request_head: &str, body: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stream = loop {
        match TcpStream::connect(addr) {
            Ok(stream) => break stream,
            Err(err) if Instant::now() < deadline => {
                let _ = err;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(err) => panic!("could not connect to {addr}: {err}"),
        }
    };
    write!(
        stream,
        "{request_head}Host: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

// The daemon refuses data dirs others can reach; tempdir() follows the umask.
fn private_dir() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap()
}

fn ui_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><html><body><div id=\"root\"></div></body></html>",
    )
    .unwrap();
    dir
}

#[test]
fn server_boots_from_explicit_data_dir_and_never_touches_home() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let response = http(&daemon.addr, "GET /health HTTP/1.1\r\n", "");
    assert!(
        response.starts_with("HTTP/1.1 200"),
        "expected 200 from /health, got: {response}"
    );
    assert!(
        response.contains("\"status\":\"pass\""),
        "expected status pass, got: {response}"
    );

    // Owner bootstrap provisioned the identity files with restrictive modes.
    use std::os::unix::fs::PermissionsExt;
    for file in ["owner-token", "replay-key"] {
        let path = data_dir.path().join(file);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{file} must be 0600");
    }
    assert!(data_dir.path().join("shepherd.db").exists());
    assert!(data_dir.path().join("daemon.lock").exists());

    let leftovers: Vec<_> = std::fs::read_dir(fake_home.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(
        leftovers.is_empty(),
        "an explicit --data-dir must keep HOME untouched, found: {leftovers:?}"
    );
    drop(daemon);
}

#[test]
fn second_daemon_is_refused_by_the_advisory_lock() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();

    let first = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let second = Command::new(env!("CARGO_BIN_EXE_shepherd-server"))
        .args([
            "--data-dir",
            data_dir.path().to_str().unwrap(),
            "serve",
            "--port",
            "0",
            "--ui-dir",
            ui_dist.path().to_str().unwrap(),
        ])
        .env("HOME", fake_home.path())
        .output()
        .expect("failed to run second daemon");
    assert!(
        !second.status.success(),
        "the second daemon must exit nonzero"
    );
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert!(
        stderr.contains("another shepherd-server"),
        "expected a lock diagnostic, got: {stderr}"
    );
    drop(first);
}

#[test]
fn no_secrets_in_server_output() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let owner_token = std::fs::read_to_string(data_dir.path().join("owner-token")).unwrap();

    // A real login flows the owner token and mints a session cookie.
    let login = http(
        &daemon.addr,
        "POST /api/v1/session HTTP/1.1\r\nContent-Type: application/json\r\n",
        &format!("{{\"owner_token\":\"{owner_token}\"}}"),
    );
    assert!(login.starts_with("HTTP/1.1 201"), "login failed: {login}");
    let cookie_value = login
        .lines()
        .find_map(|line| line.strip_prefix("set-cookie: shepherd_session="))
        .map(|rest| rest.split(';').next().unwrap().to_string())
        .expect("login must set the session cookie");

    let combined = daemon.kill_and_collect_output();
    // The startup lines print resolved paths, so the output is nonempty even
    // when no secret leaked (guards against scanning an accidentally empty
    // stream, which would pass vacuously).
    assert!(
        combined.contains("data dir:"),
        "expected startup output, got: {combined:?}"
    );
    let owner_token = owner_token.trim();
    assert!(
        !combined.contains(owner_token),
        "owner token leaked to output"
    );
    assert!(
        !combined.contains(&cookie_value),
        "session cookie leaked to output"
    );
}

#[test]
fn missing_owner_token_fails_loud_and_reissue_recovers() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    drop(daemon);
    std::fs::remove_file(data_dir.path().join("owner-token")).unwrap();

    let failed = Command::new(env!("CARGO_BIN_EXE_shepherd-server"))
        .args([
            "--data-dir",
            data_dir.path().to_str().unwrap(),
            "serve",
            "--port",
            "0",
            "--ui-dir",
            ui_dist.path().to_str().unwrap(),
        ])
        .env("HOME", fake_home.path())
        .output()
        .expect("failed to run daemon");
    assert!(!failed.status.success(), "missing owner token must abort");
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert!(
        stderr.contains("--reissue-owner-token"),
        "diagnostic must name the recovery flag, got: {stderr}"
    );

    let recovered = spawn_daemon(
        data_dir.path(),
        ui_dist.path(),
        fake_home.path(),
        &["--reissue-owner-token"],
    );
    let response = http(&recovered.addr, "GET /health HTTP/1.1\r\n", "");
    assert!(response.contains("\"status\":\"pass\""), "{response}");
    assert!(data_dir.path().join("owner-token").exists());
}

#[test]
fn missing_replay_key_enters_diagnostic_only_mode() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    drop(daemon);
    std::fs::remove_file(data_dir.path().join("replay-key")).unwrap();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let health = http(&daemon.addr, "GET /health HTTP/1.1\r\n", "");
    assert!(
        health.starts_with("HTTP/1.1 503") && health.contains("integrity_failure"),
        "health must fail in diagnostic mode: {health}"
    );
    let api = http(&daemon.addr, "GET /api/v1/principal HTTP/1.1\r\n", "");
    assert!(
        api.starts_with("HTTP/1.1 503"),
        "API must be 503 in diagnostic mode: {api}"
    );
    assert!(api.contains("integrity_failure"), "{api}");
    // Never silently regenerate the replay key (plan/12).
    assert!(!data_dir.path().join("replay-key").exists());
}

#[test]
fn reissue_flag_fails_loudly_without_a_replay_key() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    drop(daemon);
    std::fs::remove_file(data_dir.path().join("replay-key")).unwrap();

    let failed = Command::new(env!("CARGO_BIN_EXE_shepherd-server"))
        .args([
            "--data-dir",
            data_dir.path().to_str().unwrap(),
            "serve",
            "--port",
            "0",
            "--ui-dir",
            ui_dist.path().to_str().unwrap(),
            "--reissue-owner-token",
        ])
        .env("HOME", fake_home.path())
        .output()
        .expect("failed to run daemon");
    assert!(
        !failed.status.success(),
        "reissue without a replay key must abort, not enter diagnostic mode"
    );
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert!(
        stderr.contains("replay key") && stderr.contains("reissue"),
        "the error must name the replay key and the refused flag, got: {stderr}"
    );
    // The owner token must be untouched: no rotation happened.
    assert!(data_dir.path().join("owner-token").exists());
}

#[tokio::test]
async fn non_v1_database_refuses_startup() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();

    // Provision a real install first: without a replay key the daemon would
    // enter diagnostic-only mode before ever opening the database.
    drop(spawn_daemon(
        data_dir.path(),
        ui_dist.path(),
        fake_home.path(),
        &[],
    ));

    // Swap in a real SQLite database that is not shepherd's (application_id 0).
    let db = data_dir.path().join("shepherd.db");
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(data_dir.path().join(format!("shepherd.db{suffix}")));
    }
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(&db)
        .create_if_missing(true);
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(options)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT)")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let before = std::fs::read(&db).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_shepherd-server"))
        .args([
            "--data-dir",
            data_dir.path().to_str().unwrap(),
            "serve",
            "--port",
            "0",
            "--ui-dir",
            ui_dist.path().to_str().unwrap(),
        ])
        .env("HOME", fake_home.path())
        .output()
        .expect("failed to run shepherd-server");

    assert!(
        !output.status.success(),
        "a non-v1 database must refuse startup"
    );
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !printed.contains("listening on"),
        "the daemon must not bind: {printed}"
    );
    assert!(
        printed.contains("refusing to open"),
        "the refusal is diagnosed: {printed}"
    );
    // Never reset or delete the user's database (plan rule): bytes untouched.
    assert_eq!(std::fs::read(&db).unwrap(), before);
}

fn run_cli(data_dir: &Path, home: &Path, cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_shepherd-server"))
        .arg("--data-dir")
        .arg(data_dir)
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .output()
        .expect("failed to run shepherd-server")
}

#[test]
fn backup_accepts_relative_and_absolute_outputs() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let work = tempfile::tempdir().unwrap();
    let ui_dist = ui_dir();
    drop(spawn_daemon(
        data_dir.path(),
        ui_dist.path(),
        fake_home.path(),
        &[],
    ));

    let absolute = work.path().join("absolute");
    for output in ["daily", "./dotted", absolute.to_str().unwrap()] {
        let run = run_cli(
            data_dir.path(),
            fake_home.path(),
            work.path(),
            &["backup", "--output", output],
        );
        assert!(
            run.status.success(),
            "backup to {output} failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(work.path().join(output).join("manifest.json").exists());
    }
}

#[tokio::test]
async fn a_dangling_reference_boots_into_diagnostic_mode() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();
    drop(spawn_daemon(
        data_dir.path(),
        ui_dist.path(),
        fake_home.path(),
        &[],
    ));

    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(data_dir.path().join("shepherd.db"))
        .foreign_keys(false);
    let mut conn = sqlx::ConnectOptions::connect(&options).await.unwrap();
    sqlx::query(
        "INSERT INTO goals (id, revision, created_at, updated_at, project_id, title, \
         description, archived) VALUES ('g1', 1, 'x', 'x', 'missing-project', 'g', '', 0)",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    sqlx::Connection::close(conn).await.unwrap();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let health = http(&daemon.addr, "GET /health HTTP/1.1\r\n", "");
    assert!(health.starts_with("HTTP/1.1 503"), "{health}");
    let api = http(&daemon.addr, "GET /api/v1/principal HTTP/1.1\r\n", "");
    assert!(api.starts_with("HTTP/1.1 503"), "{api}");
    assert!(
        api.contains("integrity_failure") && api.contains("foreign key"),
        "{api}"
    );
}

#[test]
fn serve_finishes_an_interrupted_restore_instead_of_provisioning() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let work = tempfile::tempdir().unwrap();
    let ui_dist = ui_dir();
    let data = data_dir.path();
    drop(spawn_daemon(data, ui_dist.path(), fake_home.path(), &[]));
    let backup = work.path().join("backup");
    let run = run_cli(
        data,
        fake_home.path(),
        work.path(),
        &["backup", "--output", backup.to_str().unwrap()],
    );
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    drop(spawn_daemon(
        data,
        ui_dist.path(),
        fake_home.path(),
        &["--reissue-owner-token"],
    ));
    let rotated = std::fs::read(data.join("owner-token")).unwrap();
    let backed_up = std::fs::read(backup.join("owner-token")).unwrap();
    assert_ne!(rotated, backed_up);

    // The state a crash leaves after the first rename: the verified backup
    // staged, the live database already moved, no database in place.
    let staging = data.join(".restore-staging-crashed");
    let recovery = data.join("recovery-crashed");
    std::fs::create_dir(&staging).unwrap();
    std::fs::create_dir(&recovery).unwrap();
    for name in ["shepherd.db", "owner-token", "replay-key"] {
        std::fs::copy(backup.join(name), staging.join(name)).unwrap();
    }
    std::fs::rename(data.join("shepherd.db"), recovery.join("shepherd.db")).unwrap();
    std::fs::write(
        data.join("restore-journal.json"),
        r#"{"staging":".restore-staging-crashed","recovery":"recovery-crashed"}"#,
    )
    .unwrap();

    let daemon = spawn_daemon(data, ui_dist.path(), fake_home.path(), &[]);
    let health = http(&daemon.addr, "GET /health HTTP/1.1\r\n", "");
    assert!(health.contains("\"status\":\"pass\""), "{health}");
    assert_eq!(std::fs::read(data.join("owner-token")).unwrap(), backed_up);
    assert_eq!(
        std::fs::read(recovery.join("owner-token")).unwrap(),
        rotated
    );
    assert!(!data.join("restore-journal.json").exists());
    assert!(!staging.exists());
}

fn wait_for_exit(child: &mut Child, limit: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < deadline, "the daemon did not exit");
        std::thread::sleep(Duration::from_millis(50));
    }
}

// plan/13: SIGTERM lets the in-flight command answer, then frees the data dir.
#[tokio::test]
async fn sigterm_drains_the_in_flight_command_and_releases_the_lock() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();
    let mut daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let token = std::fs::read_to_string(data_dir.path().join("owner-token")).unwrap();

    // An outside writer holds SQLite's write lock, so the command waits in flight.
    let options =
        sqlx::sqlite::SqliteConnectOptions::new().filename(data_dir.path().join("shepherd.db"));
    let mut conn = sqlx::ConnectOptions::connect(&options).await.unwrap();
    sqlx::raw_sql("BEGIN IMMEDIATE")
        .execute(&mut conn)
        .await
        .unwrap();
    let addr = daemon.addr.clone();
    let head = format!(
        "POST /api/v1/projects HTTP/1.1\r\nAuthorization: Bearer {}\r\n\
         Idempotency-Key: {}\r\nContent-Type: application/json\r\n",
        token.trim(),
        uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
    );
    let command = std::thread::spawn(move || http(&addr, &head, "{\"name\":\"P\"}"));
    std::thread::sleep(Duration::from_millis(500));
    let pid = daemon.child.0.id().to_string();
    let killed = Command::new("kill").args(["-TERM", &pid]).status().unwrap();
    assert!(killed.success());
    std::thread::sleep(Duration::from_millis(300));
    sqlx::raw_sql("ROLLBACK").execute(&mut conn).await.unwrap();
    sqlx::Connection::close(conn).await.unwrap();

    let response = command.join().unwrap();
    assert!(response.starts_with("HTTP/1.1 201"), "{response}");
    let status = wait_for_exit(&mut daemon.child.0, Duration::from_secs(15));
    assert!(status.success(), "{status:?}");
    drop(daemon);

    let next = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let health = http(&next.addr, "GET /health HTTP/1.1\r\n", "");
    assert!(health.contains("\"status\":\"pass\""), "{health}");
}

// A second signal ends the drain at once; SQLite discards the unfinished command.
#[tokio::test]
async fn a_second_sigterm_stops_at_once_and_commits_nothing() {
    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();
    let mut daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let token = std::fs::read_to_string(data_dir.path().join("owner-token")).unwrap();

    // An outside writer holds SQLite's write lock, so the command waits in flight.
    let options =
        sqlx::sqlite::SqliteConnectOptions::new().filename(data_dir.path().join("shepherd.db"));
    let mut conn = sqlx::ConnectOptions::connect(&options).await.unwrap();
    sqlx::raw_sql("BEGIN IMMEDIATE")
        .execute(&mut conn)
        .await
        .unwrap();
    let addr = daemon.addr.clone();
    let head = format!(
        "POST /api/v1/projects HTTP/1.1\r\nAuthorization: Bearer {}\r\n\
         Idempotency-Key: {}\r\nContent-Type: application/json\r\n",
        token.trim(),
        uuid::Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
    );
    let command = std::thread::spawn(move || http(&addr, &head, "{\"name\":\"P\"}"));
    std::thread::sleep(Duration::from_millis(500));
    let pid = daemon.child.0.id().to_string();
    for _ in 0..2 {
        let signalled = Command::new("kill").args(["-TERM", &pid]).status().unwrap();
        assert!(signalled.success());
        std::thread::sleep(Duration::from_millis(100));
    }
    // Well inside the 5 s busy wait the command is still serving.
    let status = wait_for_exit(&mut daemon.child.0, Duration::from_secs(2));
    assert!(status.success(), "{status:?}");
    let response = command.join().unwrap();
    assert!(!response.starts_with("HTTP/1.1 201"), "{response}");
    sqlx::raw_sql("ROLLBACK").execute(&mut conn).await.unwrap();
    sqlx::Connection::close(conn).await.unwrap();
    drop(daemon);

    let next = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let head = format!(
        "GET /api/v1/projects HTTP/1.1\r\nAuthorization: Bearer {}\r\n",
        token.trim()
    );
    let projects = http(&next.addr, &head, "");
    assert!(projects.starts_with("HTTP/1.1 200"), "{projects}");
    assert!(projects.contains("\"items\":[]"), "{projects}");
}

// plan/12: a replay key from another install cannot open the stored replies,
// so the daemon refuses to serve with it instead of failing every replay.
#[test]
fn a_mismatched_replay_key_enters_diagnostic_only_mode() {
    use std::os::unix::fs::PermissionsExt;

    let fake_home = tempfile::tempdir().unwrap();
    let data_dir = private_dir();
    let ui_dist = ui_dir();
    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let token = std::fs::read_to_string(data_dir.path().join("owner-token")).unwrap();
    let head = format!(
        "POST /api/v1/projects HTTP/1.1\r\nAuthorization: Bearer {}\r\n\
         Idempotency-Key: {}\r\nContent-Type: application/json\r\n",
        token.trim(),
        uuid::Uuid::now_v7(),
    );
    let created = http(&daemon.addr, &head, "{\"name\":\"P\"}");
    assert!(created.starts_with("HTTP/1.1 201"), "{created}");
    drop(daemon);

    let key_path = data_dir.path().join("replay-key");
    let foreign = [0x5a_u8; 32];
    std::fs::write(&key_path, foreign).unwrap();
    std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600)).unwrap();

    let daemon = spawn_daemon(data_dir.path(), ui_dist.path(), fake_home.path(), &[]);
    let health = http(&daemon.addr, "GET /health HTTP/1.1\r\n", "");
    assert!(health.starts_with("HTTP/1.1 503"), "{health}");
    let api = http(&daemon.addr, "GET /api/v1/principal HTTP/1.1\r\n", "");
    assert!(api.contains("replay key"), "{api}");
    assert_eq!(
        std::fs::read(&key_path).unwrap(),
        foreign,
        "never regenerated"
    );
}
