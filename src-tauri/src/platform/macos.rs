//! Spécificités macOS : bundles .app, Apple Events « Quitter », launchd, lsof.

use super::{native_command, output_text, run_with_timeout, SystemAction};
use crate::error::{AppError, AppResult};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn info_plist(bundle: &Path) -> AppResult<plist::Dictionary> {
    let p = bundle.join("Contents").join("Info.plist");
    let v = plist::Value::from_file(&p).map_err(|e| AppError::Invalid(format!("Info.plist illisible ({}) : {e}", p.display())))?;
    v.into_dictionary().ok_or_else(|| AppError::Invalid("Info.plist invalide".into()))
}

/// `X.app` → `X.app/Contents/MacOS/<CFBundleExecutable>`.
pub fn bundle_executable(bundle: &Path) -> AppResult<PathBuf> {
    let dict = info_plist(bundle)?;
    let exe =
        dict.get("CFBundleExecutable").and_then(|v| v.as_string()).ok_or_else(|| AppError::Invalid("CFBundleExecutable absent".into()))?;
    let p = bundle.join("Contents").join("MacOS").join(exe);
    if p.is_file() {
        Ok(p)
    } else {
        Err(AppError::Invalid(format!("exécutable introuvable : {}", p.display())))
    }
}

/// Retourne le bundle .app contenant un exécutable, s'il existe.
pub fn enclosing_bundle(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().find(|a| a.extension().map(|e| e.eq_ignore_ascii_case("app")).unwrap_or(false)).map(|p| p.to_path_buf())
}

/// Version lisible d'une application (.app ou exécutable interne).
pub fn file_version(path: &Path) -> Option<String> {
    let bundle =
        if path.extension().map(|e| e.eq_ignore_ascii_case("app")).unwrap_or(false) { path.to_path_buf() } else { enclosing_bundle(path)? };
    let dict = info_plist(&bundle).ok()?;
    let short = dict.get("CFBundleShortVersionString").and_then(|v| v.as_string());
    let long = dict.get("CFBundleVersion").and_then(|v| v.as_string());
    match (short, long) {
        (Some(s), Some(l)) if s != l => Some(format!("{s} ({l})")),
        (Some(s), _) => Some(s.to_string()),
        (None, Some(l)) => Some(l.to_string()),
        _ => None,
    }
}

/// Demande à une application de quitter proprement (équivalent de Cmd-Q / Apple Event « quit »),
/// en ciblant précisément le PID via NSRunningApplication.
pub fn request_app_quit(pid: u32) -> AppResult<()> {
    let script = format!(
        "ObjC.import('AppKit'); var a = $.NSRunningApplication.runningApplicationWithProcessIdentifier({pid}); \
         if (a.isNil()) {{ 'absent' }} else {{ a.terminate ? 'ok' : 'refus' }}"
    );
    let mut c = native_command("/usr/bin/osascript");
    c.args(["-l", "JavaScript", "-e", &script]);
    let o = run_with_timeout(c, Duration::from_secs(15))?;
    let text = output_text(&o);
    if !o.status.success() {
        return Err(AppError::Process(format!("demande de fermeture refusée : {text}")));
    }
    if text.contains("absent") {
        // Processus non enregistré comme application (ex. lancé sans session graphique) : SIGTERM.
        // SAFETY: appel système simple.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
    }
    Ok(())
}

/// Vérifie via lsof qu'un processus détient un fichier ouvert (identification certaine
/// d'une instance 4D lancée depuis le Finder, dont la ligne de commande est vide).
pub fn process_has_open_file(pid: u32, file: &Path) -> bool {
    let mut c = native_command("/usr/sbin/lsof");
    c.args(["-n", "-P", "-Fn", "-p", &pid.to_string()]);
    let Ok(o) = run_with_timeout(c, Duration::from_secs(5)) else {
        return false;
    };
    let wanted = super::path_key(file);
    String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| l.strip_prefix('n')).any(|name| super::path_key(Path::new(name)) == wanted)
}

pub(super) fn launchd_control(label: &str, action: SystemAction) -> AppResult<String> {
    // SAFETY: getuid ne peut pas échouer.
    let uid = unsafe { libc::getuid() };
    let target = format!("gui/{uid}/{label}");
    let args: Vec<String> = match action {
        SystemAction::Start => vec!["kickstart".into(), target],
        SystemAction::Restart => vec!["kickstart".into(), "-k".into(), target],
        // SIGTERM via launchd : arrêt propre ; launchd peut relancer si KeepAlive est actif.
        SystemAction::Stop => vec!["kill".into(), "SIGTERM".into(), target],
    };
    let mut c = native_command("/bin/launchctl");
    c.args(&args);
    let o = run_with_timeout(c, Duration::from_secs(30))?;
    if o.status.success() {
        Ok(output_text(&o))
    } else {
        Err(AppError::Process(format!("launchctl : {}", output_text(&o))))
    }
}

/// Processus terminé mais non encore récupéré par son parent (état SZOMB).
pub fn is_zombie(pid: u32) -> bool {
    const SZOMB: u32 = 5;
    // SAFETY: structure initialisée à zéro, taille transmise exactement.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let r = libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, &mut info as *mut _ as *mut libc::c_void, size);
        if r == size {
            return info.pbi_status == SZOMB;
        }
        // Pour un zombie, proc_pidinfo échoue (ESRCH) alors que le PID existe encore.
        let esrch = std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        esrch && libc::kill(pid as libc::pid_t, 0) == 0
    }
}

// ---------------------------------------------------------------------------
// Agents launchd générés par l'application (4D en mode « service »)
// ---------------------------------------------------------------------------

/// Paramètres d'un agent launchd utilisateur (~/Library/LaunchAgents, sans droits administrateur).
pub struct AgentSpec<'a> {
    pub label: &'a str,
    pub program: &'a Path,
    pub args: &'a [std::ffi::OsString],
    pub cwd: Option<&'a Path>,
    pub stdout: &'a Path,
    pub stderr: &'a Path,
    pub run_at_login: bool,
    pub restart_on_crash: bool,
    pub exit_timeout_secs: u64,
}

fn uid() -> u32 {
    // SAFETY: getuid ne peut pas échouer.
    unsafe { libc::getuid() }
}

pub fn agent_plist_path(label: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join("Library").join("LaunchAgents").join(format!("{label}.plist"))
}

/// Contenu XML de l'agent (arguments séparés : aucun shell).
pub fn agent_plist(spec: &AgentSpec) -> AppResult<Vec<u8>> {
    use plist::{Dictionary, Value};
    let mut d = Dictionary::new();
    d.insert("Label".into(), spec.label.into());
    let mut argv = vec![Value::String(spec.program.to_string_lossy().into())];
    argv.extend(spec.args.iter().map(|a| Value::String(a.to_string_lossy().into())));
    d.insert("ProgramArguments".into(), Value::Array(argv));
    if let Some(c) = spec.cwd {
        d.insert("WorkingDirectory".into(), c.to_string_lossy().to_string().into());
    }
    d.insert("StandardOutPath".into(), spec.stdout.to_string_lossy().to_string().into());
    d.insert("StandardErrorPath".into(), spec.stderr.to_string_lossy().to_string().into());
    d.insert("RunAtLoad".into(), spec.run_at_login.into());
    let keep_alive = if spec.restart_on_crash {
        // Relance uniquement après une fin anormale : un « Quitter » propre n'est pas relancé.
        let mut k = Dictionary::new();
        k.insert("SuccessfulExit".into(), false.into());
        Value::Dictionary(k)
    } else {
        false.into()
    };
    d.insert("KeepAlive".into(), keep_alive);
    d.insert("ProcessType".into(), "Interactive".into());
    d.insert("LimitLoadToSessionType".into(), "Aqua".into());
    d.insert("ExitTimeOut".into(), Value::Integer((spec.exit_timeout_secs.max(5) as i64).into()));
    let mut out = vec![];
    plist::to_writer_xml(&mut out, &Value::Dictionary(d)).map_err(|e| AppError::Invalid(format!("plist : {e}")))?;
    Ok(out)
}

/// Écrit l'agent s'il est absent ou différent. Retourne `true` si le fichier a changé.
pub fn write_agent(label: &str, content: &[u8]) -> AppResult<bool> {
    super::validate_service_name(label)?;
    let path = agent_plist_path(label);
    if std::fs::read(&path).map(|c| c == content).unwrap_or(false) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("plist.tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, &path)?;
    Ok(true)
}

fn launchctl(args: &[&str]) -> AppResult<std::process::Output> {
    let mut c = native_command("/bin/launchctl");
    c.args(args);
    run_with_timeout(c, Duration::from_secs(30))
}

/// État de l'agent dans le domaine de la session : (chargé, PID en cours).
pub fn agent_state(label: &str) -> (bool, Option<u32>) {
    let target = format!("gui/{}/{label}", uid());
    match launchctl(&["print", &target]) {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout).to_string();
            let pid = text.lines().find_map(|l| l.trim().strip_prefix("pid = ").and_then(|p| p.trim().parse().ok()));
            (true, pid)
        }
        _ => (false, None),
    }
}

/// Charge l'agent si nécessaire puis le démarre.
pub fn agent_start(label: &str) -> AppResult<()> {
    super::validate_service_name(label)?;
    let domain = format!("gui/{}", uid());
    if !agent_state(label).0 {
        let path = agent_plist_path(label);
        let o = launchctl(&["bootstrap", &domain, &path.to_string_lossy()])?;
        if !o.status.success() {
            return Err(AppError::Process(format!("launchctl bootstrap : {}", output_text(&o))));
        }
    }
    let o = launchctl(&["kickstart", &format!("{domain}/{label}")])?;
    if !o.status.success() {
        return Err(AppError::Process(format!("launchctl kickstart : {}", output_text(&o))));
    }
    Ok(())
}

/// Décharge l'agent (launchd envoie SIGTERM au processus éventuel, puis SIGKILL après ExitTimeOut).
pub fn agent_unload(label: &str) -> AppResult<()> {
    super::validate_service_name(label)?;
    if agent_state(label).0 {
        let o = launchctl(&["bootout", &format!("gui/{}/{label}", uid())])?;
        if !o.status.success() {
            return Err(AppError::Process(format!("launchctl bootout : {}", output_text(&o))));
        }
    }
    Ok(())
}

/// Labels des agents générés par l'application et présents sur le disque.
pub fn installed_agents(prefix: &str) -> Vec<String> {
    let dir = agent_plist_path("x");
    let Some(dir) = dir.parent() else { return vec![] };
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".plist")).map(|s| s.to_string()))
        .filter(|l| l.starts_with(prefix))
        .collect()
}

/// Supprime un agent : refusé si le processus tourne encore.
pub fn agent_remove(label: &str) -> AppResult<()> {
    super::validate_service_name(label)?;
    let (_, pid) = agent_state(label);
    if let Some(pid) = pid {
        return Err(AppError::Invalid(format!("l'agent {label} a un processus en cours (PID {pid}) : arrêtez-le d'abord")));
    }
    agent_unload(label)?;
    let path = agent_plist_path(label);
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    Ok(())
}

#[cfg(test)]
mod agent_tests {
    use super::*;

    #[test]
    fn plist_has_separate_arguments_and_options() {
        let args: Vec<std::ffi::OsString> = vec!["--project".into(), "/Ma Base/Project/Base été.4DProject".into()];
        let spec = AgentSpec {
            label: "fr.cio.servermanager.4d.test",
            program: Path::new("/Applications/4D 21.2/4D.app/Contents/MacOS/4D"),
            args: &args,
            cwd: Some(Path::new("/Ma Base")),
            stdout: Path::new("/tmp/o.log"),
            stderr: Path::new("/tmp/e.log"),
            run_at_login: true,
            restart_on_crash: true,
            exit_timeout_secs: 120,
        };
        let xml = String::from_utf8(agent_plist(&spec).unwrap()).unwrap();
        let v = plist::Value::from_reader_xml(xml.as_bytes()).unwrap();
        let d = v.as_dictionary().unwrap();
        let argv: Vec<&str> = d["ProgramArguments"].as_array().unwrap().iter().map(|a| a.as_string().unwrap()).collect();
        assert_eq!(argv, ["/Applications/4D 21.2/4D.app/Contents/MacOS/4D", "--project", "/Ma Base/Project/Base été.4DProject"]);
        assert_eq!(d["RunAtLoad"].as_boolean(), Some(true));
        assert_eq!(d["KeepAlive"].as_dictionary().unwrap()["SuccessfulExit"].as_boolean(), Some(false));
        assert_eq!(d["ExitTimeOut"].as_signed_integer(), Some(120));
    }
}
