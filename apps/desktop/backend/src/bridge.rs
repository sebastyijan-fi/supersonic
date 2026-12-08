//! The node over HTTP, on this machine only.
//!
//! For tests and for running the UI in a plain browser: neither has the
//! app's own channel to the node. **It must never ship.** A local HTTP
//! server is reachable from any web page the user visits, by DNS
//! rebinding if not directly. So:
//!
//! - it exists only with the `test-bridge` feature, which is off by
//!   default, is not a dependency of the app, and does not compile in a
//!   release build;
//! - it listens on 127.0.0.1 only, on a port the system picks;
//! - every request must carry a token made at random for this run
//!   (`X-Bridge-Token`), and a `Host` that is this address, which a
//!   rebound name is not.
//!
//! - `POST /invoke` with `{"cmd": …, "args": {…}}` answers `{"ok": …}` or
//!   `{"error": …}`.
//! - `GET /events?after=N` answers `{"next": M, "events": […]}`: what
//!   happened after event number N.
//! - `POST /advance` with `{"ms": …}` lets time pass. Used with a manual
//!   clock; otherwise time passes by itself.

#[cfg(not(debug_assertions))]
compile_error!("the test bridge must never be part of a release build");

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::contract::{Node, NodeEvent};
use crate::dispatch::dispatch;

/// Sent with every answer, and what CI looks for in a release build of
/// the app to prove the bridge is not in it.
pub const MARKER: &str = "supersonic-test-bridge-not-for-release";
/// The longest request body accepted.
const MAX_BODY: usize = 1 << 20;
/// How many past events are kept for late askers.
const KEPT_EVENTS: usize = 4096;

struct State {
    node: Box<dyn Node>,
    events: Vec<(u64, NodeEvent)>,
    next: u64,
}

impl State {
    fn collect(&mut self) {
        for event in self.node.take_events() {
            self.next += 1;
            self.events.push((self.next, event));
        }
        if self.events.len() > KEPT_EVENTS {
            let extra = self.events.len() - KEPT_EVENTS;
            self.events.drain(..extra);
        }
    }
}

/// A bridge that is listening.
pub struct Bridge {
    listener: TcpListener,
    state: Arc<Mutex<State>>,
    token: String,
}

impl Bridge {
    /// Listens on 127.0.0.1, on a port the system picks, with a token
    /// made at random.
    pub fn bind(node: Box<dyn Node>) -> std::io::Result<Bridge> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|error| std::io::Error::other(error.to_string()))?;
        Ok(Bridge {
            token: random.iter().map(|byte| format!("{byte:02x}")).collect(),
            listener: TcpListener::bind(("127.0.0.1", 0))?,
            state: Arc::new(Mutex::new(State {
                node,
                events: Vec::new(),
                next: 0,
            })),
        })
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.listener.local_addr().map_or(0, |addr| addr.port())
    }

    /// The token every request must carry.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Serves until the process ends. With `manual_clock`, time passes
    /// only through `/advance`.
    pub fn serve(self, manual_clock: bool) {
        if !manual_clock {
            let state = self.state.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(250));
                let mut state = state.lock().expect("bridge state");
                state.node.tick(250);
                state.collect();
            });
        }
        let port = self.port();
        let access = Arc::new(Access {
            token: self.token.clone(),
            hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
        });
        for stream in self.listener.incoming().flatten() {
            let state = self.state.clone();
            let access = access.clone();
            std::thread::spawn(move || {
                let _ = handle(stream, &state, &access);
            });
        }
    }
}

/// What a request must show to be let in.
struct Access {
    token: String,
    hosts: [String; 2],
}

/// Compares without stopping at the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0, |acc, (x, y)| acc | (x ^ y))
            == 0
}

fn handle(mut stream: TcpStream, state: &Mutex<State>, access: &Access) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut parts = request_line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut length = 0usize;
    let (mut token_ok, mut host_ok) = (false, false);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.parse().unwrap_or(usize::MAX);
            } else if name.eq_ignore_ascii_case("x-bridge-token") {
                token_ok = same(value, &access.token);
            } else if name.eq_ignore_ascii_case("host") {
                host_ok = access.hosts.iter().any(|host| host == value);
            }
        }
    }
    if length > MAX_BODY {
        return respond(&mut stream, 413, &json!({"error": "too large"}));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    // A browser asks first whether it may send the token header; that
    // question cannot carry the token and gets no data.
    if method == "OPTIONS" && host_ok {
        return respond(&mut stream, 200, &json!({}));
    }
    if !(token_ok && host_ok) {
        return respond(&mut stream, 403, &json!({"error": "forbidden"}));
    }

    let answer = match (method, path) {
        ("POST", "/invoke") => {
            let mut state = state.lock().expect("bridge state");
            let command = body.get("cmd").and_then(Value::as_str).unwrap_or("");
            let args = body.get("args").cloned().unwrap_or(Value::Null);
            let result = dispatch(state.node.as_mut(), command, &args);
            state.collect();
            match result {
                Ok(value) => json!({ "ok": value }),
                Err(error) => json!({ "error": error }),
            }
        }
        ("POST", "/advance") => {
            let mut state = state.lock().expect("bridge state");
            let mut left = body
                .get("ms")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(3_600_000);
            // In steps, as time passes when it passes by itself.
            while left > 0 {
                let step = left.min(250);
                state.node.tick(step);
                left -= step;
            }
            state.collect();
            json!({ "ok": null })
        }
        ("GET", "/events") => {
            let after = query
                .split('&')
                .find_map(|pair| pair.strip_prefix("after="))
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            let state = state.lock().expect("bridge state");
            let events: Vec<&NodeEvent> = state
                .events
                .iter()
                .filter(|(number, _)| *number > after)
                .map(|(_, event)| event)
                .collect();
            json!({ "next": state.next, "events": events })
        }
        _ => return respond(&mut stream, 404, &json!({"error": "no such path"})),
    };
    respond(&mut stream, 200, &answer)
}

fn respond(stream: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    let body = body.to_string();
    // Any origin may ask, because the dev server's page is one; what
    // lets a request in is the token, which only its starter knows.
    write!(
        stream,
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Server: {MARKER}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Headers: content-type, x-bridge-token\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}
