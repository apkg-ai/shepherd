mod daemon;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use daemon::{private_dir, spawn_daemon, ui_dir, wait_for_exit};

// About 200 bytes a line: several times a 64 KiB pipe plus the log queue.
const REQUESTS: usize = 4_000;

#[test]
fn a_daemon_whose_stderr_nobody_reads_keeps_answering() {
    let (data, ui, home) = (private_dir(), ui_dir(), tempfile::tempdir().unwrap());
    let mut daemon = spawn_daemon(data.path(), ui.path(), home.path(), &[]);
    let stderr = daemon.child.0.stderr.take().unwrap();
    for _ in 0..REQUESTS {
        let response = health(&daemon.addr);
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    }

    let reader = std::thread::spawn(move || {
        BufReader::new(stderr)
            .lines()
            .map(|line| serde_json::from_str::<Value>(&line.unwrap()).expect("a whole JSON line"))
            .collect::<Vec<_>>()
    });
    let pid = daemon.child.0.id().to_string();
    assert!(
        Command::new("kill")
            .args(["-TERM", &pid])
            .status()
            .unwrap()
            .success()
    );
    assert!(wait_for_exit(&mut daemon.child.0, Duration::from_secs(15)).success());
    let lines = reader.join().unwrap();

    let completed = lines
        .iter()
        .filter(|line| line["message"] == "request completed")
        .count();
    let dropped: u64 = lines
        .iter()
        .filter_map(|line| line["dropped"].as_u64())
        .sum();
    assert!(dropped > 0, "the stderr pipe never filled");
    // Only request lines and the shutdown notice log while the stream is full.
    let accounted = completed + usize::try_from(dropped).unwrap();
    assert!(
        (REQUESTS..=REQUESTS + 1).contains(&accounted),
        "{completed} written + {dropped} dropped"
    );
}

/// Fails instead of hanging when the daemon stops answering.
fn health(addr: &str) -> String {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "GET /health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .expect("the daemon answered within 5 s");
    response
}
