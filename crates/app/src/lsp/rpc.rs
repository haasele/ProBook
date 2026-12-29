//! JSON-RPC over the pipes of a language server: framing, threads and process ownership.
use eframe::egui;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LOG_LINES: usize = 300;
/// A single message larger than this is a broken stream, not an answer.
const MAX_MESSAGE: usize = 256 * 1024 * 1024;

pub enum Incoming {
    Message(Value),
    /// The server closed its output (crashed or exited).
    Closed,
}

pub struct Conn {
    child: Option<Child>,
    out: Option<Sender<Value>>,
    pub incoming: Receiver<Incoming>,
    pub log: Arc<Mutex<VecDeque<String>>>,
}

/// Reads one `Content-Length` framed message. `None` at the end of the stream or when it is broken.
pub fn read_message(r: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            length = v.trim().parse::<usize>().ok();
        }
    }
    let n = length.filter(|n| *n <= MAX_MESSAGE)?;
    let mut body = vec![0; n];
    r.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

pub fn write_message(w: &mut impl Write, message: &Value) -> std::io::Result<()> {
    let body = message.to_string();
    write!(w, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    w.flush()
}

impl Conn {
    pub fn spawn(
        ctx: &egui::Context,
        program: &Path,
        args: &[String],
        root: &Path,
    ) -> std::io::Result<Conn> {
        let mut child = crate::platform::command(program)
            .args(args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let log = Arc::new(Mutex::new(VecDeque::new()));
        let (in_tx, incoming) = channel();
        let (out, out_rx) = channel::<Value>();
        // A server that is busy may not read its input for a while: writing must not block the window.
        if let Some(mut stdin) = child.stdin.take() {
            std::thread::spawn(move || {
                for m in out_rx {
                    if write_message(&mut stdin, &m).is_err() {
                        break;
                    }
                }
            });
        }
        if let Some(stdout) = child.stdout.take() {
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(stdout);
                while let Some(m) = read_message(&mut r) {
                    if in_tx.send(Incoming::Message(m)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                let _ = in_tx.send(Incoming::Closed);
                ctx.request_repaint();
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let log = log.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(stderr);
                let mut buf = Vec::new();
                while matches!(r.by_ref().take(8192).read_until(b'\n', &mut buf), Ok(n) if n > 0) {
                    push_log(&log, String::from_utf8_lossy(&buf).trim_end().to_string());
                    buf.clear();
                }
            });
        }
        Ok(Conn {
            child: Some(child),
            out: Some(out),
            incoming,
            log,
        })
    }

    pub fn send(&self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        if let Some(out) = &self.out {
            let _ = out.send(message);
        }
    }

    pub fn note(&self, line: String) {
        push_log(&self.log, line);
    }
}

fn push_log(log: &Mutex<VecDeque<String>>, line: String) {
    if let Ok(mut l) = log.lock() {
        if l.len() >= LOG_LINES {
            l.pop_front();
        }
        l.push_back(line);
    }
}

impl Drop for Conn {
    /// Asks the server to leave, then makes sure it did. Runs on its own thread; the window never waits.
    fn drop(&mut self) {
        self.send(json!({"id": 0, "method": "shutdown"}));
        self.send(json!({"method": "exit"}));
        self.out = None;
        let Some(mut child) = self.child.take() else {
            return;
        };
        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(3);
            while Instant::now() < until {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut buf = Vec::new();
        write_message(&mut buf, &json!({"a": "ü€😀"})).expect("write");
        write_message(&mut buf, &json!([1, 2])).expect("write");
        let mut r = BufReader::new(&buf[..]);
        assert_eq!(read_message(&mut r), Some(json!({"a": "ü€😀"})));
        assert_eq!(read_message(&mut r), Some(json!([1, 2])));
        assert_eq!(read_message(&mut r), None);
        // Other headers are skipped, a missing length ends the stream.
        let mut r = BufReader::new(&b"Content-Type: x\r\ncontent-length: 2\r\n\r\n{}"[..]);
        assert_eq!(read_message(&mut r), Some(json!({})));
    }
}
