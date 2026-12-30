// Shared client test fixtures; each integration binary uses its own subset.
#![allow(dead_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use shepherd_client::{CallOptions, Client, Error, Secret, types};
use shepherd_server::testing::LiveServer;
use uuid::Uuid;

pub async fn live_server() -> LiveServer {
    LiveServer::spawn().await
}

pub fn owner_client(server: &LiveServer) -> Client {
    Client::from_token_file(&server.base_url, &server.owner_token_path).unwrap()
}

pub fn keyed() -> CallOptions {
    CallOptions::new().idempotency_key(Uuid::now_v7())
}

pub struct Hierarchy {
    pub project: types::Project,
    pub epic: types::Epic,
    pub task: types::Task,
}

/// Owner-created project -> goal -> epic -> one executable task, all through
/// the client's public typed methods; memory off (not about the memory task).
pub async fn seed_hierarchy(client: &Client) -> Hierarchy {
    let project = client
        .create_project(
            &types::ProjectCreate::builder("P".into())
                .settings(types::ProjectSettings {
                    memory: false,
                    plan_review: types::ReviewPolicy::Human,
                    planning_required: false,
                    proposal_gate: true,
                    work_review: types::ReviewPolicy::Human,
                })
                .build(),
            &keyed(),
        )
        .await
        .unwrap();
    let goal = client
        .create_goal(project.id, &types::GoalCreate::new("G".into()), &keyed())
        .await
        .unwrap();
    let epic = client
        .create_epic(
            project.id,
            &types::EpicCreate::new(goal.id, "E".into()),
            &keyed(),
        )
        .await
        .unwrap();
    let task = client
        .create_task(
            project.id,
            &types::TaskCreate::new(epic.id, "T".into(), "code".into()),
            &keyed(),
        )
        .await
        .unwrap();
    Hierarchy {
        project,
        epic,
        task,
    }
}

pub fn api_error(err: Error) -> types::Problem {
    match err {
        Error::Api(problem) => *problem,
        other => panic!("expected Api error, got {other:?}"),
    }
}

// ── Scripted capture server for exact-wire and retry assertions ─────────

pub struct CaptureServer {
    pub base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    pub accepted: Arc<AtomicUsize>,
}

impl CaptureServer {
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

/// One scripted entry per accepted connection: `Some(response)` reads the
/// request, records it and replies; `None` drops the connection unread.
pub async fn capture_server(script: Vec<Option<String>>) -> CaptureServer {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let accepted = Arc::new(AtomicUsize::new(0));
    let recorded = requests.clone();
    let count = accepted.clone();
    tokio::spawn(async move {
        let mut script = script.into_iter();
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            count.fetch_add(1, Ordering::SeqCst);
            match script.next().unwrap_or(None) {
                None => drop(socket),
                Some(response) => {
                    use tokio::io::AsyncWriteExt;
                    let raw = read_request(&mut socket).await;
                    recorded.lock().unwrap().push(raw);
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                }
            }
        }
    });
    CaptureServer {
        base_url,
        requests,
        accepted,
    }
}

pub async fn read_request(socket: &mut tokio::net::TcpStream) -> String {
    use tokio::io::AsyncReadExt;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&buf[..end]).to_string();
            if header_value(&format!("\r\n{headers}"), "transfer-encoding").as_deref()
                == Some("chunked")
            {
                while !buf.ends_with(b"0\r\n\r\n") {
                    let n = socket.read(&mut chunk).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let body = dechunk(&buf[end + 4..]);
                return format!("{headers}\r\n\r\n{}", String::from_utf8_lossy(&body));
            }
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("content-length") {
                        value.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            while buf.len() < end + 4 + content_length {
                let n = socket.read(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            return String::from_utf8_lossy(&buf).to_string();
        }
        let n = socket.read(&mut chunk).await.unwrap();
        if n == 0 {
            return String::from_utf8_lossy(&buf).to_string();
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

pub fn http_response(status_line: &str, content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status_line}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

pub fn problem_json(status: u16, code: &str) -> String {
    serde_json::json!({
        "type": format!("urn:shepherd:error:{code}"),
        "title": code,
        "status": status,
        "code": code,
        "detail": "scripted",
        "request_id": "00000000-0000-0000-0000-000000000000",
    })
    .to_string()
}

pub fn problem_response(status_line: &str, code: &str) -> String {
    let status: u16 = status_line.split(' ').next().unwrap().parse().unwrap();
    http_response(
        status_line,
        "application/problem+json",
        &problem_json(status, code),
    )
}

pub fn capture_client(base_url: &str) -> Client {
    Client::new(base_url, Secret::new("capture-token".into())).unwrap()
}

pub fn header_value(request: &str, name: &str) -> Option<String> {
    request.lines().skip(1).find_map(|line| {
        let (header, value) = line.split_once(':')?;
        header
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_string())
    })
}

pub fn body_of(request: &str) -> &str {
    request
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("")
}

/// Decodes an HTTP/1.1 chunked body, such as a streamed file upload.
fn dechunk(mut raw: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    while let Some(line) = raw.windows(2).position(|pair| pair == b"\r\n") {
        let size = std::str::from_utf8(&raw[..line]).unwrap().trim();
        let size = usize::from_str_radix(size, 16).unwrap();
        if size == 0 {
            break;
        }
        let start = line + 2;
        body.extend_from_slice(&raw[start..start + size]);
        raw = &raw[start + size + 2..];
    }
    body
}
