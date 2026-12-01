//! A raw line-delimited JSON-RPC driver for the real `shepherd-mcp` binary: no SDK client, so
//! every byte the server writes to stdout is checked.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

pub const BIN: &str = env!("CARGO_BIN_EXE_shepherd-mcp");
pub const LEGACY: &str = "2025-11-25";
pub const STATELESS: &str = "2026-07-28";

const PATIENCE: Duration = Duration::from_secs(30);

/// One `shepherd-mcp` process.
pub struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Lines<BufReader<ChildStdout>>,
    next_id: u64,
    /// The per-request `_meta` of the 2026-07-28 lifecycle; `None` after a legacy `initialize`.
    meta: Option<Value>,
    /// Every stdout line read so far.
    pub transcript: Vec<String>,
}

/// How a finished process ended.
#[derive(Debug)]
pub struct Exit {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Mcp {
    pub fn spawn(url: &str, token: &Path) -> Self {
        let mut child = command(url, token)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            stdin: child.stdin.take(),
            stdout: BufReader::new(child.stdout.take().unwrap()).lines(),
            child,
            next_id: 0,
            meta: None,
            transcript: Vec::new(),
        }
    }

    /// The 2025-11-25 lifecycle: `initialize`, then `notifications/initialized`.
    pub async fn legacy(url: &str, token: &Path) -> (Self, Value) {
        let mut mcp = Self::spawn(url, token);
        let init = mcp
            .result(
                "initialize",
                json!({
                    "protocolVersion": LEGACY,
                    "capabilities": {},
                    "clientInfo": { "name": "shepherd-mcp-tests", "version": "0" },
                }),
            )
            .await;
        mcp.notify("notifications/initialized", json!({})).await;
        (mcp, init)
    }

    /// The 2026-07-28 lifecycle: no handshake, protocol metadata on every request.
    pub fn stateless(url: &str, token: &Path) -> Self {
        let mut mcp = Self::spawn(url, token);
        mcp.send_metadata();
        mcp
    }

    /// From now on, every request carries the 2026-07-28 protocol metadata.
    pub fn send_metadata(&mut self) {
        self.meta = Some(json!({
            "io.modelcontextprotocol/protocolVersion": STATELESS,
            "io.modelcontextprotocol/clientCapabilities": {},
        }));
    }

    pub async fn send(&mut self, frame: Value) {
        let mut line = frame.to_string();
        line.push('\n');
        let stdin = self.stdin.as_mut().expect("stdin is open");
        stdin.write_all(line.as_bytes()).await.unwrap();
        stdin.flush().await.unwrap();
    }

    pub async fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }))
            .await;
    }

    /// Sends a request without waiting; returns its id.
    pub async fn start(&mut self, method: &str, mut params: Value) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        if let Some(meta) = &self.meta {
            params["_meta"] = meta.clone();
        }
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await;
        id
    }

    /// The next stdout line, which must be one JSON-RPC 2.0 frame.
    pub async fn recv(&mut self) -> Value {
        let line = tokio::time::timeout(PATIENCE, self.stdout.next_line())
            .await
            .expect("a frame within 30s")
            .unwrap()
            .expect("stdout is open");
        let frame: Value = serde_json::from_str(&line)
            .unwrap_or_else(|err| panic!("stdout line is not JSON ({err}): {line}"));
        assert_eq!(frame["jsonrpc"], "2.0", "{line}");
        self.transcript.push(line);
        frame
    }

    /// The response to `id`, which must be the next frame.
    pub async fn response(&mut self, id: u64) -> Value {
        let frame = self.recv().await;
        assert_eq!(frame["id"], id, "expected the response to {id}: {frame}");
        frame
    }

    pub async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.start(method, params).await;
        self.response(id).await
    }

    pub async fn result(&mut self, method: &str, params: Value) -> Value {
        let frame = self.request(method, params).await;
        assert!(frame.get("error").is_none(), "{method} failed: {frame}");
        frame["result"].clone()
    }

    pub async fn tools(&mut self) -> Vec<Value> {
        let listed = self.result("tools/list", json!({})).await;
        assert!(listed.get("nextCursor").is_none(), "one page: {listed}");
        listed["tools"].as_array().unwrap().clone()
    }

    pub async fn call(&mut self, name: &str, arguments: Value) -> Outcome {
        Outcome(
            self.result(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            )
            .await,
        )
    }

    /// Ends the session cleanly: exit 0, nothing more on stdout, nothing on stderr. A process
    /// killed on drop instead never writes its coverage profile.
    pub async fn finish(self) {
        let exit = self.close().await;
        assert_eq!(
            (exit.code, exit.stdout.as_str(), exit.stderr.as_str()),
            (0, "", ""),
            "{exit:?}"
        );
    }

    /// Closes stdin and waits for the process to exit by itself.
    pub async fn close(mut self) -> Exit {
        drop(self.stdin.take());
        tokio::time::timeout(PATIENCE, async {
            let mut stdout = String::new();
            while let Some(line) = self.stdout.next_line().await.unwrap() {
                stdout.push_str(&line);
                stdout.push('\n');
            }
            exit(&mut self.child, stdout).await
        })
        .await
        .expect("shepherd-mcp exits within 30s of stdin closing")
    }
}

/// A `tools/call` result.
#[derive(Debug)]
pub struct Outcome(pub Value);

impl Outcome {
    /// The REST response of a successful call; its text content is the same JSON.
    #[track_caller]
    pub fn ok(&self) -> Value {
        assert_eq!(self.0["isError"], false, "{}", self.0);
        self.structured()
    }

    /// The `{code, detail, …}` or Problem of a failed call.
    #[track_caller]
    pub fn err(&self) -> Value {
        assert_eq!(self.0["isError"], true, "{}", self.0);
        self.structured()
    }

    /// A daemon rejection: the Problem, with the daemon's request id.
    #[track_caller]
    pub fn problem(&self, code: &str) -> Value {
        let problem = self.err();
        assert_eq!(problem["code"], code, "{problem}");
        assert!(problem["request_id"].is_string(), "{problem}");
        problem
    }

    /// A local refusal: nothing was sent.
    #[track_caller]
    pub fn refused(&self) -> String {
        let failure = self.err();
        assert_eq!(failure["code"], "client_usage", "{failure}");
        assert_eq!(failure["unknown_outcome"], false, "{failure}");
        assert!(failure.get("request_id").is_none(), "{failure}");
        failure["detail"].as_str().unwrap().to_string()
    }

    fn structured(&self) -> Value {
        let structured = self.0["structuredContent"].clone();
        let text = self.0["content"][0]["text"].as_str().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(text).unwrap(),
            structured,
            "text and structured content agree"
        );
        structured
    }
}

/// Runs a process that must refuse to start; stdin stays open so only startup can end it.
pub async fn refused(url: &str, token: &Path) -> Exit {
    let mut child = command(url, token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdout.take().unwrap();
    tokio::time::timeout(PATIENCE, async {
        let mut stdout = String::new();
        pipe.read_to_string(&mut stdout).await.unwrap();
        exit(&mut child, stdout).await
    })
    .await
    .expect("a refused start exits within 30s; this one is serving")
}

/// Unbounded: each caller puts one deadline around its whole shutdown.
async fn exit(child: &mut Child, stdout: String) -> Exit {
    let status = child.wait().await.unwrap();
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .await
        .unwrap();
    Exit {
        code: status.code().expect("exited, not signalled"),
        stdout,
        stderr,
    }
}

fn command(url: &str, token: &Path) -> Command {
    let mut command = Command::new(BIN);
    command
        .arg("--url")
        .arg(url)
        .arg("--token-file")
        .arg(token)
        .env_remove("SHEPHERD_URL")
        .env_remove("SHEPHERD_TOKEN_FILE")
        .kill_on_drop(true);
    command
}
