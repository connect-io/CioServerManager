//! Couche d'abstraction système : processus, signaux d'arrêt, chemins,
//! services système (Homebrew / launchd / services Windows) et applications .app.

use crate::config::{SystemManager, SystemServiceBinding};
use crate::error::{AppError, AppResult};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

/// Crée une commande native (arguments séparés, jamais de shell) sans fenêtre console sous Windows.
pub fn native_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Exécute une commande courte avec un délai maximal et capture sa sortie.
pub fn run_with_timeout(mut cmd: Command, timeout: Duration) -> AppResult<Output> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| AppError::Process(format!("impossible d'exécuter la commande : {e}")))?;
    let start = std::time::Instant::now();
    // Les sorties sont lues dans des threads pour éviter tout blocage sur un tampon plein.
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let t_out = std::thread::spawn(move || {
        let mut v = vec![];
        if let Some(o) = out.as_mut() {
            let _ = std::io::Read::read_to_end(o, &mut v);
        }
        v
    });
    let t_err = std::thread::spawn(move || {
        let mut v = vec![];
        if let Some(e) = err.as_mut() {
            let _ = std::io::Read::read_to_end(e, &mut v);
        }
        v
    });
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Output { status, stdout: t_out.join().unwrap_or_default(), stderr: t_err.join().unwrap_or_default() });
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Timeout("la commande ne s'est pas terminée à temps".into()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Combine stdout et stderr d'une sortie en texte.
pub fn output_text(o: &Output) -> String {
    let mut s = String::from_utf8_lossy(&o.stdout).to_string();
    let e = String::from_utf8_lossy(&o.stderr);
    if !e.trim().is_empty() {
        if !s.is_empty() && !s.ends_with('\n') {
            s.push('\n');
        }
        s.push_str(&e);
    }
    s.trim().to_string()
}

/// Recherche un exécutable dans le PATH (avec les extensions Windows).
pub fn which(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    #[allow(unused_mut)]
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path_var).collect();
    // Emplacements courants absents du PATH d'une application graphique.
    #[cfg(target_os = "macos")]
    {
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".volta/bin"));
        }
    }
    for dir in dirs {
        for candidate in executable_candidates(name) {
            let p = dir.join(&candidate);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(windows)]
fn executable_candidates(name: &str) -> Vec<String> {
    if Path::new(name).extension().is_some() {
        return vec![name.to_string()];
    }
    vec![format!("{name}.exe"), format!("{name}.cmd"), format!("{name}.bat"), name.to_string()]
}

#[cfg(not(windows))]
fn executable_candidates(name: &str) -> Vec<String> {
    vec![name.to_string()]
}

/// Normalise un chemin pour comparaison (canonique si possible, casse ignorée sous Windows/macOS).
pub fn path_key(p: &Path) -> String {
    let c = dunce_canonical(p);
    let s = c.to_string_lossy().to_string();
    if cfg!(any(windows, target_os = "macos")) {
        s.to_lowercase()
    } else {
        s
    }
}

/// Canonicalise sans le préfixe `\\?\` de Windows.
pub fn dunce_canonical(p: &Path) -> PathBuf {
    match std::fs::canonicalize(p) {
        Ok(c) => {
            let s = c.to_string_lossy();
            if let Some(stripped) = s.strip_prefix(r"\\?\") {
                if !stripped.starts_with("UNC") {
                    return PathBuf::from(stripped);
                }
            }
            c
        }
        Err(_) => p.to_path_buf(),
    }
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// Indique si `needle` (chemin) apparaît dans la ligne de commande, quelle que soit la casse/séparateur.
pub fn cmdline_contains_path(cmd: &[String], needle: &Path) -> bool {
    let target = normalize_sep(&path_key(needle));
    let raw = normalize_sep(&needle.to_string_lossy().to_lowercase());
    // Certains serveurs (nginx) réécrivent leur titre : « nginx: master process … -c /chemin ».
    let joined = normalize_sep(&cmd.join(" ").to_lowercase());
    if raw.len() > 3 && (contains_bounded(&joined, &raw) || contains_bounded(&joined, &target)) {
        return true;
    }
    cmd.iter().any(|a| {
        let a = normalize_sep(&a.to_lowercase());
        let a = a.trim_matches('"');
        if a.is_empty() {
            return false;
        }
        let canon = normalize_sep(&path_key(Path::new(a)));
        canon == target || a == raw || a.ends_with(&raw) || canon.ends_with(&target)
    })
}

/// Recherche `needle` suivie d'une fin de chaîne, d'un espace, d'un guillemet ou d'un séparateur
/// (évite qu'un chemin « /a/b » corresponde à « /a/bc »).
fn contains_bounded(hay: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(i) = hay[start..].find(needle) {
        let end = start + i + needle.len();
        match hay[end..].chars().next() {
            None | Some(' ') | Some('"') | Some('\'') | Some('/') => return true,
            _ => {}
        }
        start = start + i + 1;
        while !hay.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

fn normalize_sep(s: &str) -> String {
    s.replace('\\', "/").trim_end_matches('/').to_string()
}

/// Ouvre un fichier ou dossier avec l'application par défaut du système.
pub fn open_path(path: &Path) -> AppResult<()> {
    if !path.exists() {
        return Err(AppError::Invalid(format!("chemin introuvable : {}", path.display())));
    }
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = native_command("open");
        c.arg(path);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = native_command("explorer.exe");
        c.arg(path);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = native_command("xdg-open");
        c.arg(path);
        c
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn()?;
    Ok(())
}

/// Ouvre un fichier dans un éditeur précis (ou l'éditeur de texte par défaut).
pub fn open_in_editor(path: &Path, editor: &str) -> AppResult<()> {
    if !path.is_file() {
        return Err(AppError::Invalid(format!("fichier introuvable : {}", path.display())));
    }
    let editor = editor.trim();
    let mut cmd = if editor.is_empty() {
        #[cfg(target_os = "macos")]
        {
            let mut c = native_command("open");
            c.arg("-t").arg(path);
            c
        }
        #[cfg(windows)]
        {
            let mut c = native_command("notepad.exe");
            c.arg(path);
            c
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let mut c = native_command("xdg-open");
            c.arg(path);
            c
        }
    } else {
        let ed = Path::new(editor);
        #[cfg(target_os = "macos")]
        if editor.ends_with(".app") {
            let mut c = native_command("open");
            c.arg("-a").arg(ed).arg(path);
            c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            c.spawn()?;
            return Ok(());
        }
        if !ed.is_file() {
            return Err(AppError::Invalid(format!("éditeur introuvable : {editor}")));
        }
        let mut c = native_command(ed);
        c.arg(path);
        c
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Services gérés par le système (Homebrew / launchd / services Windows)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemAction {
    Start,
    Stop,
    Restart,
}

/// Valide un nom de service système (aucun caractère interprétable).
pub fn validate_service_name(name: &str) -> AppResult<()> {
    let ok = !name.is_empty()
        && name.len() <= 200
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '@' | ' '));
    if ok {
        Ok(())
    } else {
        Err(AppError::Invalid(format!("nom de service système invalide : « {name} »")))
    }
}

pub fn system_service_control(b: &SystemServiceBinding, action: SystemAction) -> AppResult<String> {
    validate_service_name(&b.name)?;
    let timeout = Duration::from_secs(90);
    match b.manager {
        SystemManager::Homebrew => {
            let brew = which("brew").ok_or_else(|| AppError::Invalid("Homebrew introuvable".into()))?;
            let verb = match action {
                SystemAction::Start => "start",
                SystemAction::Stop => "stop",
                SystemAction::Restart => "restart",
            };
            let mut c = native_command(brew);
            c.args(["services", verb, &b.name]);
            let o = run_with_timeout(c, timeout)?;
            if o.status.success() {
                Ok(output_text(&o))
            } else {
                Err(AppError::Process(output_text(&o)))
            }
        }
        SystemManager::Launchd => launchd_control(&b.name, action),
        SystemManager::WindowsService => windows_service_control(&b.name, action),
    }
}

#[cfg(not(target_os = "macos"))]
fn launchd_control(_label: &str, _a: SystemAction) -> AppResult<String> {
    Err(AppError::Invalid("launchd n'est disponible que sous macOS".into()))
}

#[cfg(not(windows))]
pub fn list_4d_services() -> Vec<(String, String)> {
    vec![]
}

#[cfg(not(windows))]
fn windows_service_control(_name: &str, _a: SystemAction) -> AppResult<String> {
    Err(AppError::Invalid("les services Windows ne sont disponibles que sous Windows".into()))
}

/// Résout l'exécutable réel : `X.app` → `X.app/Contents/MacOS/<CFBundleExecutable>` sous macOS.
pub fn resolve_executable(path: &Path) -> AppResult<PathBuf> {
    #[cfg(target_os = "macos")]
    if path.extension().map(|e| e.eq_ignore_ascii_case("app")).unwrap_or(false) || path.is_dir() {
        return macos::bundle_executable(path);
    }
    if path.is_file() {
        Ok(path.to_path_buf())
    } else {
        Err(AppError::Invalid(format!("exécutable introuvable : {}", path.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_name_validation() {
        assert!(validate_service_name("nginx").is_ok());
        assert!(validate_service_name("postgresql@16").is_ok());
        assert!(validate_service_name("homebrew.mxcl.nginx").is_ok());
        assert!(validate_service_name("nginx; rm -rf /").is_err());
        assert!(validate_service_name("").is_err());
    }

    #[test]
    fn cmdline_path_matching_handles_spaces_and_accents() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("Données été").join("Base 1.4DProject");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "{}").unwrap();
        let args = vec!["4D Server".to_string(), "--project".into(), p.to_string_lossy().to_string()];
        assert!(cmdline_contains_path(&args, &p));
        let other = dir.path().join("Autre.4DProject");
        assert!(!cmdline_contains_path(&args, &other));
    }

    #[test]
    fn run_with_timeout_captures_output() {
        #[cfg(unix)]
        let c = {
            let mut c = native_command("echo");
            c.arg("bonjour é");
            c
        };
        #[cfg(windows)]
        let c = {
            let mut c = native_command("cmd");
            c.args(["/C", "echo", "bonjour"]);
            c
        };
        let o = run_with_timeout(c, Duration::from_secs(5)).unwrap();
        assert!(output_text(&o).contains("bonjour"));
    }
}
