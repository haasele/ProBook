//! Connection to the Python backend: JSON lines over pipes.
use crate::platform;
use anyhow::{Context as _, Result};
use eframe::egui;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

pub struct Backend {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    replies: Receiver<Value>,
    next: u64,
}

impl Backend {
    pub fn start(ctx: egui::Context) -> Result<Backend> {
        let dir = platform::backend_dir();
        // uv sets up the environment and Python by itself on the first start.
        let mut child = platform::command(platform::uv())
            .args([
                "run", "--frozen", "--no-dev", "python", "-u", "-m", "probook",
            ])
            .envs(platform::backend_environment())
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| {
                format!(
                    "uv was not found or {} is missing (https://docs.astral.sh/uv/)",
                    dir.display()
                )
            })?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().context("stdout")?;
        let (tx, replies) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                match serde_json::from_str(&line) {
                    Ok(v) => {
                        if tx.send(v).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                    Err(e) => eprintln!("probook: unreadable line from the backend: {e}"),
                }
            }
            let _ = tx.send(json!({"id": 0, "error": "Backend stopped"}));
            ctx.request_repaint();
        });
        Ok(Backend {
            child: Some(child),
            stdin,
            replies,
            next: 0,
        })
    }

    /// Placeholder when the process could not be spawned: reports "stopped" once.
    pub fn dead() -> Backend {
        let (tx, replies) = channel();
        let _ = tx.send(json!({"id": 0, "error": "Backend stopped"}));
        Backend {
            child: None,
            stdin: None,
            replies,
            next: 0,
        }
    }

    // Cited in [[Development/Protocol]]
    pub fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        if let Some(stdin) = &mut self.stdin {
            let msg = json!({"id": self.next, "method": method, "params": params});
            // A write error shows through the end of stdout.
            let _ = writeln!(stdin, "{msg}");
        }
        self.next
    }

    pub fn try_recv(&mut self) -> Option<Value> {
        self.replies.try_recv().ok()
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.send("run.reset", json!({}));
        // EOF: the backend finishes pending writes and ends.
        self.stdin = None;
        // Whatever takes longer (a push) finishes on its own; the window doesn't wait for it.
        let until = Instant::now() + Duration::from_secs(3);
        while let Some(child) = &mut self.child
            && Instant::now() < until
            && matches!(child.try_wait(), Ok(None))
        {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
