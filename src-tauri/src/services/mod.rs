//! Adaptateurs de services. Pour ajouter un type de service :
//! 1. ajouter une variante dans `config::ServiceSettings` ;
//! 2. implémenter `ServiceAdapter` dans un nouveau module ;
//! 3. l'enregistrer dans `adapter()`.

pub mod fourd;
pub mod nginx;
pub mod node;
pub mod postgres;

use crate::config::{HealthKind, ServiceConfig, ServiceSettings};
use crate::error::{AppError, AppResult};
use crate::sysmon::{ProcInfo, Snapshot};
use serde::Serialize;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Contexte d'exécution transmis aux adaptateurs.
pub struct Ctx<'a> {
    pub id: &'a str,
    /// Dossier de capture des sorties (stdout/stderr) propre au service.
    pub capture_dir: &'a Path,
}

#[derive(Debug, Clone)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    /// Application graphique (bundle macOS / 4D Server).
    pub gui_app: bool,
    /// Le programme lancé se termine après avoir démarré le vrai serveur (nginx sous Unix, pg_ctl).
    pub daemonizes: bool,
    /// Redirige stdout/stderr vers les fichiers de capture.
    pub capture_output: bool,
}

/// Commande native courte (test de configuration, arrêt par commande…).
#[derive(Debug, Clone)]
pub struct NativeCmd {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
}

impl NativeCmd {
    pub fn to_command(&self) -> std::process::Command {
        let mut c = crate::platform::native_command(&self.program);
        c.args(&self.args);
        if let Some(cwd) = &self.cwd {
            c.current_dir(cwd);
        }
        for (k, v) in &self.env {
            c.env(k, v);
        }
        c
    }
}

#[derive(Debug, Clone)]
pub enum StopMethod {
    /// Signal d'arrêt propre du système (SIGTERM / Quitter / WM_CLOSE).
    Signal,
    /// Commande d'arrêt fournie par le service (nginx -s quit, pg_ctl stop -m fast).
    Command(NativeCmd),
    /// URL HTTP déclenchant un arrêt applicatif (4D : QUIT 4D), puis signal si nécessaire.
    HttpThenSignal(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase", tag = "level", content = "reason")]
pub enum Identity {
    /// Ne correspond pas.
    None,
    /// Ressemble au service mais sans certitude (jamais arrêté automatiquement).
    Probable(String),
    /// Identifié avec certitude (exécutable + fichier/structure/dossier).
    Certain(String),
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortSpec {
    pub label: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Validation {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub info: Vec<String>,
}

impl Validation {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
    pub fn require_file(&mut self, label: &str, p: &str) {
        if p.trim().is_empty() {
            self.errors.push(format!("{label} : chemin non renseigné"));
        } else if !Path::new(p).exists() {
            self.errors.push(format!("{label} introuvable : {p}"));
        }
    }
    pub fn optional_file(&mut self, label: &str, p: &str) {
        if !p.trim().is_empty() && !Path::new(p).exists() {
            self.errors.push(format!("{label} introuvable : {p}"));
        }
    }
}

pub trait ServiceAdapter {
    /// Validation des chemins et paramètres (aucun effet de bord).
    fn validate(&self, ctx: &Ctx) -> Validation;
    /// Construction de la commande de démarrage (arguments séparés, sans shell).
    fn launch(&self, ctx: &Ctx) -> AppResult<LaunchSpec>;
    /// Méthode d'arrêt propre.
    fn stop_method(&self, ctx: &Ctx) -> AppResult<StopMethod>;
    /// Commande d'arrêt forcé propre au service (sinon : arrêt forcé de l'arborescence).
    fn force_stop_command(&self, _ctx: &Ctx) -> Option<NativeCmd> {
        None
    }
    /// Rechargement de configuration à chaud (Nginx).
    fn reload_command(&self, _ctx: &Ctx) -> Option<NativeCmd> {
        None
    }
    /// Test de configuration (Nginx : `nginx -t`).
    fn test_command(&self, _ctx: &Ctx) -> Option<NativeCmd> {
        None
    }
    /// Identification d'un processus existant.
    fn identify(&self, p: &ProcInfo, snap: &Snapshot) -> Identity;
    /// PID annoncé par le service (fichier PID).
    fn pid_hint(&self) -> Option<u32> {
        None
    }
    fn configured_ports(&self) -> Vec<PortSpec>;
    /// Vérification par défaut (type, cible).
    fn default_health(&self) -> Option<(HealthKind, String)>;
    /// Fichiers de logs à suivre (source, chemin).
    fn log_files(&self, ctx: &Ctx) -> Vec<(String, PathBuf)>;
    /// Version installée (peut exécuter une commande courte).
    fn version(&self) -> Option<String>;
    /// Dossiers utiles (structure, données, configuration…).
    fn folders(&self) -> Vec<(String, PathBuf)> {
        vec![]
    }
    /// Fichier de configuration modifiable dans un éditeur.
    fn config_file(&self) -> Option<PathBuf> {
        None
    }
    /// URL Web du service (bouton « Ouvrir dans le navigateur »).
    fn web_url(&self, _https: bool) -> Option<String> {
        None
    }
}

pub fn adapter(cfg: &ServiceConfig) -> Box<dyn ServiceAdapter + '_> {
    match &cfg.settings {
        ServiceSettings::FourD(s) => Box::new(fourd::FourDAdapter(s)),
        ServiceSettings::Nginx(s) => Box::new(nginx::NginxAdapter(s)),
        ServiceSettings::Node(s) => Box::new(node::NodeAdapter(s)),
        ServiceSettings::Postgres(s) => Box::new(postgres::PostgresAdapter(s)),
    }
}

/// Découpe une chaîne d'arguments supplémentaires (guillemets pris en charge).
pub fn split_args(s: &str) -> AppResult<Vec<String>> {
    if s.trim().is_empty() {
        return Ok(vec![]);
    }
    let v = shell_words::split(s).map_err(|e| AppError::Invalid(format!("arguments invalides : {e}")))?;
    for a in &v {
        if a.contains('\0') || a.contains('\n') || a.contains('\r') {
            return Err(AppError::Invalid("caractère de contrôle interdit dans les arguments".into()));
        }
    }
    Ok(v)
}

pub fn host_or_local(h: &str) -> String {
    let h = h.trim();
    if h.is_empty() || h == "0.0.0.0" || h == "*" {
        "127.0.0.1".into()
    } else if h == "::" {
        "[::1]".into()
    } else if h.contains(':') && !h.starts_with('[') {
        format!("[{h}]")
    } else {
        h.to_string()
    }
}

pub fn non_empty(s: &str) -> Option<PathBuf> {
    let t = s.trim();
    (!t.is_empty()).then(|| PathBuf::from(t))
}

/// Fichiers de capture des sorties standard d'un service.
pub fn capture_files(ctx: &Ctx) -> (PathBuf, PathBuf) {
    (ctx.capture_dir.join("stdout.log"), ctx.capture_dir.join("stderr.log"))
}

pub fn first_line_version(cmd: NativeCmd) -> Option<String> {
    let o = crate::platform::run_with_timeout(cmd.to_command(), std::time::Duration::from_secs(8)).ok()?;
    let text = crate::platform::output_text(&o);
    text.lines().find(|l| !l.trim().is_empty()).map(|l| l.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_args_handles_quotes() {
        assert_eq!(split_args("--a \"b c\" 'd é'").unwrap(), vec!["--a", "b c", "d é"]);
        assert!(split_args("\"unterminated").is_err());
        assert!(split_args("").unwrap().is_empty());
    }

    #[test]
    fn host_formatting() {
        assert_eq!(host_or_local(""), "127.0.0.1");
        assert_eq!(host_or_local("::1"), "[::1]");
        assert_eq!(host_or_local("192.168.1.2"), "192.168.1.2");
    }
}
