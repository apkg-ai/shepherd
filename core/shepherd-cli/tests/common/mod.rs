// Shared CLI test world; each integration binary uses its own subset.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::Value;
use shepherd_server::testing::LiveServer;
use tempfile::TempDir;
use tokio::process::{Child, Command};

pub const BIN: &str = env!("CARGO_BIN_EXE_shepherd");

/// One finished `shepherd` process.
#[derive(Debug)]
pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    /// A success: exit 0, one JSON document on stdout, nothing on stderr.
    #[track_caller]
    pub fn json(&self) -> Value {
        assert_eq!(self.code, 0, "{self:#?}");
        assert!(self.stderr.is_empty(), "{self:#?}");
        serde_json::from_str(&self.stdout).unwrap_or_else(|err| panic!("{err}: {self:#?}"))
    }

    /// A server rejection: the exit code, empty stdout and the Problem JSON on stderr.
    #[track_caller]
    pub fn problem(&self, code: i32) -> Value {
        assert_eq!(self.code, code, "{self:#?}");
        assert!(self.stdout.is_empty(), "{self:#?}");
        let problem: Value = serde_json::from_str(self.stderr.trim_end())
            .unwrap_or_else(|err| panic!("{err}: {self:#?}"));
        assert!(problem["request_id"].is_string(), "{self:#?}");
        problem
    }

    /// A local rejection: the exit code, empty stdout and `{code, detail}` JSON on stderr.
    #[track_caller]
    pub fn local(&self, code: i32) -> Value {
        assert_eq!(self.code, code, "{self:#?}");
        assert!(self.stdout.is_empty(), "{self:#?}");
        let failure: Value = serde_json::from_str(self.stderr.trim_end())
            .unwrap_or_else(|err| panic!("{err}: {self:#?}"));
        assert!(failure.get("request_id").is_none(), "{self:#?}");
        failure
    }
}

/// A live daemon, its owner token and a scratch directory for bodies and secret files.
pub struct World {
    pub server: LiveServer,
    pub scratch: TempDir,
    files: AtomicUsize,
    called: Mutex<BTreeSet<String>>,
}

impl World {
    pub async fn start() -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().to_str().unwrap();
        assert!(
            !path.contains(char::is_whitespace),
            "cmd lines split {path}"
        );
        Self {
            server: LiveServer::spawn().await,
            scratch,
            files: AtomicUsize::new(0),
            called: Mutex::new(BTreeSet::new()),
        }
    }

    pub fn owner_token(&self) -> &Path {
        &self.server.owner_token_path
    }

    /// `shepherd --json LINE` as the owner; LINE is split on whitespace like a shell would.
    pub async fn cmd(&self, line: &str) -> Run {
        self.cmd_as(self.owner_token(), line).await
    }

    /// `shepherd --json LINE` with the given token file.
    pub async fn cmd_as(&self, token: &Path, line: &str) -> Run {
        let args: Vec<&str> = line.split_whitespace().collect();
        self.run_as(token, &args).await
    }

    /// `shepherd LINE` as the owner in human mode (no `--json`).
    pub async fn human(&self, line: &str) -> Run {
        let token = self.owner_token().to_str().unwrap();
        let mut args = vec!["--url", &self.server.base_url, "--token-file", token];
        args.extend(line.split_whitespace());
        bare(&args).await
    }

    /// `shepherd --json` as the owner.
    pub async fn owner<S: AsRef<OsStr>>(&self, args: &[S]) -> Run {
        self.run_as(self.owner_token(), args).await
    }

    /// `shepherd --json` with the given token file.
    pub async fn run_as<S: AsRef<OsStr>>(&self, token: &Path, args: &[S]) -> Run {
        let run = run(&self.server.base_url, token, args).await;
        self.record(args, &run);
        run
    }

    /// `shepherd --json LINE` as the owner, with `input` on stdin.
    pub async fn cmd_stdin(&self, line: &str, input: &str) -> Run {
        use tokio::io::AsyncWriteExt;
        let args: Vec<&str> = line.split_whitespace().collect();
        let mut child = command(&self.server.base_url, self.owner_token(), &args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).await.unwrap();
        drop(stdin);
        let run = finish(child.wait_with_output()).await;
        self.record(&args, &run);
        run
    }

    /// Starts `shepherd --json` without waiting, stdout and stderr piped.
    pub fn spawn_as<S: AsRef<OsStr>>(&self, token: &Path, args: &[S]) -> Child {
        self.record_name(args);
        spawn(&self.server.base_url, token, args)
    }

    /// `shepherd --json` as the owner, unable to write a byte to any file: saving fails after the request.
    pub async fn capped<S: AsRef<OsStr>>(&self, args: &[S], stdout: Option<&Path>) -> Run {
        // An ignored SIGXFSZ survives exec, so the size limit surfaces as EFBIG instead of a kill.
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg("trap '' XFSZ; ulimit -f 0; exec \"$@\"")
            .arg("sh")
            .arg(BIN)
            .arg("--url")
            .arg(&self.server.base_url)
            .arg("--token-file")
            .arg(self.owner_token())
            .arg("--json")
            .args(args)
            .env_remove("SHEPHERD_URL")
            .env_remove("SHEPHERD_TOKEN_FILE")
            // The limit would also fail an instrumented binary's coverage profile, which then writes to stderr.
            .env("LLVM_PROFILE_FILE", "/dev/null")
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        match stdout {
            Some(path) => command.stdout(std::fs::File::create(path).unwrap()),
            None => command.stdout(Stdio::piped()),
        };
        // `output()` would pipe stdout over the file; `wait_with_output` keeps it.
        finish(command.spawn().unwrap().wait_with_output()).await
    }

    /// Writes a JSON body to a fresh scratch file and returns its path.
    pub fn body(&self, value: &Value) -> String {
        let path = self.path("body.json");
        std::fs::write(&path, value.to_string()).unwrap();
        path.to_str().unwrap().to_string()
    }

    /// A `{"reason": text}` body file.
    pub fn reason(&self, text: &str) -> String {
        self.body(&serde_json::json!({ "reason": text }))
    }

    /// A fresh, not yet existing scratch path ending in `name`.
    pub fn path(&self, name: &str) -> PathBuf {
        let n = self.files.fetch_add(1, Ordering::Relaxed);
        self.scratch.path().join(format!("{n}-{name}"))
    }

    /// [`World::path`] as a command-line argument.
    pub fn arg(&self, name: &str) -> String {
        self.path(name).to_str().unwrap().to_string()
    }

    /// Operations that reached the daemon: a success, or a rejection carrying a Problem.
    pub fn called(&self) -> BTreeSet<String> {
        self.called.lock().unwrap().clone()
    }

    fn record<S: AsRef<OsStr>>(&self, args: &[S], run: &Run) {
        let answered = run.code == 0
            || serde_json::from_str::<Value>(run.stderr.trim_end())
                .is_ok_and(|problem| problem["request_id"].is_string());
        if answered {
            self.record_name(args);
        }
    }

    fn record_name<S: AsRef<OsStr>>(&self, args: &[S]) {
        let args: Vec<&OsStr> = args.iter().map(AsRef::as_ref).collect();
        if let Some(at) = args.iter().position(|arg| *arg == "api") {
            let name = args[at + 1].to_str().unwrap().to_string();
            self.called.lock().unwrap().insert(name);
        }
    }
}

/// A project without planning or proposals, holding one open task ready to execute.
pub struct Seed {
    pub project: String,
    pub epic: String,
    pub task: Value,
}

impl World {
    pub async fn seed(&self) -> Seed {
        let settings = serde_json::json!({
            "proposal_gate": false,
            "planning_required": false,
            "plan_review": "human",
            "work_review": "human",
            "memory": false,
        });
        let body = self.body(&serde_json::json!({ "name": "P", "settings": settings }));
        let project = self
            .cmd(&format!(
                "api createProject --body-file {body} --idempotency-key {}",
                key()
            ))
            .await
            .json();
        let p = id(&project);
        let goal = self
            .cmd(&format!(
                "api createGoal --project-id {p} --body-file {} --idempotency-key {}",
                self.body(&serde_json::json!({ "title": "G" })),
                key()
            ))
            .await
            .json();
        let epic = self
            .cmd(&format!(
                "api createEpic --project-id {p} --body-file {} --idempotency-key {}",
                self.body(&serde_json::json!({ "goal_id": id(&goal), "title": "E" })),
                key()
            ))
            .await
            .json();
        let task = self
            .cmd(&format!(
                "api createTask --project-id {p} --body-file {} --idempotency-key {}",
                self.body(&serde_json::json!({
                    "epic_id": id(&epic),
                    "title": "T",
                    "type_key": "code",
                })),
                key()
            ))
            .await
            .json();
        Seed {
            project: p,
            epic: id(&epic),
            task,
        }
    }
}

/// Asserts a secret appears in neither output stream.
#[track_caller]
pub fn assert_secret_free(run: &Run, secret: &str) {
    assert!(
        secret.len() >= 16,
        "too short to be a credential: {secret:?}"
    );
    assert!(!run.stdout.contains(secret), "secret on stdout: {run:#?}");
    assert!(!run.stderr.contains(secret), "secret on stderr: {run:#?}");
}

/// `shepherd --url URL --token-file TOKEN --json ARGS…`, isolated from the caller's environment.
pub async fn run<S: AsRef<OsStr>>(url: &str, token: &Path, args: &[S]) -> Run {
    finish(command(url, token, args).output()).await
}

/// Starts `shepherd --url URL --token-file TOKEN --json ARGS…`, stdout and stderr piped.
pub fn spawn<S: AsRef<OsStr>>(url: &str, token: &Path, args: &[S]) -> Child {
    command(url, token, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// `shepherd ARGS…` with no implicit flags.
pub async fn bare<S: AsRef<OsStr>>(args: &[S]) -> Run {
    finish(isolated().args(args).output()).await
}

/// Waits for the process; one still running at the deadline has hung, and failing beats stalling CI.
async fn finish(output: impl Future<Output = std::io::Result<Output>>) -> Run {
    let output = tokio::time::timeout(Duration::from_secs(30), output)
        .await
        .expect("shepherd exits within 30s")
        .unwrap();
    Run {
        code: output
            .status
            .code()
            .expect("shepherd exited, not signalled"),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

fn command<S: AsRef<OsStr>>(url: &str, token: &Path, args: &[S]) -> Command {
    let mut command = isolated();
    command
        .arg("--url")
        .arg(url)
        .arg("--token-file")
        .arg(token)
        .arg("--json")
        .args(args);
    command
}

fn isolated() -> Command {
    let mut command = Command::new(BIN);
    command
        .env_remove("SHEPHERD_URL")
        .env_remove("SHEPHERD_TOKEN_FILE")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

#[track_caller]
pub fn id(resource: &Value) -> String {
    resource["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no id in {resource}"))
        .to_string()
}

/// The `revision` of a JSON resource, as the `--if-match` argument.
#[track_caller]
pub fn rev(resource: &Value) -> String {
    resource["revision"]
        .as_u64()
        .unwrap_or_else(|| panic!("no revision in {resource}"))
        .to_string()
}

/// A fresh `--idempotency-key` value.
pub fn key() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Mode bits of a file, without the type bits.
pub fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}
