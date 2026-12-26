// Streamed exportProject/importProject: live round trips, and exact wire bytes on retries.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;

use shepherd_client::{ByteStream, CallOptions, Client, Error, types};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

mod common;

use common::{
    api_error, body_of, capture_client, capture_server, header_value, http_response, keyed,
    live_server, owner_client, problem_response, seed_hierarchy,
};

const DOCUMENT: &str = r#"{"version":"2.0.0","exported_at":"2026-09-14T09:00:00Z"}"#;

async fn collect(mut stream: ByteStream) -> Result<Vec<u8>, Error> {
    let mut body = Vec::new();
    while let Some(chunk) = stream.next_chunk().await? {
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn upload_file(bytes: &[u8]) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("export.json");
    std::fs::write(&file, bytes).unwrap();
    (dir, file)
}

fn imported() -> String {
    let result = serde_json::json!({"project_id": Uuid::now_v7(), "id_map": []});
    http_response("201 Created", "application/json", &result.to_string())
}

async fn import(base_url: &str, file: &Path, opts: &CallOptions) -> Result<ByteStream, Error> {
    capture_client(base_url).import_project(file, opts).await
}

#[tokio::test]
async fn an_export_imports_back_as_a_new_project() {
    let server = live_server().await;
    let client = owner_client(&server);
    let h = seed_hierarchy(&client).await;

    let export = collect(client.export_project(h.project.id).await.unwrap())
        .await
        .unwrap();
    let document: serde_json::Value = serde_json::from_slice(&export).unwrap();
    assert_eq!(document["project"]["id"], h.project.id.to_string());
    assert_eq!(document["tasks"][0]["id"], h.task.id.to_string());

    let (_dir, file) = upload_file(&export);
    let reply = client.import_project(&file, &keyed()).await.unwrap();
    let result: types::ImportResult =
        serde_json::from_slice(&collect(reply).await.unwrap()).unwrap();
    let task = result
        .id_map
        .iter()
        .find(|entry| entry.old_id == h.task.id)
        .expect("the task is mapped");
    let copy = client
        .get_task(result.project_id, task.new_id)
        .await
        .unwrap();
    assert_ne!(result.project_id, h.project.id);
    assert_eq!(copy.title, h.task.title);
}

#[tokio::test]
async fn importing_is_owner_only() {
    let server = live_server().await;
    let owner = owner_client(&server);
    let h = seed_hierarchy(&owner).await;
    let issued = owner
        .create_agent(&types::AgentCreate {
            label: "importer".into(),
        })
        .await
        .unwrap();
    let agent = Client::new(&server.base_url, issued.token).unwrap();
    let export = collect(owner.export_project(h.project.id).await.unwrap())
        .await
        .unwrap();
    let (_dir, file) = upload_file(&export);

    let err = agent.import_project(&file, &keyed()).await.unwrap_err();
    assert_eq!(api_error(err).code, "forbidden");
    let err = agent.export_project(h.project.id).await.unwrap_err();
    assert_eq!(api_error(err).code, "forbidden");
}

#[tokio::test]
async fn a_keyed_import_resends_the_whole_file_with_the_same_key() {
    let busy = problem_response("503 Service Unavailable", "storage_busy");
    let server = capture_server(vec![None, Some(busy), Some(imported())]).await;
    let (_dir, file) = upload_file(DOCUMENT.as_bytes());
    let key = Uuid::now_v7();

    let reply = import(
        &server.base_url,
        &file,
        &CallOptions::new().idempotency_key(key),
    )
    .await
    .unwrap();
    let result: types::ImportResult =
        serde_json::from_slice(&collect(reply).await.unwrap()).unwrap();
    assert!(result.id_map.is_empty());

    assert_eq!(server.accepted.load(Ordering::SeqCst), 3);
    let requests = server.requests();
    assert_eq!(requests.len(), 2, "the dropped attempt is not recorded");
    for request in &requests {
        assert!(
            request.starts_with("POST /api/v1/imports HTTP/1.1"),
            "{request}"
        );
        assert_eq!(
            header_value(request, "content-type").unwrap(),
            "application/json"
        );
        assert_eq!(
            header_value(request, "idempotency-key").unwrap(),
            key.to_string()
        );
        assert_eq!(body_of(request), DOCUMENT);
    }
}

#[tokio::test]
async fn an_unkeyed_import_is_not_retried() {
    let server = capture_server(vec![None, None]).await;
    let (_dir, file) = upload_file(DOCUMENT.as_bytes());

    let err = import(&server.base_url, &file, &CallOptions::new())
        .await
        .unwrap_err();
    assert!(err.unknown_outcome());
    assert!(
        matches!(err, Error::Transport { attempts: 1, .. }),
        "{err:?}"
    );
    assert_eq!(server.accepted.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_upload_that_is_not_a_regular_file_is_refused_before_sending() {
    let server = capture_server(Vec::new()).await;
    let dir = tempfile::tempdir().unwrap();

    for path in [dir.path().to_path_buf(), dir.path().join("missing.json")] {
        let err = import(&server.base_url, &path, &keyed()).await.unwrap_err();
        assert!(matches!(err, Error::Usage { .. }), "{err:?}");
    }
    assert_eq!(server.accepted.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_retry_that_cannot_reopen_the_file_keeps_the_outcome_unknown() {
    let server = capture_server(vec![None, Some(imported())]).await;
    let (_dir, file) = upload_file(DOCUMENT.as_bytes());
    let accepted = server.accepted.clone();
    let opts = keyed();

    let remove_after_first_attempt = async {
        while accepted.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
        std::fs::remove_file(&file).unwrap();
    };
    let (reply, ()) = tokio::join!(
        import(&server.base_url, &file, &opts),
        remove_after_first_attempt
    );

    let err = reply.unwrap_err();
    assert!(err.unknown_outcome(), "{err:?}");
    assert!(
        matches!(err, Error::Transport { attempts: 1, .. }),
        "{err:?}"
    );
    assert_eq!(server.accepted.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_export_retries_like_a_read_and_asks_for_json() {
    let exported = http_response("200 OK", "application/json", DOCUMENT);
    let server = capture_server(vec![None, Some(exported)]).await;
    let project = Uuid::now_v7();

    let body = collect(
        capture_client(&server.base_url)
            .export_project(project)
            .await
            .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(body, DOCUMENT.as_bytes());

    assert_eq!(server.accepted.load(Ordering::SeqCst), 2);
    let request = &server.requests()[0];
    assert!(
        request.starts_with(&format!("GET /api/v1/projects/{project}/export HTTP/1.1")),
        "{request}"
    );
    assert_eq!(header_value(request, "accept").unwrap(), "application/json");
}

#[tokio::test]
async fn an_export_problem_or_wrong_media_type_is_an_error() {
    let missing = problem_response("404 Not Found", "not_found");
    let html = http_response("200 OK", "text/html", "<!doctype html>");
    let server = capture_server(vec![Some(missing), Some(html)]).await;
    let client = capture_client(&server.base_url);

    let err = client.export_project(Uuid::now_v7()).await.unwrap_err();
    assert_eq!(api_error(err).code, "not_found");
    let err = client.export_project(Uuid::now_v7()).await.unwrap_err();
    assert!(
        matches!(err, Error::Decode { status: 200, ref message } if message.contains("application/json")),
        "{err:?}"
    );
    assert_eq!(server.requests().len(), 2, "neither is retried");
}

#[tokio::test]
async fn a_truncated_export_body_is_a_transport_failure() {
    let truncated = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 100\r\nconnection: close\r\n\r\n{\"version\"".to_string();
    let server = capture_server(vec![Some(truncated)]).await;

    let stream = capture_client(&server.base_url)
        .export_project(Uuid::now_v7())
        .await
        .unwrap();
    let err = collect(stream).await.unwrap_err();
    assert!(matches!(err, Error::Transport { .. }), "{err:?}");
}

/// The loopback authority the gate's Host allowlist matches exactly.
fn authority(server: &shepherd_server::testing::LiveServer) -> String {
    server
        .base_url
        .strip_prefix("http://")
        .expect("a plain-http base url")
        .to_string()
}

fn owner_token(server: &shepherd_server::testing::LiveServer) -> String {
    std::fs::read_to_string(&server.owner_token_path)
        .unwrap()
        .trim_end()
        .to_string()
}

/// Reads a whole response so the next read starts at the next response.
async fn read_response(socket: &mut tokio::net::TcpStream) -> std::io::Result<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(end) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            break end;
        }
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed before the response head",
            ));
        }
        buf.extend_from_slice(&chunk[..read]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let content_length = head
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
    while buf.len() < head_end + 4 + content_length {
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..read]);
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

#[tokio::test]
async fn a_refused_import_lets_the_client_finish_its_upload() {
    let server = live_server().await;
    let authority = authority(&server);
    let token = owner_token(&server);
    let mut socket = tokio::net::TcpStream::connect(&authority).await.unwrap();

    let head = format!(
        "POST /api/v1/imports HTTP/1.1\r\n\
         Host: {authority}\r\n\
         Authorization: Bearer {token}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: 131072\r\n\
         \r\n"
    );
    socket.write_all(head.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    socket.write_all(&[b' '; 65536]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    socket.write_all(&[b' '; 65536]).await.unwrap();

    let response = tokio::time::timeout(Duration::from_secs(10), read_response(&mut socket))
        .await
        .expect("the refusal arrives within 10 s")
        .unwrap();
    assert!(
        response.starts_with("HTTP/1.1 428 Precondition Required"),
        "{response}"
    );

    // The connection stays usable: the refusal did not reset it mid-upload.
    let get = format!("GET /api/v1/openapi.yaml HTTP/1.1\r\nHost: {authority}\r\n\r\n");
    socket.write_all(get.as_bytes()).await.unwrap();
    let second = tokio::time::timeout(Duration::from_secs(10), read_response(&mut socket))
        .await
        .expect("the follow-up request is answered within 10 s")
        .unwrap();
    assert!(second.starts_with("HTTP/1.1 200 OK"), "{second}");
}

#[tokio::test]
async fn a_refused_upload_that_expects_continue_gets_no_interim_response() {
    let server = live_server().await;
    let authority = authority(&server);
    let token = owner_token(&server);
    let mut socket = tokio::net::TcpStream::connect(&authority).await.unwrap();

    let head = format!(
        "POST /api/v1/imports HTTP/1.1\r\n\
         Host: {authority}\r\n\
         Authorization: Bearer {token}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: 131072\r\n\
         Expect: 100-continue\r\n\
         \r\n"
    );
    socket.write_all(head.as_bytes()).await.unwrap();

    let response = tokio::time::timeout(Duration::from_secs(10), read_response(&mut socket))
        .await
        .expect("the refusal arrives within 10 s")
        .unwrap();
    assert!(
        response.starts_with("HTTP/1.1 428 Precondition Required"),
        "the first status line is the refusal, not an interim 100: {response}"
    );
}

#[tokio::test]
async fn a_large_refused_import_reports_the_refusal() {
    let server = live_server().await;
    let client = owner_client(&server);
    let mut bytes = vec![b'{'];
    bytes.resize(32 * 1024 * 1024, b' ');
    let (_dir, file) = upload_file(&bytes);

    let err = client
        .import_project(&file, &CallOptions::new())
        .await
        .unwrap_err();
    assert_eq!(api_error(err).code, "precondition_required");
}
