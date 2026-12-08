//! The bridge serves the mock over HTTP, and lets in only whoever
//! started it.
#![cfg(feature = "test-bridge")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

/// Sends a request; answers the status and the body.
fn http(port: u16, method: &str, path: &str, headers: &str, body: &Value) -> (u16, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let body = body.to_string();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let status = answer.split(' ').nth(1).unwrap().parse().unwrap();
    (
        status,
        serde_json::from_str(answer.split_once("\r\n\r\n").unwrap().1).unwrap(),
    )
}

#[test]
fn the_bridge_serves_the_mock_to_its_starter_only() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_supersonic-desktop-bridge"))
        .args(["--manual-clock", "--listener"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    // "listening on http://127.0.0.1:PORT token TOKEN"
    let words: Vec<&str> = line.split_whitespace().collect();
    let port: u16 = words[2].rsplit(':').next().unwrap().parse().unwrap();
    let token = words[4];
    assert_eq!(token.len(), 32);
    let good = format!("Host: 127.0.0.1:{port}\r\nX-Bridge-Token: {token}\r\n");
    let ask = |headers: &str, body: Value| http(port, "POST", "/invoke", headers, &body).0;
    let identity = json!({"cmd": "get_identity"});

    // No token, a wrong token, and the right token under another name
    // for this machine (what DNS rebinding looks like) are all refused.
    assert_eq!(
        ask(&format!("Host: 127.0.0.1:{port}\r\n"), identity.clone()),
        403
    );
    let wrong = "0".repeat(32);
    assert_eq!(
        ask(
            &format!("Host: 127.0.0.1:{port}\r\nX-Bridge-Token: {wrong}\r\n"),
            identity.clone()
        ),
        403
    );
    assert_eq!(
        ask(
            &format!("Host: evil.example:{port}\r\nX-Bridge-Token: {token}\r\n"),
            identity.clone()
        ),
        403
    );
    assert_eq!(
        http(
            port,
            "GET",
            "/events?after=0",
            &format!("Host: 127.0.0.1:{port}\r\n"),
            &Value::Null
        )
        .0,
        403
    );
    assert_eq!(
        ask(&format!("X-Bridge-Token: {token}\r\n"), identity.clone()),
        403
    );

    let (status, answer) = http(port, "POST", "/invoke", &good, &identity);
    assert_eq!(status, 200);
    assert_eq!(answer["ok"]["exists"], false);
    let play = json!({"cmd": "play", "args": {"releaseId": "aava-tidelines", "trackIndex": 0}});
    assert_eq!(
        http(port, "POST", "/invoke", &good, &play).1["ok"]["status"],
        "playing"
    );
    let missing = json!({"cmd": "play", "args": {"releaseId": "x", "trackIndex": 0}});
    assert_eq!(
        http(port, "POST", "/invoke", &good, &missing).1["error"]["kind"],
        "notFound"
    );
    http(port, "POST", "/advance", &good, &json!({"ms": 3000}));
    let answer = http(port, "GET", "/events?after=0", &good, &Value::Null).1;
    let events = answer["events"].as_array().unwrap();
    assert!(events
        .iter()
        .any(|e| e["type"] == "playback" && e["data"]["positionMs"] == 3000));
    let next = answer["next"].as_u64().unwrap();
    let answer = http(
        port,
        "GET",
        &format!("/events?after={next}"),
        &good,
        &Value::Null,
    )
    .1;
    assert_eq!(answer["events"].as_array().unwrap().len(), 0);
    assert_eq!(http(port, "GET", "/nothing", &good, &Value::Null).0, 404);
    child.kill().unwrap();
    child.wait().unwrap();
}
