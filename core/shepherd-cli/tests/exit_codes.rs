//! One test per exit-code class of the plan/09 table, through the real binary.

mod common;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;

use common::{World, bare, id, key, rev, run};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn usage_errors_exit_2_before_any_request() {
    let w = World::start().await;

    let unknown_flag = w.cmd("api getHealth --nope").await;
    assert_eq!(unknown_flag.code, 2, "{unknown_flag:?}");
    assert!(unknown_flag.stdout.is_empty());
    let bad_enum = w
        .cmd(&format!(
            "api listTasks --project-id {} --status bogus",
            key()
        ))
        .await;
    assert_eq!(bad_enum.code, 2, "{bad_enum:?}");
    assert!(bad_enum.stderr.contains("bogus"), "{bad_enum:?}");

    let no_token = bare(&["--url", &w.server.base_url, "--json", "api", "getHealth"]).await;
    let failure = no_token.local(2);
    assert_eq!(failure["code"], "client_usage");
    assert!(failure["detail"].as_str().unwrap().contains("--token-file"));

    let shared = w.path("shared.token");
    std::fs::copy(w.owner_token(), &shared).unwrap();
    std::fs::set_permissions(&shared, PermissionsExt::from_mode(0o644)).unwrap();
    let failure = w.cmd_as(&shared, "api getHealth").await.local(2);
    assert!(
        failure["detail"].as_str().unwrap().contains("0600"),
        "{failure}"
    );

    let missing_field = w.body(&json!({ "description": "no name" }));
    let failure = w
        .cmd(&format!(
            "api createProject --body-file {missing_field} --idempotency-key {}",
            key()
        ))
        .await
        .local(2);
    assert!(
        failure["detail"].as_str().unwrap().contains("name"),
        "{failure}"
    );
    let not_json = w.path("body.json");
    std::fs::write(&not_json, "{").unwrap();
    w.cmd(&format!(
        "api createProject --body-file {} --idempotency-key {}",
        not_json.display(),
        key()
    ))
    .await
    .local(2);

    let projects = w.cmd("api listProjects").await.json();
    assert!(projects["items"].as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_requests_and_missing_preconditions_exit_2() {
    let w = World::start().await;
    let body = w.body(&json!({ "name": "P" }));

    let problem = w
        .cmd(&format!("api createProject --body-file {body}"))
        .await
        .problem(2);
    assert_eq!(problem["status"], 428, "{problem}");

    let empty = w.body(&json!({ "name": "" }));
    let problem = w
        .cmd(&format!(
            "api createProject --body-file {empty} --idempotency-key {}",
            key()
        ))
        .await
        .problem(2);
    assert_eq!(problem["status"], 422, "{problem}");

    let projects = w.cmd("api listProjects").await.json();
    assert!(projects["items"].as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn authentication_and_permission_failures_exit_3() {
    let w = World::start().await;
    let token = w.path("agent.token");
    let label = w.body(&json!({ "label": "worker" }));
    let issued = w
        .cmd(&format!(
            "api createAgent --body-file {label} --output {}",
            token.display()
        ))
        .await
        .json();

    let body = w.body(&json!({ "name": "P" }));
    let problem = w
        .cmd_as(
            &token,
            &format!(
                "api createProject --body-file {body} --idempotency-key {}",
                key()
            ),
        )
        .await
        .problem(3);
    assert_eq!(problem["status"], 403, "{problem}");

    w.cmd(&format!(
        "api revokeAgent --agent-id {} --body-file {} --idempotency-key {}",
        id(&issued["actor"]),
        w.reason("rotation"),
        key()
    ))
    .await
    .json();
    let problem = w.cmd_as(&token, "api getPrincipal").await.problem(3);
    assert_eq!(problem["status"], 401, "{problem}");
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_resources_exit_4() {
    let w = World::start().await;
    let problem = w
        .cmd(&format!("api getProject --project-id {}", key()))
        .await
        .problem(4);
    assert_eq!(problem["code"], "not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn stale_revisions_and_invalid_states_exit_5_and_change_nothing() {
    let w = World::start().await;
    let body = w.body(&json!({ "name": "P" }));
    let project = w
        .cmd(&format!(
            "api createProject --body-file {body} --idempotency-key {}",
            key()
        ))
        .await
        .json();
    let p = id(&project);
    let events = history_len(&w, &p).await;

    let rename = w.body(&json!({ "name": "Renamed" }));
    let problem = w
        .cmd(&format!(
            "api updateProject --project-id {p} --body-file {rename} --if-match 99 --idempotency-key {}",
            key()
        ))
        .await
        .problem(5);
    assert_eq!(problem["status"], 412, "{problem}");
    let unchanged = w
        .cmd(&format!("api getProject --project-id {p}"))
        .await
        .json();
    assert_eq!(unchanged["name"], "P");
    assert_eq!(rev(&unchanged), rev(&project));
    assert_eq!(history_len(&w, &p).await, events);

    let goal = w
        .cmd(&format!(
            "api createGoal --project-id {p} --body-file {} --idempotency-key {}",
            w.body(&json!({ "title": "G" })),
            key()
        ))
        .await
        .json();
    let epic = w
        .cmd(&format!(
            "api createEpic --project-id {p} --body-file {} --idempotency-key {}",
            w.body(&json!({ "goal_id": id(&goal), "title": "E" })),
            key()
        ))
        .await
        .json();
    let problem = w
        .cmd(&format!(
            "api acceptEpic --project-id {p} --epic-id {} --if-match {} --idempotency-key {}",
            id(&epic),
            rev(&epic),
            key()
        ))
        .await
        .problem(5);
    assert_eq!(problem["status"], 409, "{problem}");
}

async fn history_len(w: &World, project: &str) -> usize {
    let history = w
        .cmd(&format!("api listHistory --project-id {project}"))
        .await
        .json();
    history["items"].as_array().unwrap().len()
}

#[tokio::test(flavor = "multi_thread")]
async fn unreachable_daemons_exit_6_with_the_retry_caveat() {
    let w = World::start().await;
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port())
    };

    let failure = run(&closed, w.owner_token(), &["api", "getHealth"])
        .await
        .local(6);
    assert_eq!(failure["code"], "client_transport");
    assert_eq!(failure["unknown_outcome"], true);

    let token = w.owner_token().to_str().unwrap();
    let human = bare(&["--url", &closed, "--token-file", token, "api", "getHealth"]).await;
    assert_eq!(human.code, 6, "{human:?}");
    assert!(human.stdout.is_empty());
    assert!(human.stderr.contains("same --idempotency-key"), "{human:?}");
    assert!(human.stderr.contains("do not replay yet"), "{human:?}");
}

/// A loopback daemon stand-in that answers every request with `reply`.
fn scripted(reply: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(reply);
        }
    });
    url
}

#[tokio::test(flavor = "multi_thread")]
async fn unreadable_success_bodies_exit_6() {
    let w = World::start().await;
    let url = scripted(
        b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 1\r\nconnection: close\r\n\r\n{",
    );

    let failure = run(&url, w.owner_token(), &["api", "getHealth"])
        .await
        .local(6);
    // The 2xx proves the command ran; only its reply is missing.
    assert_eq!(failure["unknown_outcome"], false, "{failure}");

    let token = w.owner_token().to_str().unwrap();
    let human = bare(&["--url", &url, "--token-file", token, "api", "getHealth"]).await;
    assert_eq!(human.code, 6, "{human:?}");
    assert!(
        human.stderr.contains("read the resource again"),
        "{human:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn unreadable_error_bodies_keep_their_status_class() {
    let w = World::start().await;
    let url = scripted(
        b"HTTP/1.1 503 Service Unavailable\r\ncontent-type: text/plain\r\ncontent-length: 4\r\nconnection: close\r\n\r\nbusy",
    );

    let failure = run(&url, w.owner_token(), &["api", "getHealth"])
        .await
        .local(7);
    assert_eq!(failure["unknown_outcome"], false, "{failure}");

    let token = w.owner_token().to_str().unwrap();
    let human = bare(&["--url", &url, "--token-file", token, "api", "getHealth"]).await;
    assert_eq!(human.code, 7, "{human:?}");
    assert!(human.stderr.contains("status 503"), "{human:?}");
    assert!(!human.stderr.contains("accepted"), "{human:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn unavailable_daemons_exit_7() {
    let w = World::start().await;
    let url = shepherd_server::testing::spawn_diagnostic("disk full").await;
    let run = run(&url, w.owner_token(), &["api", "getPrincipal"]).await;
    let problem = run.problem(7);
    assert_eq!(problem["status"], 503, "{problem}");
}

#[tokio::test(flavor = "multi_thread")]
async fn human_mode_errors_go_to_stderr_as_one_line() {
    let w = World::start().await;
    let token = w.owner_token().to_str().unwrap();
    let missing = key();
    let human = bare(&[
        "--url",
        &w.server.base_url,
        "--token-file",
        token,
        "api",
        "getProject",
        "--project-id",
        &missing,
    ])
    .await;
    assert_eq!(human.code, 4, "{human:?}");
    assert!(human.stdout.is_empty());
    assert!(
        human.stderr.starts_with("error: 404 not_found: "),
        "{human:?}"
    );
    assert!(human.stderr.contains("(request "), "{human:?}");
}
