//! Détection des installations courantes (suggestions pour les formulaires).

use crate::platform;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub label: String,
    pub path: String,
}

fn push(v: &mut Vec<Suggestion>, label: &str, p: PathBuf) {
    if p.exists() && !v.iter().any(|s| s.path == p.to_string_lossy()) {
        v.push(Suggestion { label: label.into(), path: p.to_string_lossy().to_string() });
    }
}

fn glob_dir(dir: &Path, pred: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.file_name().map(|n| pred(&n.to_string_lossy())).unwrap_or(false)).collect();
    v.sort();
    v
}

pub fn suggestions(kind: &str) -> Vec<Suggestion> {
    let mut v = vec![];
    match kind {
        "fourd" => {
            #[cfg(target_os = "macos")]
            {
                // /Applications/4D.app, /Applications/4D Server.app, /Applications/4D 21.2/{4D,4D Server}.app
                let label = |app: &Path| {
                    let n = app.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                    match n.as_str() {
                        "4d server.app" => Some("4D Server"),
                        "4d.app" => Some("4D monoposte"),
                        _ => None,
                    }
                };
                for p in glob_dir(Path::new("/Applications"), |n| n.to_lowercase().starts_with("4d")) {
                    if let Some(l) = label(&p) {
                        push(&mut v, l, p.clone());
                    } else if p.is_dir() && p.extension().is_none() {
                        for app in glob_dir(&p, |n| n.ends_with(".app")) {
                            if let Some(l) = label(&app) {
                                push(&mut v, l, app);
                            }
                        }
                    }
                }
            }
            #[cfg(windows)]
            {
                for base in [r"C:\Program Files\4D", r"C:\Program Files (x86)\4D"] {
                    for d in glob_dir(Path::new(base), |_| true) {
                        push(&mut v, "4D Server", d.join("4D Server.exe"));
                        push(&mut v, "4D monoposte", d.join("4D.exe"));
                        for sub in glob_dir(&d, |_| true) {
                            push(&mut v, "4D Server", sub.join("4D Server.exe"));
                            push(&mut v, "4D monoposte", sub.join("4D.exe"));
                        }
                    }
                }
            }
        }
        "nginx" => {
            if let Some(p) = platform::which("nginx") {
                push(&mut v, "PATH", p);
            }
            for p in ["/opt/homebrew/bin/nginx", "/usr/local/bin/nginx", "/usr/local/nginx/sbin/nginx", r"C:\nginx\nginx.exe"] {
                push(
                    &mut v,
                    if p.contains("homebrew") || p.starts_with("/usr/local/bin") { "Homebrew" } else { "Installation manuelle" },
                    PathBuf::from(p),
                );
            }
            #[cfg(windows)]
            for d in glob_dir(Path::new(r"C:\"), |n| n.to_lowercase().starts_with("nginx")) {
                push(&mut v, "Installation manuelle", d.join("nginx.exe"));
            }
        }
        "node" => {
            if let Some(p) = platform::which("node") {
                push(&mut v, "PATH", p);
            }
            for p in ["/opt/homebrew/bin/node", "/usr/local/bin/node", r"C:\Program Files\nodejs\node.exe"] {
                push(&mut v, "Installation", PathBuf::from(p));
            }
            if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
                let nvm = PathBuf::from(&home).join(".nvm/versions/node");
                for d in glob_dir(&nvm, |_| true).into_iter().rev() {
                    let label = format!("nvm {}", d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                    push(&mut v, &label, d.join("bin/node"));
                }
                let volta = PathBuf::from(&home).join(".volta/bin/node");
                push(&mut v, "Volta", volta);
            }
            if let Some(nvm_home) = std::env::var_os("NVM_HOME") {
                for d in glob_dir(Path::new(&nvm_home), |n| n.starts_with('v')).into_iter().rev() {
                    push(&mut v, "nvm-windows", d.join("node.exe"));
                }
            }
        }
        "postgres" => {
            if let Some(p) = platform::which("pg_ctl") {
                push(&mut v, "PATH", p);
            }
            for base in ["/opt/homebrew/opt", "/usr/local/opt"] {
                for d in glob_dir(Path::new(base), |n| n.starts_with("postgresql")) {
                    push(&mut v, "Homebrew", d.join("bin/pg_ctl"));
                }
            }
            for d in glob_dir(Path::new("/Applications/Postgres.app/Contents/Versions"), |_| true) {
                push(&mut v, "Postgres.app", d.join("bin/pg_ctl"));
            }
            for d in glob_dir(Path::new("/Library/PostgreSQL"), |_| true) {
                push(&mut v, "EDB", d.join("bin/pg_ctl"));
            }
            for d in glob_dir(Path::new(r"C:\Program Files\PostgreSQL"), |_| true) {
                push(&mut v, "EDB", d.join(r"bin\pg_ctl.exe"));
            }
        }
        _ => {}
    }
    v
}
