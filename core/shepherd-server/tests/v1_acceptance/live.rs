use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tempfile::TempDir;
use uuid::Uuid;

use crate::daemon::{Daemon, KillOnDrop, private_dir, spawn_daemon, ui_dir, wait_for_exit};

pub struct Reply {
    pub status: u16,
    pub body: Value,
}

impl Reply {
    pub fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or_default()
    }
}

/// A blocking JSON client for the daemon process, one connection per call.
#[derive(Clone)]
pub struct Client {
    pub addr: String,
}

impl Client {
    pub fn send(
        &self,
        token: &str,
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: Option<&Value>,
    ) -> Reply {
        self.try_send(token, method, path, headers, body)
            .unwrap_or_else(|err| panic!("{method} {path}: {err}"))
    }

    /// Like [`Client::send`], but a lost connection is an error: the outcome is unknown.
    pub fn try_send(
        &self,
        token: &str,
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: Option<&Value>,
    ) -> std::io::Result<Reply> {
        let mut head = format!("{method} {path} HTTP/1.1\r\nAuthorization: Bearer {token}\r\n");
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        let text = body.map(Value::to_string).unwrap_or_default();
        if body.is_some() {
            head.push_str("Content-Type: application/json\r\n");
        }
        let raw = exchange(&self.addr, &head, &text)?;
        let status = raw
            .split(' ')
            .nth(1)
            .and_then(|code| code.parse().ok())
            .ok_or_else(|| std::io::Error::other(format!("no status line: {raw:?}")))?;
        let (head, payload) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let declared = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        });
        if declared.is_some_and(|length| payload.len() < length) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                format!("reply cut off: {raw:?}"),
            ));
        }
        Ok(Reply {
            status,
            body: serde_json::from_str(payload).unwrap_or(Value::Null),
        })
    }

    pub fn get(&self, token: &str, path: &str) -> Value {
        let reply = self.send(token, "GET", path, &[], None);
        assert_eq!(reply.status, 200, "GET {path}: {}", reply.body);
        reply.body
    }

    /// A POST command under a fresh Idempotency-Key.
    pub fn post(&self, token: &str, path: &str, headers: &[(&str, String)], body: &Value) -> Reply {
        self.post_keyed(token, path, &new_key(), headers, body)
    }

    pub fn post_keyed(
        &self,
        token: &str,
        path: &str,
        key: &str,
        headers: &[(&str, String)],
        body: &Value,
    ) -> Reply {
        let mut all = vec![("Idempotency-Key", key.to_string())];
        all.extend(headers.iter().cloned());
        self.send(token, "POST", path, &all, Some(body))
    }

    pub fn created(&self, token: &str, path: &str, body: &Value) -> Value {
        let reply = self.post(token, path, &[], body);
        assert_eq!(reply.status, 201, "POST {path}: {}", reply.body);
        reply.body
    }
}

/// One request on its own connection, read until the daemon closes it.
pub fn exchange(addr: &str, head: &str, body: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    write!(
        stream,
        "{head}Host: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    Ok(response)
}

pub fn new_key() -> String {
    Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string()
}

pub fn if_match(resource: &Value) -> (&'static str, String) {
    (
        "If-Match",
        format!("\"{}\"", resource["revision"].as_i64().unwrap()),
    )
}

pub fn lease(grant: &Value) -> (&'static str, String) {
    (
        "X-Lease-Token",
        grant["lease_token"].as_str().unwrap().to_string(),
    )
}

/// A daemon process whose output is collected whole: an unread pipe would
/// make the daemon drop log lines.
pub struct Process {
    pub child: KillOnDrop,
    pub output: Arc<Mutex<String>>,
}

impl Process {
    pub fn spawn(data: &Path, ui: &Path, home: &Path) -> (Self, String) {
        let Daemon {
            mut child,
            addr,
            stdout,
        } = spawn_daemon(data, ui, home, &[]);
        let output = Arc::new(Mutex::new(String::new()));
        let stderr = BufReader::new(child.0.stderr.take().unwrap()).lines();
        for lines in [
            Box::new(stdout) as Box<dyn Iterator<Item = _> + Send>,
            Box::new(stderr),
        ] {
            let sink = output.clone();
            std::thread::spawn(move || {
                for line in lines.map_while(Result::ok) {
                    let mut sink = sink.lock().unwrap();
                    sink.push_str(&line);
                    sink.push('\n');
                }
            });
        }
        (Self { child, output }, addr)
    }

    pub fn terminate(mut self) -> ExitStatus {
        let pid = self.child.0.id().to_string();
        let signalled = Command::new("kill").args(["-TERM", &pid]).status().unwrap();
        assert!(signalled.success());
        wait_for_exit(&mut self.child.0, Duration::from_secs(10))
    }

    pub fn log(&self) -> String {
        self.output.lock().unwrap().clone()
    }
}

/// The built daemon on a private data directory that outlives restarts.
pub struct Live {
    pub data: TempDir,
    pub ui: TempDir,
    pub home: TempDir,
    pub process: Option<Process>,
    pub client: Client,
    pub owner: String,
}

impl Live {
    pub fn start() -> Self {
        let mut live = Self {
            data: private_dir(),
            ui: ui_dir(),
            home: tempfile::tempdir().unwrap(),
            process: None,
            client: Client {
                addr: String::new(),
            },
            owner: String::new(),
        };
        live.restart();
        live
    }

    pub fn restart(&mut self) {
        assert!(self.process.is_none(), "stop the daemon before restarting");
        let (process, addr) = Process::spawn(self.data.path(), self.ui.path(), self.home.path());
        self.client = Client { addr };
        self.owner = owner_token(self.data.path());
        self.process = Some(process);
    }

    /// SIGKILL: no drain, no checkpoint.
    pub fn kill(&mut self) {
        let mut process = self.process.take().expect("a running daemon");
        process.child.0.kill().unwrap();
        process.child.0.wait().unwrap();
    }

    /// SIGTERM, which must stop the daemon cleanly.
    pub fn stop(&mut self) {
        let process = self.process.take().expect("a running daemon");
        let log = process.log();
        let status = process.terminate();
        assert!(status.success(), "daemon exited with {status}:\n{log}");
    }
}

fn owner_token(data: &Path) -> String {
    std::fs::read_to_string(data.join("owner-token"))
        .unwrap()
        .trim()
        .to_string()
}
