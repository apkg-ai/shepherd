// The built daemon binary, driven over real processes and sockets.
// Each binary test uses its own subset.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct KillOnDrop(pub Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Daemon {
    pub child: KillOnDrop,
    pub addr: String,
    // Kept open so later daemon prints cannot EPIPE, and so tests can drain
    // everything printed after the listen line.
    pub stdout: std::io::Lines<BufReader<std::process::ChildStdout>>,
}

impl Daemon {
    /// Kills the daemon and returns everything it printed after the listen
    /// line, plus all of stderr.
    pub fn kill_and_collect_output(mut self) -> String {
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

pub fn spawn_daemon(data_dir: &Path, ui_dir: &Path, home: &Path, extra: &[&str]) -> Daemon {
    let ui = ui_dir.to_str().unwrap();
    let data = data_dir.to_str().unwrap();
    let mut args = vec!["--data-dir", data, "serve", "--port", "0", "--ui-dir", ui];
    args.extend_from_slice(extra);
    let mut command = Command::new(env!("CARGO_BIN_EXE_shepherd-server"));
    command.args(&args).env("HOME", home);
    spawn_command(command)
}

/// Spawns a prepared `serve` command and waits for its listen line.
pub fn spawn_command(mut command: Command) -> Daemon {
    let child = command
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

pub fn http(addr: &str, request_head: &str, body: &str) -> String {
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
pub fn private_dir() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap()
}

pub fn ui_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><html><body><div id=\"root\"></div></body></html>",
    )
    .unwrap();
    dir
}

pub fn run_cli(data_dir: &Path, home: &Path, cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_shepherd-server"))
        .arg("--data-dir")
        .arg(data_dir)
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .output()
        .expect("failed to run shepherd-server")
}

pub fn wait_for_exit(child: &mut Child, limit: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < deadline, "the daemon did not exit");
        std::thread::sleep(Duration::from_millis(50));
    }
}
