//! What the command line asks for: a window, or a command the backend handles (`probook cli`, `search`, `mcp`, …).
use crate::platform;
use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// Commands of `probook/cli.py`. They win over a folder of the same name; `./notes` means the folder.
pub const COMMANDS: &[&str] = &[
    "agents", "append", "check", "cite", "cli", "create", "delete", "edit", "help", "init", "mcp",
    "notes", "read", "refs", "rename", "review", "search", "status", "symbols", "tui", "write",
];

pub enum Start {
    /// `doc` is a note, `file:repo:path` or `page:…`.
    Window {
        vault: Option<String>,
        doc: String,
    },
    Done(ExitCode),
}

fn is_folder(arg: &OsString) -> bool {
    !arg.to_str()
        .is_some_and(|a| COMMANDS.contains(&a) || a.starts_with('-'))
        && Path::new(arg).is_dir()
}

pub fn parse(mut args: Vec<OsString>) -> Start {
    // Stay attached to the terminal until the window closes.
    let wait = args.first().is_some_and(|a| a == "--wait");
    if wait {
        args.remove(0);
    }
    let vault = match args.first() {
        None => None,
        Some(first) if is_folder(first) => Some(full_path(Path::new(first))),
        Some(_) => return Start::Done(backend(&args)),
    };
    let doc = args
        .get(1)
        .map_or("Start".into(), |d| d.to_string_lossy().into_owned());
    if let Some(folder) = &vault {
        let (root, _) = crate::config::locate(&folder.to_string_lossy());
        if !crate::config::is_notebook(&root) {
            announce_first_start();
            // A new notebook goes to `.probook`, so the folder itself stays tidy.
            let made = Command::new(platform::uv())
                .args(python_args())
                .args(["probook.cli", "init"])
                .arg(folder)
                .envs(environment())
                .current_dir(platform::backend_dir())
                .status();
            match made {
                Ok(s) if s.success() => {}
                Ok(s) => return Start::Done(ExitCode::from(s.code().unwrap_or(1) as u8)),
                Err(e) => return Start::Done(no_uv(&e)),
            }
        }
    }
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if cfg!(all(unix, not(target_os = "macos")))
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
        && std::env::var_os("DISPLAY").is_none()
    {
        eprintln!("probook: there is no display here. `probook cli` works in the terminal.");
        return Start::Done(ExitCode::FAILURE);
    }
    if terminal && !wait {
        return Start::Done(detach(&vault, args.get(1)));
    }
    Start::Window {
        vault: vault.map(|v| v.to_string_lossy().into_owned()),
        doc,
    }
}

fn full_path(p: &Path) -> PathBuf {
    let full = std::path::absolute(p).unwrap_or_else(|_| p.into());
    // `absolute` keeps "..", which would make a second name for the same notebook.
    if full
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        full.canonicalize().unwrap_or(full)
    } else {
        full
    }
}

/// Starts the window on its own and gives the terminal back.
fn detach(vault: &Option<PathBuf>, doc: Option<&OsString>) -> ExitCode {
    let Ok(exe) = platform::window_program() else {
        return ExitCode::FAILURE;
    };
    let mut c = Command::new(exe);
    c.arg("--wait")
        .args(vault)
        .args(doc)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    match c.spawn() {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("probook: the window could not be started: {e}");
            ExitCode::FAILURE
        }
    }
}

fn announce_first_start() {
    if platform::first_start() {
        eprintln!("probook: setting up Python for the first start, this takes a moment …");
    }
}

fn python_args() -> [&'static str; 6] {
    ["run", "--frozen", "--no-dev", "--quiet", "python", "-m"]
}

/// Python starts in the backend's folder, never in the caller's: a `json.py` lying there must not be imported.
fn environment() -> Vec<(&'static str, OsString)> {
    let mut out = platform::backend_environment();
    if let Ok(d) = std::env::current_dir() {
        out.push(("PROBOOK_CWD", d.into()));
    }
    if let Ok(e) = platform::program() {
        out.push(("PROBOOK_EXE", e.into()));
    }
    out
}

fn no_uv(e: &std::io::Error) -> ExitCode {
    eprintln!("probook: uv could not be started ({e}). Install it from https://docs.astral.sh/uv/");
    ExitCode::from(127)
}

// Cited in [[Development/Architecture]]
fn backend(args: &[OsString]) -> ExitCode {
    announce_first_start();
    let mut c = Command::new(platform::uv());
    c.args(python_args())
        .arg("probook.cli")
        .args(args)
        .envs(environment())
        .current_dir(platform::backend_dir());
    // Replacing this process passes on signals, the terminal and the exit status unchanged.
    #[cfg(unix)]
    return no_uv(&std::os::unix::process::CommandExt::exec(&mut c));
    #[cfg(not(unix))]
    match c.status() {
        Ok(s) => ExitCode::from(s.code().unwrap_or(1) as u8),
        Err(e) => no_uv(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_match_the_backend() {
        let py = std::fs::read_to_string(platform::backend_dir().join("probook/cli.py"))
            .expect("cli.py");
        for c in COMMANDS.iter().filter(|c| **c != "help") {
            assert!(py.contains(&format!("\"{c}\"")), "{c} is missing in cli.py");
        }
    }

    #[test]
    fn commands_win_over_folders() {
        assert!(is_folder(&".".into()) && is_folder(&"src".into()));
        assert!(
            !is_folder(&"notes".into())
                && !is_folder(&"--json".into())
                && !is_folder(&"no-such-folder".into())
        );
    }
}
