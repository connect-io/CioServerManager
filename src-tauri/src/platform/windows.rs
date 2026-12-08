//! Spécificités Windows : groupes de processus, taskkill, services (sc.exe), élévation ponctuelle.

use super::{native_command, output_text, run_with_timeout, SystemAction};
use crate::error::{AppError, AppResult};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Processus détaché : il survit à la fermeture de l'application.
pub fn prepare_detached(cmd: &mut Command, gui_app: bool) {
    if gui_app {
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
    } else {
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
}

fn taskkill(pid: u32, force: bool, tree: bool) -> AppResult<String> {
    let mut c = native_command("taskkill.exe");
    if force {
        c.arg("/F");
    }
    if tree {
        c.arg("/T");
    }
    c.args(["/PID", &pid.to_string()]);
    let o = run_with_timeout(c, Duration::from_secs(20))?;
    let text = output_text(&o);
    if o.status.success() || text.contains("128") {
        Ok(text)
    } else {
        Err(AppError::Process(format!("taskkill : {text}")))
    }
}

static CONSOLE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Envoie CTRL_BREAK au groupe de processus `pgid` (créé avec CREATE_NEW_PROCESS_GROUP).
/// L'application (sans console) s'attache temporairement à la console masquée du service.
fn send_ctrl_break(pgid: u32) -> bool {
    use windows_sys::Win32::System::Console::{
        AttachConsole, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler, CTRL_BREAK_EVENT,
    };
    let _guard = CONSOLE_LOCK.lock();
    // SAFETY: appels Win32 simples, sérialisés par CONSOLE_LOCK ; la console est libérée avant de rendre la main.
    unsafe {
        FreeConsole();
        if AttachConsole(pgid) == 0 {
            return false;
        }
        // Ignore l'événement dans notre propre processus.
        SetConsoleCtrlHandler(None, 1);
        let ok = GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pgid) != 0;
        std::thread::sleep(Duration::from_millis(100));
        FreeConsole();
        SetConsoleCtrlHandler(None, 0);
        ok
    }
}

/// Demande d'arrêt propre :
/// - applications console (Node.js…) : CTRL_BREAK au groupe de processus (SIGBREAK pour Node) ;
/// - applications graphiques (4D Server) : WM_CLOSE via taskkill sans /F.
///
/// En cas d'échec, l'arrêt forcé est proposé à l'utilisateur après confirmation.
pub fn request_graceful_stop(root: u32, _tree: &[u32], gui_app: bool) -> AppResult<()> {
    if !gui_app && send_ctrl_break(root) {
        return Ok(());
    }
    taskkill(root, false, true).map(|_| ())
}

/// Arrêt forcé de l'arborescence — uniquement après confirmation explicite.
pub fn force_kill(tree: &[u32]) -> AppResult<()> {
    if let Some(root) = tree.first() {
        taskkill(*root, true, true)?;
    }
    Ok(())
}

pub fn send_reload_signal(_pid: u32) -> AppResult<()> {
    Err(AppError::Invalid("signal de rechargement non disponible sous Windows".into()))
}

pub fn file_version(path: &Path) -> Option<String> {
    let mut c = native_command("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-Command", "param($p) (Get-Item -LiteralPath $p).VersionInfo.ProductVersion"]);
    // Le chemin est passé comme argument distinct (jamais concaténé au script).
    c.arg(path);
    let o = run_with_timeout(c, Duration::from_secs(10)).ok()?;
    let v = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (!v.is_empty()).then_some(v)
}

pub fn process_has_open_file(_pid: u32, _file: &Path) -> bool {
    false
}

pub(super) fn windows_service_control(name: &str, action: SystemAction) -> AppResult<String> {
    let verbs: &[&str] = match action {
        SystemAction::Start => &["start"],
        SystemAction::Stop => &["stop"],
        SystemAction::Restart => &["stop", "start"],
    };
    let mut log = String::new();
    for (i, verb) in verbs.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(Duration::from_secs(3));
        }
        let mut c = native_command("sc.exe");
        c.args([*verb, name]);
        let o = run_with_timeout(c, Duration::from_secs(60))?;
        let text = output_text(&o);
        if o.status.success() {
            log.push_str(&text);
            continue;
        }
        // Code 5 : accès refusé → élévation ponctuelle (UAC) pour cette seule commande.
        if text.contains(" 5:") || text.contains("FAILED 5") || text.to_lowercase().contains("access") || text.contains("refusé") {
            let mut e = native_command("powershell.exe");
            e.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "param($v,$n) $p = Start-Process -FilePath sc.exe -ArgumentList @($v,$n) -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode",
            ]);
            e.arg(verb).arg(name);
            let o2 = run_with_timeout(e, Duration::from_secs(120))?;
            if !o2.status.success() {
                return Err(AppError::Process(format!("sc {verb} {name} (élevé) : {}", output_text(&o2))));
            }
            log.push_str("Commande exécutée avec élévation.\n");
        } else {
            return Err(AppError::Process(format!("sc {verb} {name} : {text}")));
        }
    }
    Ok(log)
}

pub fn is_zombie(_pid: u32) -> bool {
    false
}

/// Services Windows dont le nom ou le libellé contient « 4D » : (nom, libellé).
/// Script PowerShell fixe (aucune donnée utilisateur), indépendant de la langue du système.
pub fn list_4d_services() -> Vec<(String, String)> {
    let mut c = native_command("powershell.exe");
    c.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Get-Service | Where-Object { $_.Name -like '*4D*' -or $_.DisplayName -like '*4D*' } | ForEach-Object { $_.Name + \"`t\" + $_.DisplayName }",
    ]);
    let Ok(o) = run_with_timeout(c, Duration::from_secs(30)) else { return vec![] };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| l.split_once('\t').map(|(n, d)| (n.trim().to_string(), d.trim().to_string())))
        .filter(|(n, _)| !n.is_empty())
        .collect()
}
