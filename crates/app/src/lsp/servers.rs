//! Which language server handles which file, how to start it and how to install it.
use crate::platform::{self, executable, in_path};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

// Cited in [[Development/Language servers]]
pub struct Server {
    pub id: &'static str,
    pub name: &'static str,
    pub languages: &'static str,
    /// File extension (or whole file name) and the protocol's language id.
    pub files: &'static [(&'static str, &'static str)],
    /// Program name; looked up in the private folder first, then in PATH.
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// The outermost folder with one of these files is the project (empty: the repository).
    pub markers: &'static [&'static str],
    /// Installs into the current folder. Empty: ProBook can't install it.
    pub install: &'static [&'static [&'static str]],
    /// Shown when it is missing and can't be installed, or needs something first.
    pub hint: &'static str,
}

/// A package from the npm registry, fetched by bun. Its install scripts never run.
macro_rules! bun {
    ($($p:literal),+) => { &[&["bun", "add", "--exact", "--ignore-scripts", $($p),+]] };
}

pub static SERVERS: &[Server] = &[
    Server {
        id: "basedpyright",
        name: "basedpyright",
        languages: "Python",
        files: &[("py", "python"), ("pyi", "python"), ("pyw", "python")],
        program: "basedpyright-langserver",
        args: &["--stdio"],
        markers: &[],
        // Not through bun: import suggestions hang there. This package brings its own runtime.
        install: &[&["uv", "tool", "install", "basedpyright==1.40.3"]],
        hint: "Needs uv",
    },
    Server {
        id: "ruff",
        name: "Ruff",
        languages: "Python (format, lint)",
        files: &[("py", "python"), ("pyi", "python"), ("pyw", "python")],
        program: "ruff",
        args: &["server"],
        markers: &[],
        install: &[&["uv", "tool", "install", "ruff==0.17.0"]],
        hint: "",
    },
    Server {
        id: "vtsls",
        name: "vtsls",
        languages: "TypeScript, JavaScript",
        files: &[
            ("ts", "typescript"),
            ("mts", "typescript"),
            ("cts", "typescript"),
            ("tsx", "typescriptreact"),
            ("js", "javascript"),
            ("mjs", "javascript"),
            ("cjs", "javascript"),
            ("jsx", "javascriptreact"),
        ],
        program: "vtsls",
        args: &["--stdio"],
        markers: &[],
        install: bun!("@vtsls/language-server@0.3.0"),
        hint: "Needs bun",
    },
    Server {
        id: "rust-analyzer",
        name: "rust-analyzer",
        languages: "Rust",
        files: &[("rs", "rust")],
        program: "rust-analyzer",
        args: &[],
        markers: &["Cargo.toml"],
        install: &[
            &[
                "curl",
                "-fL",
                "--create-dirs",
                "-o",
                "bin/rust-analyzer.gz",
                "https://github.com/rust-lang/rust-analyzer/releases/download/2026-12-21/rust-analyzer-x86_64-unknown-linux-gnu.gz",
            ],
            &["gunzip", "-f", "bin/rust-analyzer.gz"],
            &["chmod", "+x", "bin/rust-analyzer"],
        ],
        hint: "Run `rustup component add rust-src` once, or types from the standard library stay unknown",
    },
    Server {
        id: "gopls",
        name: "gopls",
        languages: "Go",
        files: &[("go", "go"), ("go.mod", "go.mod")],
        program: "gopls",
        args: &[],
        markers: &["go.work", "go.mod"],
        install: &[&["go", "install", "golang.org/x/tools/gopls@latest"]],
        hint: "Needs Go",
    },
    Server {
        id: "clangd",
        name: "clangd",
        languages: "C, C++",
        files: &[
            ("c", "c"),
            ("h", "c"),
            ("cpp", "cpp"),
            ("cc", "cpp"),
            ("cxx", "cpp"),
            ("hpp", "cpp"),
            ("hh", "cpp"),
            ("hxx", "cpp"),
            ("m", "objective-c"),
            ("mm", "objective-cpp"),
        ],
        program: "clangd",
        args: &["--background-index"],
        markers: &[],
        install: &[],
        hint: "Install clang with your package manager",
    },
    Server {
        id: "jdtls",
        name: "Eclipse JDT",
        languages: "Java",
        files: &[("java", "java")],
        program: "jdtls",
        args: &[],
        markers: &[
            "pom.xml",
            "settings.gradle",
            "settings.gradle.kts",
            "build.gradle",
            "build.gradle.kts",
        ],
        install: &[
            &[
                "curl",
                "-fL",
                "-o",
                "jdtls.tar.gz",
                "https://download.eclipse.org/jdtls/snapshots/jdt-language-server-latest.tar.gz",
            ],
            &["tar", "-xzf", "jdtls.tar.gz"],
        ],
        hint: "Needs Java 21 or newer to run",
    },
    Server {
        id: "csharp-ls",
        name: "csharp-ls",
        languages: "C#",
        files: &[("cs", "csharp")],
        program: "csharp-ls",
        args: &[],
        markers: &[],
        install: &[&[
            "dotnet",
            "tool",
            "install",
            "csharp-ls",
            "--tool-path",
            "bin",
        ]],
        hint: "Needs the .NET SDK",
    },
    Server {
        id: "intelephense",
        name: "Intelephense",
        languages: "PHP",
        files: &[("php", "php"), ("phtml", "php")],
        program: "intelephense",
        args: &["--stdio"],
        markers: &[],
        install: bun!("intelephense@1.18.5"),
        hint: "Needs bun",
    },
    Server {
        id: "bash",
        name: "bash-language-server",
        languages: "Shell",
        files: &[("sh", "shellscript"), ("bash", "shellscript")],
        program: "bash-language-server",
        args: &["start"],
        markers: &[],
        install: bun!("bash-language-server@5.8.1"),
        hint: "Needs bun",
    },
    Server {
        id: "json",
        name: "VS Code JSON",
        languages: "JSON",
        files: &[("json", "json"), ("jsonc", "jsonc")],
        program: "vscode-json-language-server",
        args: &["--stdio"],
        markers: &[],
        install: bun!("vscode-langservers-extracted@4.10.0"),
        hint: "Needs bun",
    },
    Server {
        id: "css",
        name: "VS Code CSS",
        languages: "CSS, SCSS, Less",
        files: &[("css", "css"), ("scss", "scss"), ("less", "less")],
        program: "vscode-css-language-server",
        args: &["--stdio"],
        markers: &[],
        install: bun!("vscode-langservers-extracted@4.10.0"),
        hint: "Needs bun",
    },
    Server {
        id: "html",
        name: "VS Code HTML",
        languages: "HTML",
        files: &[("html", "html"), ("htm", "html")],
        program: "vscode-html-language-server",
        args: &["--stdio"],
        markers: &[],
        install: bun!("vscode-langservers-extracted@4.10.0"),
        hint: "Needs bun",
    },
    Server {
        id: "yaml",
        name: "yaml-language-server",
        languages: "YAML",
        files: &[("yaml", "yaml"), ("yml", "yaml")],
        program: "yaml-language-server",
        args: &["--stdio"],
        markers: &[],
        install: bun!("yaml-language-server@2.0.0"),
        hint: "Needs bun",
    },
    Server {
        id: "docker",
        name: "docker-langserver",
        languages: "Dockerfile",
        files: &[("dockerfile", "dockerfile")],
        program: "docker-langserver",
        args: &["--stdio"],
        markers: &[],
        install: bun!("dockerfile-language-server-nodejs@0.15.0"),
        hint: "Needs bun",
    },
    Server {
        id: "lua",
        name: "LuaLS",
        languages: "Lua",
        files: &[("lua", "lua")],
        program: "lua-language-server",
        args: &[],
        markers: &[],
        install: &[
            &[
                "curl",
                "-fL",
                "-o",
                "lua.tar.gz",
                "https://github.com/LuaLS/lua-language-server/releases/download/3.19.4/lua-language-server-3.19.4-linux-x64.tar.gz",
            ],
            &["tar", "-xzf", "lua.tar.gz"],
        ],
        hint: "",
    },
    Server {
        id: "ruby-lsp",
        name: "Ruby LSP",
        languages: "Ruby",
        files: &[("rb", "ruby")],
        program: "ruby-lsp",
        args: &[],
        markers: &[],
        install: &[],
        hint: "Install it with `gem install ruby-lsp`",
    },
    Server {
        id: "kotlin-lsp",
        name: "Kotlin LSP",
        languages: "Kotlin",
        files: &[("kt", "kotlin"), ("kts", "kotlin")],
        program: "kotlin-lsp",
        args: &["--stdio"],
        markers: &[],
        install: &[],
        hint: "Install Kotlin's `kotlin-lsp`",
    },
    Server {
        id: "sourcekit",
        name: "SourceKit-LSP",
        languages: "Swift",
        files: &[("swift", "swift")],
        program: "sourcekit-lsp",
        args: &[],
        markers: &["Package.swift"],
        install: &[],
        hint: "Comes with the Swift toolchain",
    },
    Server {
        id: "dart",
        name: "Dart",
        languages: "Dart",
        files: &[("dart", "dart")],
        program: "dart",
        args: &["language-server"],
        markers: &["pubspec.yaml"],
        install: &[],
        hint: "Comes with the Dart SDK",
    },
    Server {
        id: "zls",
        name: "zls",
        languages: "Zig",
        files: &[("zig", "zig")],
        program: "zls",
        args: &[],
        markers: &["build.zig"],
        install: &[],
        hint: "Install the zls that matches your Zig version",
    },
];

/// Installed without asking, so Python, JavaScript and TypeScript work from the start.
// Cited in [[Development/Language servers]]
pub const PREINSTALLED: &[&str] = &["basedpyright", "ruff", "vtsls"];

pub fn by_id(id: &str) -> Option<&'static Server> {
    SERVERS.iter().find(|s| s.id == id)
}

/// Servers and language id for a file; the first server is the main one.
pub fn for_file(path: &str) -> Vec<(&'static Server, &'static str)> {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    SERVERS
        .iter()
        .filter_map(|s| {
            s.files
                .iter()
                .find(|(k, _)| *k == ext || (*k == name && (k.contains(".") || *k == "dockerfile")))
                .map(|(_, lang)| (s, *lang))
        })
        .collect()
}

pub fn data_dir() -> PathBuf {
    platform::data_dir().join("probook/servers")
}

/// Folder of an installation. Servers from the same package share one.
pub fn folder(s: &Server) -> PathBuf {
    data_dir().join(match s.id {
        "json" | "css" | "html" => "vscode",
        id => id,
    })
}

pub fn find(s: &Server) -> Option<PathBuf> {
    let dir = folder(s);
    let bun = s
        .install
        .iter()
        .any(|step| step[0] == "bun")
        .then(|| dir.join("node_modules/.bin").join(s.program));
    [Some(dir.join("bin").join(s.program)), bun]
        .into_iter()
        .flatten()
        .find_map(|p| executable(&p))
        .or_else(|| in_path(s.program))
}

/// Program and leading arguments. Packages ProBook fetched run on bun, so Node.js isn't needed.
pub fn command(program: PathBuf) -> (PathBuf, Vec<String>) {
    // On Windows bun installs programs, not scripts.
    let script = !cfg!(windows)
        && program.starts_with(data_dir())
        && program
            .parent()
            .is_some_and(|d| d.ends_with("node_modules/.bin"));
    match in_path("bun").filter(|_| script) {
        Some(bun) => {
            let file = program.canonicalize().unwrap_or(program);
            (
                bun,
                vec!["--bun".into(), file.to_string_lossy().into_owned()],
            )
        }
        None => (program, vec![]),
    }
}

/// The first tool of the installation that is missing on this computer.
pub fn missing_tool(s: &Server) -> Option<&'static str> {
    s.install
        .iter()
        .map(|step| step[0])
        .find(|t| in_path(t).is_none())
}

/// Runs the installation; blocking, call it on a thread.
pub fn install(s: &Server) -> Result<(), String> {
    let dir = folder(s);
    std::fs::create_dir_all(dir.join("bin")).map_err(|e| e.to_string())?;
    // Without its own manifest bun would add the package to a project further up.
    let manifest = dir.join("package.json");
    if s.install.iter().any(|step| step[0] == "bun") && !manifest.exists() {
        std::fs::write(&manifest, "{\"private\": true}\n").map_err(|e| e.to_string())?;
    }
    for step in s.install {
        let tool = in_path(step[0]).ok_or_else(|| format!("{} is not installed", step[0]))?;
        let out = platform::command(tool)
            .args(&step[1..])
            .current_dir(&dir)
            .env("GOBIN", dir.join("bin"))
            .env("UV_TOOL_DIR", dir.join("tool"))
            .env("UV_TOOL_BIN_DIR", dir.join("bin"))
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("{}: {e}", step[0]))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let tail: Vec<&str> = err
                .lines()
                .rev()
                .filter(|l| !l.trim().is_empty())
                .take(3)
                .collect();
            return Err(format!(
                "{} failed: {}",
                step[0],
                tail.into_iter().rev().collect::<Vec<_>>().join(" ")
            ));
        }
    }
    if find(s).is_none() {
        return Err(format!("{} was not found after installing", s.program));
    }
    Ok(())
}

/// The project a file belongs to: the outermost folder (inside the repository) with a marker file.
pub fn root(s: &Server, repo: &Path, file: &Path) -> PathBuf {
    for marker in s.markers {
        let found = file
            .ancestors()
            .skip(1)
            .take_while(|d| d.starts_with(repo))
            .filter(|d| d.join(marker).is_file())
            .last();
        if let Some(d) = found {
            return d.to_path_buf();
        }
    }
    repo.to_path_buf()
}

/// Settings a server may ask for with `workspace/configuration`.
pub fn settings(s: &Server, root: &Path) -> Value {
    match s.id {
        "basedpyright" => {
            let python = [".venv/bin/python", "venv/bin/python"]
                .iter()
                .map(|p| root.join(p))
                .find(|p| p.exists());
            let analysis = json!({"typeCheckingMode": "standard", "autoImportCompletions": true, "diagnosticMode": "openFilesOnly", "autoSearchPaths": true, "useLibraryCodeForTypes": true});
            let mut py = json!({"analysis": analysis});
            if let Some(p) = python {
                py["pythonPath"] = json!(p.to_string_lossy());
            }
            json!({"basedpyright": {"analysis": analysis}, "python": py})
        }
        "vtsls" => json!({
            "typescript": {"updateImportsOnFileMove": {"enabled": "always"}, "suggest": {"completeFunctionCalls": false}},
            "javascript": {"updateImportsOnFileMove": {"enabled": "always"}},
            "vtsls": {"autoUseWorkspaceTsdk": false},
        }),
        "json" => json!({"json": {"validate": {"enable": true}, "format": {"enable": true}}}),
        "css" => {
            json!({"css": {"validate": true}, "scss": {"validate": true}, "less": {"validate": true}})
        }
        "yaml" => {
            json!({"yaml": {"validate": true, "completion": true, "hover": true, "format": {"enable": true}}})
        }
        _ => json!({}),
    }
}

/// Settings sent with `initialize`.
pub fn init_options(s: &Server) -> Value {
    match s.id {
        "json" | "css" | "html" => json!({"provideFormatter": true}),
        // The editor reports file changes itself (see `watch`).
        "rust-analyzer" => json!({"files": {"watcher": "client"}}),
        _ => Value::Null,
    }
}

/// `a.b.c` inside the settings; `null` when unknown.
pub fn section(settings: &Value, name: &str) -> Value {
    if name.is_empty() {
        return settings.clone();
    }
    name.split('.')
        .try_fold(settings, |v, k| v.get(k))
        .cloned()
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_find_their_servers() {
        let ids = |p: &str| {
            for_file(p)
                .iter()
                .map(|(s, l)| format!("{}:{l}", s.id))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("src/a.py"), ["basedpyright:python", "ruff:python"]);
        assert_eq!(ids("x/App.tsx"), ["vtsls:typescriptreact"]);
        assert_eq!(ids("Dockerfile"), ["docker:dockerfile"]);
        assert_eq!(ids("notes.txt"), Vec::<String>::new());
        assert_eq!(ids("py"), Vec::<String>::new());
    }

    #[test]
    fn settings_are_looked_up_by_path() {
        let v = json!({"a": {"b": 1}});
        assert_eq!(section(&v, "a.b"), json!(1));
        assert_eq!(section(&v, "a.x"), Value::Null);
        assert_eq!(section(&v, ""), v);
    }
}
