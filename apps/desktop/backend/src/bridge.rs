//! The node over HTTP, on this machine only.
//!
//! For tests and for running the UI in a plain browser: neither has the
//! app's own channel to the node. It listens on 127.0.0.1 and nowhere
//! else, has no authentication, and is never started by the app itself.
//!
//! - `POST /invoke` with `{"cmd": …, "args": {…}}` answers `{"ok": …}` or
//!   `{"error": …}`.
//! - `GET /events?after=N` answers `{"next": M, "events": […]}`: what
//!   happened after event number N.
//! - `POST /advance` with `{"ms": …}` lets time pass. Used with a manual
//!   clock; otherwise time passes by itself.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::contract::{Node, NodeEvent};
use crate::dispatch::dispatch;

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
}

impl Bridge {
    /// Listens on 127.0.0.1, on `port` or on any free port if it is 0.
    pub fn bind(node: Box<dyn Node>, port: u16) -> std::io::Result<Bridge> {
        Ok(Bridge {
            listener: TcpListener::bind(("127.0.0.1", port))?,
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
        for stream in self.listener.incoming().flatten() {
            let state = self.state.clone();
            std::thread::spawn(move || {
                let _ = handle(stream, &state);
            });
        }
    }
}

fn handle(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut parts = request_line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(usize::MAX);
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

    let answer = match (method, path) {
        ("OPTIONS", _) => json!({}),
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
    // Any page may ask: the bridge only ever runs next to a mock, on the
    // developer's machine.
    write!(
        stream,
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: content-type\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}
