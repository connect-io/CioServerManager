//! Implémentation POSIX (macOS) : signaux et groupes de processus.

use crate::error::{AppError, AppResult};
use std::os::unix::process::CommandExt;
use std::process::Command;

/// Lance le processus dans son propre groupe : il survit à la fermeture de l'application
/// et l'arborescence (npm → node) peut être arrêtée d'un seul signal.
pub fn prepare_detached(cmd: &mut Command, _gui_app: bool) {
    cmd.process_group(0);
}

fn signal(pid: u32, sig: libc::c_int) -> AppResult<()> {
    if pid == 0 || pid > i32::MAX as u32 {
        return Err(AppError::Invalid("PID invalide".into()));
    }
    // SAFETY: appel système simple ; le PID a été vérifié par l'appelant.
    let r = unsafe { libc::kill(pid as libc::pid_t, sig) };
    if r == 0 {
        Ok(())
    } else {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::ESRCH) {
            Ok(()) // déjà terminé
        } else {
            Err(AppError::Process(format!("signal {sig} vers {pid} refusé : {e}")))
        }
    }
}

/// Demande d'arrêt propre : SIGTERM à chaque processus de l'arborescence (enfants d'abord).
/// Pour une application macOS (.app), une demande « Quitter » est envoyée à la place.
pub fn request_graceful_stop(root: u32, tree: &[u32], gui_app: bool) -> AppResult<()> {
    #[cfg(target_os = "macos")]
    if gui_app {
        return super::macos::request_app_quit(root);
    }
    let _ = gui_app;
    for pid in tree.iter().rev().filter(|p| **p != root) {
        let _ = signal(*pid, libc::SIGTERM);
    }
    signal(root, libc::SIGTERM)
}

/// Arrêt forcé (SIGKILL) — uniquement après confirmation explicite de l'utilisateur.
pub fn force_kill(tree: &[u32]) -> AppResult<()> {
    let mut last = Ok(());
    for pid in tree {
        if let Err(e) = signal(*pid, libc::SIGKILL) {
            last = Err(e);
        }
    }
    last
}

/// Envoie SIGHUP (rechargement de configuration).
pub fn send_reload_signal(pid: u32) -> AppResult<()> {
    signal(pid, libc::SIGHUP)
}
