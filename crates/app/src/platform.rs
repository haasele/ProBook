//! What differs between Linux, macOS and Windows, and between a package and the source folder.
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

fn from_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Where programs keep the person's data (`~/.local/share` on Linux).
pub fn data_dir() -> PathBuf {
    from_env("XDG_DATA_HOME")
        .or_else(|| from_env("LOCALAPPDATA"))
        .unwrap_or_else(|| home().join(".local/share"))
}

pub fn cache_dir() -> PathBuf {
    from_env("XDG_CACHE_HOME")
        .or_else(|| from_env("LOCALAPPDATA"))
        .unwrap_or_else(|| home().join(".cache"))
}

/// A command for the background: on Windows no console window pops up for it.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut c, CREATE_NO_WINDOW);
    }
    c
}

/// Opens a file, folder or page in the program the system has for it.
pub fn opener() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    }
}

/// `path` if it can be started; on Windows also with one of the usual endings.
pub fn executable(path: &Path) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .then(|| path.to_path_buf())
    }
    #[cfg(not(unix))]
    ["exe", "cmd", "bat"]
        .iter()
        .map(|ending| {
            let mut name = path.as_os_str().to_owned();
            name.push(".");
            name.push(ending);
            PathBuf::from(name)
        })
        .find(|p| p.is_file())
}

pub fn in_path(program: &str) -> Option<PathBuf> {
    // Relative PATH entries would run programs out of a repository.
    let path = std::env::var_os("PATH").unwrap_or_default();
    // Started from a menu, the app often doesn't get what the shell adds for bun and uv.
    let usual = [home().join(".bun/bin"), home().join(".local/bin")];
    std::env::split_paths(&path)
        .chain(usual)
        .chain(package().map(|p| p.programs))
        .filter(|d| d.is_absolute())
        .find_map(|d| executable(&d.join(program)))
}

/// The parts of an installed package.
struct Package {
    /// Folder with `probook` and `uv`.
    programs: PathBuf,
    backend: PathBuf,
}

fn package() -> Option<Package> {
    // A link such as /usr/bin/probook leads to the folder with everything else.
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .ok()?;
    package_in(exe.parent()?)
}

fn package_in(programs: &Path) -> Option<Package> {
    // In a macOS app only programs may lie next to the program.
    [
        programs.join("backend"),
        programs.join("../Resources/backend"),
    ]
    .into_iter()
    .find(|d| d.join("pyproject.toml").is_file())
    .map(|backend| Package {
        programs: programs.to_path_buf(),
        backend,
    })
}

/// The Python backend: from the environment variable, the package, then the source folder.
pub fn backend_dir() -> PathBuf {
    from_env("PROBOOK_BACKEND")
        .or_else(|| package().map(|p| p.backend))
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../backend")))
}

/// uv runs the backend. A package brings its own.
pub fn uv() -> OsString {
    std::env::var_os("PROBOOK_UV")
        .or_else(|| executable(&package()?.programs.join("uv")).map(Into::into))
        .unwrap_or_else(|| "uv".into())
}

/// Python packages of an installed ProBook. The package itself may be read-only, and on macOS
/// every new file in it would break the signature.
fn environment_dir() -> PathBuf {
    data_dir().join("probook/python")
}

/// Variables for starting the backend. `probook/__init__.py` removes them again, so that they
/// don't reach the person's own code.
pub fn backend_environment() -> Vec<(&'static str, OsString)> {
    let Some(package) = package() else {
        return Vec::new();
    };
    let mut out = vec![
        ("PROBOOK_PACKAGE", "1".into()),
        ("UV_PROJECT_ENVIRONMENT", environment_dir().into()),
        (
            "PYTHONPYCACHEPREFIX",
            cache_dir().join("probook/pycache").into(),
        ),
    ];
    // Last, so that the person's own uv wins when their code runs.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let all = std::env::split_paths(&path).chain([package.programs]);
    if let Ok(path) = std::env::join_paths(all) {
        out.push(("PATH", path));
    }
    out
}

/// The first start of a package downloads Python and its packages.
pub fn first_start() -> bool {
    package().is_some() && !environment_dir().is_dir()
}

/// How to start ProBook again, also after this process has ended.
pub fn program() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    // The program inside an AppImage is only there while it runs. The variables may also come
    // from another AppImage, such as the terminal.
    let image = from_env("APPDIR")
        .filter(|dir| exe.starts_with(dir))
        .and_then(|_| from_env("APPIMAGE"));
    Ok(image.unwrap_or(exe))
}

/// Like `program`, for a window. On Windows `probook.com` is the same program for the console.
pub fn window_program() -> std::io::Result<PathBuf> {
    let program = program()?;
    let window = program.with_extension("exe");
    Ok(
        if program.extension().is_some_and(|e| e == "com") && window.is_file() {
            window
        } else {
            program
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_parts_of_a_package() {
        let dir = std::env::temp_dir().join(format!("probook-package-{}", std::process::id()));
        let flat = dir.join("lib");
        let app = dir.join("ProBook.app/Contents");
        for backend in [flat.join("backend"), app.join("Resources/backend")] {
            std::fs::create_dir_all(&backend).unwrap();
            std::fs::write(backend.join("pyproject.toml"), "").unwrap();
        }
        std::fs::create_dir_all(app.join("MacOS")).unwrap();
        assert!(package_in(&flat).is_some());
        assert!(package_in(&app.join("MacOS")).is_some());
        assert!(package_in(&dir).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tests_run_from_the_source_folder() {
        assert!(backend_environment().is_empty() && !first_start());
        assert!(backend_dir().join("pyproject.toml").is_file());
    }

    #[test]
    fn finds_programs() {
        assert!(in_path("git").is_some_and(|p| p.is_absolute()));
        assert!(in_path("no-such-program").is_none());
    }
}
