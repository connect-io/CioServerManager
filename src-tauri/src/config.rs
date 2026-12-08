//! Modèle de configuration persistant (JSON local), profils d'environnement,
//! sauvegardes automatiques, import/export (sans données sensibles).

use crate::error::{AppError, AppResult};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const CONFIG_VERSION: u32 = 1;
const MAX_BACKUPS: usize = 20;

// ---------------------------------------------------------------------------
// Paramètres spécifiques à chaque type de service
// ---------------------------------------------------------------------------

/// Édition de 4D lancée : 4D Server (client/serveur) ou 4D monoposte.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FourDEdition {
    #[default]
    #[serde(alias = "serveur")]
    Server,
    #[serde(alias = "monoposte")]
    Standalone,
}

impl FourDEdition {
    pub fn label(self) -> &'static str {
        match self {
            FourDEdition::Server => "4D Server",
            FourDEdition::Standalone => "4D monoposte",
        }
    }
}

/// Mode de lancement de 4D.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FourDLaunchMode {
    /// Lancé par CIO Server Manager comme une application ordinaire.
    #[default]
    Application,
    /// Confié au système : agent launchd (macOS) ou service Windows enregistré par 4D Server.
    Service,
}

/// Options du mode « service ».
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FourDServiceOptions {
    /// macOS : démarrer 4D à l'ouverture de session (RunAtLoad de l'agent launchd).
    pub run_at_login: bool,
    /// macOS : relancer 4D s'il se termine anormalement (KeepAlive / SuccessfulExit = false).
    pub restart_on_crash: bool,
    /// Windows : nom du service créé par 4D Server (Fichier → Enregistrer l'application comme un Service).
    pub windows_service_name: String,
}

impl Default for FourDServiceOptions {
    fn default() -> Self {
        Self { run_at_login: true, restart_on_crash: false, windows_service_name: String::new() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FourDSettings {
    /// « server » (4D Server) ou « standalone » (4D monoposte). Absent : 4D Server.
    pub edition: FourDEdition,
    /// « application » (défaut) ou « service ».
    pub launch_mode: FourDLaunchMode,
    pub service: FourDServiceOptions,
    /// Application 4D : « 4D Server.app » / « 4D.app » (macOS), « 4D Server.exe » / « 4D.exe » (Windows).
    pub executable_path: String,
    /// Fichier de structure : .4DProject, .4DB, .4DC, .4dbase (macOS) ou .4DLink.
    pub structure_path: String,
    /// Fichier de données (.4DD). Vide : 4D utilise le dernier fichier ouvert.
    pub data_path: String,
    /// Version déclarée (ex. « 19 R4 », « 20 R7 », « 21 »). Détectée si vide.
    pub version: String,
    /// Ports attendus — définis dans les Propriétés de la structure 4D (non passés en ligne de commande).
    pub app_server_port: Option<u16>,
    pub sql_port: Option<u16>,
    pub http_port: Option<u16>,
    pub https_port: Option<u16>,
    /// Adresse utilisée pour les vérifications HTTP (par défaut 127.0.0.1).
    pub host: String,
    /// `--opening-mode interpreted|compiled` (vide : non transmis).
    pub opening_mode: String,
    /// `--headless`
    pub headless: bool,
    /// `--skip-onstartup` (4D v20 et supérieures uniquement)
    pub skip_on_startup: bool,
    /// `--user-param <chaîne>`
    pub user_param: String,
    /// Arguments supplémentaires (validés par rapport à la liste officielle).
    pub extra_args: String,
    /// URL HTTP optionnelle déclenchant `QUIT 4D` côté serveur (arrêt propre recommandé en mode headless).
    pub shutdown_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct NginxSettings {
    pub executable_path: String,
    /// Dossier d'installation (préfixe, option `-p`). Vide : préfixe compilé.
    pub install_dir: String,
    /// Fichier nginx.conf (option `-c`). Vide : fichier par défaut.
    pub conf_path: String,
    /// Dossier des logs (access.log / error.log).
    pub logs_dir: String,
    /// Fichier PID (sinon déduit : <logs>/nginx.pid, <préfixe>/logs/nginx.pid, Homebrew…).
    pub pid_path: String,
    pub http_port: Option<u16>,
    pub https_port: Option<u16>,
    pub host: String,
    pub extra_args: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum NodeMode {
    #[default]
    Production,
    Development,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EnvVar {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct NodeSettings {
    /// Exécutable node (vide : recherché dans le PATH).
    pub node_path: String,
    pub project_dir: String,
    /// Commande de démarrage, ex. « npm run start » (programmes autorisés : node, npm, npx, pnpm, yarn, bun).
    pub command: String,
    /// Répertoire de travail (vide : dossier du projet).
    pub working_dir: String,
    pub port: Option<u16>,
    pub host: String,
    pub env: Vec<EnvVar>,
    /// Fichier .env chargé avant le démarrage (vide : aucun).
    pub env_file: String,
    pub mode: NodeMode,
    pub restart_on_crash: bool,
    pub max_restarts: u32,
}

impl Default for NodeSettings {
    fn default() -> Self {
        Self {
            node_path: String::new(),
            project_dir: String::new(),
            command: "npm run start".into(),
            working_dir: String::new(),
            port: Some(3000),
            host: String::new(),
            env: vec![],
            env_file: String::new(),
            mode: NodeMode::Production,
            restart_on_crash: false,
            max_restarts: 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PostgresSettings {
    /// Dossier d'installation (contenant bin/).
    pub install_dir: String,
    /// Chemin de pg_ctl (vide : <installation>/bin/pg_ctl).
    pub pg_ctl_path: String,
    pub data_dir: String,
    /// postgresql.conf (vide : <données>/postgresql.conf).
    pub conf_path: String,
    pub port: Option<u16>,
    pub host: String,
    pub database: String,
    pub user: String,
    /// Fichier de log passé à `pg_ctl -l` (vide : géré par l'application).
    pub log_file: String,
}

impl Default for PostgresSettings {
    fn default() -> Self {
        Self {
            install_dir: String::new(),
            pg_ctl_path: String::new(),
            data_dir: String::new(),
            conf_path: String::new(),
            port: Some(5432),
            host: "127.0.0.1".into(),
            database: "postgres".into(),
            user: String::new(),
            log_file: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "settings", rename_all = "lowercase")]
pub enum ServiceSettings {
    #[serde(rename = "fourd")]
    FourD(FourDSettings),
    Nginx(NginxSettings),
    Node(NodeSettings),
    Postgres(PostgresSettings),
}

impl ServiceSettings {
    pub fn kind_label(&self) -> &'static str {
        match self {
            ServiceSettings::FourD(f) => f.edition.label(),
            ServiceSettings::Nginx(_) => "Nginx",
            ServiceSettings::Node(_) => "Node.js",
            ServiceSettings::Postgres(_) => "PostgreSQL",
        }
    }
}

// ---------------------------------------------------------------------------
// Vérifications de disponibilité et gestion par le système
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum HealthKind {
    /// Vérification par défaut propre au service.
    #[default]
    Auto,
    None,
    Tcp,
    Http,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HealthCheckConfig {
    pub kind: HealthKind,
    /// URL (HTTP) ou « hôte:port » (TCP). Vide : déduit des ports du service.
    pub target: String,
    pub interval_secs: u64,
    pub timeout_ms: u64,
    /// Codes HTTP considérés comme sains (vide : 200-499).
    pub expected_status: Vec<u16>,
}

impl Default for HealthCheckConfig {
    fn default() -> Self {
        Self { kind: HealthKind::Auto, target: String::new(), interval_secs: 10, timeout_ms: 2000, expected_status: vec![] }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum SystemManager {
    /// `brew services` (macOS)
    Homebrew,
    /// `launchctl` — agent utilisateur (macOS)
    Launchd,
    /// Gestionnaire de services Windows (`sc.exe`)
    WindowsService,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SystemServiceBinding {
    pub manager: SystemManager,
    /// Nom de la formule Homebrew, label launchd ou nom du service Windows.
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServiceConfig {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub start_order: i32,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub health: HealthCheckConfig,
    #[serde(default = "default_stop_timeout")]
    pub stop_timeout_secs: u64,
    #[serde(default = "default_start_timeout")]
    pub start_timeout_secs: u64,
    #[serde(default)]
    pub system_service: Option<SystemServiceBinding>,
    #[serde(flatten)]
    pub settings: ServiceSettings,
}

/// Préfixe des agents launchd générés par l'application (un par service 4D en mode service).
pub const AGENT_LABEL_PREFIX: &str = "fr.cio.servermanager.4d.";

impl ServiceConfig {
    /// Agent launchd géré par l'application (macOS, service 4D en mode « service »).
    pub fn managed_agent_label(&self) -> Option<String> {
        match &self.settings {
            ServiceSettings::FourD(f) if cfg!(target_os = "macos") && f.launch_mode == FourDLaunchMode::Service => {
                Some(format!("{AGENT_LABEL_PREFIX}{}", sanitize_label(&self.id)))
            }
            _ => None,
        }
    }

    /// Gestionnaire système réellement utilisé pour démarrer et arrêter le service.
    pub fn effective_system_service(&self) -> Option<SystemServiceBinding> {
        if let ServiceSettings::FourD(f) = &self.settings {
            if f.launch_mode == FourDLaunchMode::Service {
                if let Some(label) = self.managed_agent_label() {
                    return Some(SystemServiceBinding { manager: SystemManager::Launchd, name: label });
                }
                if cfg!(windows) && !f.service.windows_service_name.trim().is_empty() {
                    return Some(SystemServiceBinding {
                        manager: SystemManager::WindowsService,
                        name: f.service.windows_service_name.trim().to_string(),
                    });
                }
                return None;
            }
            // Mode application : 4D est toujours lancé directement.
            return None;
        }
        self.system_service.clone()
    }
}

/// Identifiant utilisable dans un label launchd (lettres, chiffres, « - » et « . »).
fn sanitize_label(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '-' }).collect()
}

fn default_true() -> bool {
    true
}
fn default_stop_timeout() -> u64 {
    30
}
fn default_start_timeout() -> u64 {
    60
}

// ---------------------------------------------------------------------------
// Paramètres généraux et profils
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralSettings {
    pub theme: Theme,
    pub postgres_module_enabled: bool,
    /// Démarrer les services « démarrage automatique » au lancement de l'application.
    pub autostart_services_on_launch: bool,
    /// Lancer l'application à l'ouverture de session.
    pub launch_at_login: bool,
    /// Réduire dans la zone de notification lors de la fermeture de la fenêtre.
    pub minimize_to_tray: bool,
    /// Arrêter les services administrés à la fermeture de l'application.
    pub stop_services_on_exit: bool,
    pub notifications: bool,
    /// Intervalle de surveillance (ms).
    pub monitor_interval_ms: u64,
    /// Taille maximale d'un fichier de log capturé avant rotation (Mo).
    pub log_rotate_size_mb: u64,
    pub log_rotate_keep: u32,
    /// Éditeur pour ouvrir les fichiers de configuration (vide : éditeur par défaut du système).
    pub editor_path: String,
    /// Rechercher une mise à jour de l'application au lancement.
    pub check_updates_on_launch: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            postgres_module_enabled: false,
            autostart_services_on_launch: true,
            launch_at_login: false,
            minimize_to_tray: true,
            stop_services_on_exit: false,
            notifications: true,
            monitor_interval_ms: 2000,
            log_rotate_size_mb: 10,
            log_rotate_keep: 5,
            editor_path: String::new(),
            check_updates_on_launch: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub services: Vec<ServiceConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub version: u32,
    pub active_profile: String,
    pub profiles: BTreeMap<String, Profile>,
    pub general: GeneralSettings,
}

pub const PROFILE_NAMES: [&str; 3] = ["developpement", "test", "production"];

impl Default for AppConfig {
    fn default() -> Self {
        let mut profiles = BTreeMap::new();
        for p in PROFILE_NAMES {
            profiles.insert(p.to_string(), Profile::default());
        }
        Self { version: CONFIG_VERSION, active_profile: "developpement".into(), profiles, general: GeneralSettings::default() }
    }
}

impl AppConfig {
    pub fn services(&self) -> &[ServiceConfig] {
        self.profiles.get(&self.active_profile).map(|p| p.services.as_slice()).unwrap_or(&[])
    }

    pub fn service(&self, id: &str) -> Option<&ServiceConfig> {
        self.services().iter().find(|s| s.id == id)
    }

    /// Services visibles : le module PostgreSQL peut être désactivé globalement.
    pub fn module_enabled(&self, s: &ServiceConfig) -> bool {
        !matches!(s.settings, ServiceSettings::Postgres(_)) || self.general.postgres_module_enabled
    }

    /// Normalise la configuration (profils manquants, identifiants, dépendances orphelines).
    pub fn normalize(&mut self) {
        self.version = CONFIG_VERSION;
        for p in PROFILE_NAMES {
            self.profiles.entry(p.to_string()).or_default();
        }
        if !self.profiles.contains_key(&self.active_profile) {
            self.active_profile = PROFILE_NAMES[0].into();
        }
        for profile in self.profiles.values_mut() {
            let mut seen = std::collections::HashSet::new();
            for s in profile.services.iter_mut() {
                if s.id.trim().is_empty() || !seen.insert(s.id.clone()) {
                    s.id = uuid::Uuid::new_v4().to_string();
                    seen.insert(s.id.clone());
                }
            }
            let ids: std::collections::HashSet<String> = profile.services.iter().map(|s| s.id.clone()).collect();
            for s in profile.services.iter_mut() {
                let own = s.id.clone();
                s.depends_on.retain(|d| ids.contains(d) && *d != own);
                s.depends_on.dedup();
            }
        }
        if self.general.monitor_interval_ms < 500 {
            self.general.monitor_interval_ms = 500;
        }
        if self.general.log_rotate_size_mb == 0 {
            self.general.log_rotate_size_mb = 1;
        }
    }

    /// Copie destinée à l'exportation : les valeurs sensibles sont retirées.
    pub fn sanitized_for_export(&self) -> AppConfig {
        let mut c = self.clone();
        for profile in c.profiles.values_mut() {
            for s in profile.services.iter_mut() {
                if let ServiceSettings::Node(n) = &mut s.settings {
                    for v in n.env.iter_mut() {
                        if is_sensitive_key(&v.key) {
                            v.value = String::new();
                        }
                    }
                }
                if let ServiceSettings::FourD(f) = &mut s.settings {
                    // L'URL d'arrêt peut contenir un jeton.
                    if f.shutdown_url.contains('?') || f.shutdown_url.contains('@') {
                        f.shutdown_url = String::new();
                    }
                }
            }
        }
        c
    }
}

/// Indique si un nom de variable désigne vraisemblablement un secret.
pub fn is_sensitive_key(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    ["PASSWORD", "PASSWD", "PWD", "SECRET", "TOKEN", "KEY", "CREDENTIAL", "PRIVATE", "AUTH"].iter().any(|p| k.contains(p))
}

// ---------------------------------------------------------------------------
// Persistance
// ---------------------------------------------------------------------------

pub struct ConfigStore {
    dir: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub file_name: String,
    pub created_at: String,
    pub size: u64,
}

impl ConfigStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join("config.json")
    }

    fn backups_dir(&self) -> PathBuf {
        self.dir.join("backups")
    }

    pub fn load(&self) -> AppConfig {
        let path = self.path();
        let mut cfg = match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<AppConfig>(&text) {
                Ok(c) => c,
                Err(e) => {
                    // Fichier illisible : on le conserve pour analyse et on repart d'une configuration vide.
                    let broken = self.dir.join(format!("config.invalide-{}.json", Local::now().format("%Y%m%d-%H%M%S")));
                    let _ = fs::copy(&path, broken);
                    eprintln!("configuration invalide : {e}");
                    AppConfig::default()
                }
            },
            Err(_) => AppConfig::default(),
        };
        cfg.normalize();
        cfg
    }

    /// Écriture atomique + sauvegarde de la version précédente.
    pub fn save(&self, cfg: &AppConfig) -> AppResult<()> {
        fs::create_dir_all(&self.dir)?;
        let path = self.path();
        if path.exists() {
            self.backup_current()?;
        }
        let tmp = self.dir.join("config.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(cfg)?)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    fn backup_current(&self) -> AppResult<()> {
        let dir = self.backups_dir();
        fs::create_dir_all(&dir)?;
        let name = format!("config-{}.json", Local::now().format("%Y%m%d-%H%M%S%.3f"));
        fs::copy(self.path(), dir.join(name))?;
        let mut list = self.list_backups()?;
        while list.len() > MAX_BACKUPS {
            if let Some(old) = list.pop() {
                let _ = fs::remove_file(dir.join(old.file_name));
            }
        }
        Ok(())
    }

    /// Sauvegardes, de la plus récente à la plus ancienne.
    pub fn list_backups(&self) -> AppResult<Vec<BackupInfo>> {
        let dir = self.backups_dir();
        let mut out = vec![];
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if !name.starts_with("config-") || !name.ends_with(".json") {
                    continue;
                }
                let meta = e.metadata()?;
                let created: chrono::DateTime<Local> =
                    meta.modified().map(chrono::DateTime::<Local>::from).unwrap_or_else(|_| Local::now());
                out.push(BackupInfo { file_name: name, created_at: created.to_rfc3339(), size: meta.len() });
            }
        }
        out.sort_by(|a, b| b.file_name.cmp(&a.file_name));
        Ok(out)
    }

    pub fn read_backup(&self, file_name: &str) -> AppResult<AppConfig> {
        // Empêche toute traversée de répertoire.
        if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
            return Err(AppError::Invalid("nom de sauvegarde invalide".into()));
        }
        let text = fs::read_to_string(self.backups_dir().join(file_name))?;
        let mut cfg: AppConfig = serde_json::from_str(&text)?;
        cfg.normalize();
        Ok(cfg)
    }
}

/// Lecture d'un fichier importé : soit une configuration complète, soit un seul profil.
pub fn parse_import(text: &str) -> AppResult<AppConfig> {
    let mut cfg: AppConfig =
        serde_json::from_str(text).map_err(|e| AppError::Invalid(format!("fichier de configuration invalide : {e}")))?;
    cfg.normalize();
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node_service(id: &str) -> ServiceConfig {
        ServiceConfig {
            id: id.into(),
            name: "API".into(),
            enabled: true,
            auto_start: false,
            start_order: 0,
            depends_on: vec!["absent".into(), id.into()],
            health: Default::default(),
            stop_timeout_secs: 10,
            start_timeout_secs: 30,
            system_service: None,
            settings: ServiceSettings::Node(NodeSettings {
                env: vec![
                    EnvVar { key: "DB_PASSWORD".into(), value: "s3cr3t".into() },
                    EnvVar { key: "PORT".into(), value: "3000".into() },
                ],
                ..Default::default()
            }),
        }
    }

    #[test]
    fn roundtrip_and_tagging() {
        let mut cfg = AppConfig::default();
        cfg.profiles.get_mut("developpement").unwrap().services.push(node_service("a"));
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains("\"kind\":\"node\""));
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cfg);
    }

    #[test]
    fn normalize_removes_bad_dependencies_and_fills_profiles() {
        let mut cfg = AppConfig { profiles: BTreeMap::new(), active_profile: "x".into(), ..Default::default() };
        cfg.profiles.insert("developpement".into(), Profile { services: vec![node_service("a")] });
        cfg.normalize();
        assert_eq!(cfg.active_profile, "developpement");
        assert_eq!(cfg.profiles.len(), 3);
        assert!(cfg.services()[0].depends_on.is_empty());
    }

    #[test]
    fn export_strips_secrets() {
        let mut cfg = AppConfig::default();
        cfg.profiles.get_mut("developpement").unwrap().services.push(node_service("a"));
        let out = cfg.sanitized_for_export();
        let ServiceSettings::Node(n) = &out.services()[0].settings else { panic!() };
        assert_eq!(n.env[0].value, "");
        assert_eq!(n.env[1].value, "3000");
    }

    #[test]
    fn save_creates_backups() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().to_path_buf());
        let mut cfg = AppConfig::default();
        store.save(&cfg).unwrap();
        cfg.general.notifications = false;
        store.save(&cfg).unwrap();
        assert_eq!(store.list_backups().unwrap().len(), 1);
        assert!(!store.load().general.notifications);
        let name = store.list_backups().unwrap()[0].file_name.clone();
        assert!(store.read_backup(&name).unwrap().general.notifications);
        assert!(store.read_backup("../config.json").is_err());
    }

    #[test]
    fn fourd_edition_values() {
        let f: FourDSettings = serde_json::from_str(r#"{"edition":"monoposte"}"#).unwrap();
        assert_eq!(f.edition, FourDEdition::Standalone);
        let f: FourDSettings = serde_json::from_str(r#"{"edition":"standalone"}"#).unwrap();
        assert_eq!(f.edition, FourDEdition::Standalone);
        let f: FourDSettings = serde_json::from_str(r#"{"edition":"serveur"}"#).unwrap();
        assert_eq!(f.edition, FourDEdition::Server);
        // Configurations antérieures sans « edition » : 4D Server.
        let f: FourDSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(f.edition, FourDEdition::Server);
        assert_eq!(serde_json::to_value(FourDEdition::Standalone).unwrap(), "standalone");
    }

    #[test]
    fn fourd_launch_mode() {
        let mut s = node_service("x");
        s.id = "anacom 4d".into();
        let mut f = FourDSettings::default();
        assert_eq!(f.launch_mode, FourDLaunchMode::Application);
        assert!(f.service.run_at_login);
        s.settings = ServiceSettings::FourD(f.clone());
        assert_eq!(s.effective_system_service(), None);
        f.launch_mode = FourDLaunchMode::Service;
        s.settings = ServiceSettings::FourD(f);
        if cfg!(target_os = "macos") {
            let b = s.effective_system_service().unwrap();
            assert_eq!(b.manager, SystemManager::Launchd);
            assert_eq!(b.name, "fr.cio.servermanager.4d.anacom-4d");
        }
        let parsed: FourDSettings = serde_json::from_str(r#"{"launchMode":"service","service":{"restartOnCrash":true}}"#).unwrap();
        assert_eq!(parsed.launch_mode, FourDLaunchMode::Service);
        assert!(parsed.service.restart_on_crash && parsed.service.run_at_login);
    }
}
