//! Commandes Tauri exposées à l'interface. Toutes les entrées sont validées côté Rust.

use crate::config::{self, AppConfig, BackupInfo, ServiceConfig, ServiceSettings};
use crate::detect::{self, Suggestion};
use crate::error::{AppError, AppResult};
use crate::logs::{LogFilter, LogLine};
use crate::manager::{CommandOutput, Event, Manager, Overview, PortEntry, ServiceDetails};
use crate::services::{self, postgres::PostgresAdapter, Validation};
use crate::{platform, secrets};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, State};

type M<'a> = State<'a, Arc<Manager>>;

#[tauri::command(async)]
pub fn get_overview(m: M) -> Overview {
    m.overview()
}

#[tauri::command(async)]
pub fn get_config(m: M) -> AppConfig {
    m.config.read().clone()
}

#[tauri::command(async)]
pub fn save_config(app: AppHandle, m: M, config: AppConfig) -> AppResult<AppConfig> {
    let before = m.config.read().general.launch_at_login;
    let saved = m.save_config(config)?;
    if saved.general.launch_at_login != before {
        crate::apply_launch_at_login(&app, saved.general.launch_at_login)?;
    }
    m.event(None, "info", "Configuration enregistrée");
    Ok(saved)
}

#[tauri::command(async)]
pub fn set_active_profile(m: M, name: String) -> AppResult<AppConfig> {
    let mut cfg = m.config.read().clone();
    if !cfg.profiles.contains_key(&name) {
        return Err(AppError::Invalid(format!("profil inconnu : {name}")));
    }
    let running: Vec<String> = m.overview().services.iter().filter(|s| s.pid.is_some() && s.owned).map(|s| s.name.clone()).collect();
    cfg.active_profile = name.clone();
    let saved = m.save_config(cfg)?;
    let mut msg = format!("Profil actif : {name}");
    if !running.is_empty() {
        msg.push_str(&format!(" (les services suivants restent démarrés : {})", running.join(", ")));
    }
    m.event(None, "info", msg);
    Ok(saved)
}

#[tauri::command(async)]
pub fn list_backups(m: M) -> AppResult<Vec<BackupInfo>> {
    m.store.list_backups()
}

#[tauri::command(async)]
pub fn restore_backup(m: M, file_name: String) -> AppResult<AppConfig> {
    let cfg = m.store.read_backup(&file_name)?;
    let saved = m.save_config(cfg)?;
    m.event(None, "info", format!("Configuration restaurée depuis {file_name}"));
    Ok(saved)
}

#[tauri::command(async)]
pub fn import_config(m: M, path: String) -> AppResult<AppConfig> {
    let text = std::fs::read_to_string(&path)?;
    let mut imported = config::parse_import(&text)?;
    // Les valeurs sensibles absentes de l'import sont conservées depuis la configuration actuelle.
    let current = m.config.read().clone();
    for (pname, profile) in imported.profiles.iter_mut() {
        for s in profile.services.iter_mut() {
            if let (ServiceSettings::Node(n), Some(ServiceSettings::Node(old))) =
                (&mut s.settings, current.profiles.get(pname).and_then(|p| p.services.iter().find(|o| o.id == s.id)).map(|o| &o.settings))
            {
                for v in n.env.iter_mut() {
                    if v.value.is_empty() && config::is_sensitive_key(&v.key) {
                        if let Some(o) = old.env.iter().find(|o| o.key == v.key) {
                            v.value = o.value.clone();
                        }
                    }
                }
            }
        }
    }
    let saved = m.save_config(imported)?;
    m.event(None, "info", format!("Configuration importée depuis {path}"));
    Ok(saved)
}

#[tauri::command(async)]
pub fn export_config(m: M, path: String) -> AppResult<()> {
    let cfg = m.config.read().sanitized_for_export();
    std::fs::write(&path, serde_json::to_vec_pretty(&cfg)?)?;
    m.event(None, "info", format!("Configuration exportée vers {path} (informations sensibles exclues)"));
    Ok(())
}

#[tauri::command(async)]
pub fn new_service(kind: String) -> AppResult<ServiceConfig> {
    let (name, settings) = match kind.as_str() {
        "fourd" => (
            "4D Server",
            ServiceSettings::FourD(config::FourDSettings {
                edition: config::FourDEdition::Server,
                app_server_port: Some(19813),
                sql_port: Some(19812),
                http_port: Some(80),
                ..Default::default()
            }),
        ),
        "fourd-standalone" => (
            "4D monoposte",
            ServiceSettings::FourD(config::FourDSettings {
                edition: config::FourDEdition::Standalone,
                http_port: Some(80),
                ..Default::default()
            }),
        ),
        "nginx" => ("Nginx", ServiceSettings::Nginx(config::NginxSettings { http_port: Some(80), ..Default::default() })),
        "node" => ("Application Node.js", ServiceSettings::Node(Default::default())),
        "postgres" => ("PostgreSQL", ServiceSettings::Postgres(Default::default())),
        _ => return Err(AppError::Invalid(format!("type de service inconnu : {kind}"))),
    };
    Ok(ServiceConfig {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.into(),
        enabled: true,
        auto_start: false,
        start_order: 0,
        depends_on: vec![],
        health: Default::default(),
        stop_timeout_secs: if kind.starts_with("fourd") { 120 } else { 30 },
        start_timeout_secs: if kind.starts_with("fourd") { 180 } else { 60 },
        system_service: None,
        settings,
    })
}

#[tauri::command(async)]
pub fn validate_service(m: M, service: ServiceConfig) -> Validation {
    m.validate(&service)
}

#[tauri::command(async)]
pub fn service_details(m: M, id: String) -> AppResult<ServiceDetails> {
    m.details(&id)
}

#[tauri::command(async)]
pub fn start_service(m: M, id: String) -> AppResult<()> {
    m.inner().start(&id)
}

#[tauri::command(async)]
pub fn stop_service(m: M, id: String) -> AppResult<()> {
    m.inner().stop(&id)
}

#[tauri::command(async)]
pub fn restart_service(m: M, id: String) -> AppResult<()> {
    m.inner().restart(&id)
}

#[tauri::command(async)]
pub fn force_stop_service(m: M, id: String, confirmed: bool) -> AppResult<()> {
    m.inner().force_stop(&id, confirmed)
}

#[tauri::command(async)]
pub fn reload_service(m: M, id: String) -> AppResult<CommandOutput> {
    m.inner().reload(&id)
}

#[tauri::command(async)]
pub fn test_service_config(m: M, id: String) -> AppResult<CommandOutput> {
    m.test_config(&id)
}

#[tauri::command(async)]
pub fn start_all(m: M) -> AppResult<()> {
    m.inner().start_all(false)
}

#[tauri::command(async)]
pub fn stop_all(m: M) -> AppResult<()> {
    m.inner().stop_all(false)
}

#[tauri::command(async)]
pub fn restart_all(m: M) -> AppResult<()> {
    m.inner().restart_all()
}

#[tauri::command(async)]
pub fn list_ports(m: M) -> Vec<PortEntry> {
    m.ports()
}

#[tauri::command(async)]
pub fn check_port(m: M, port: u16) -> Vec<PortEntry> {
    m.check_port(port)
}

#[tauri::command(async)]
pub fn get_logs(m: M, filter: LogFilter) -> Vec<LogLine> {
    m.logs.query(&filter)
}

#[tauri::command(async)]
pub fn clear_logs(m: M, service_id: Option<String>) {
    m.logs.clear(service_id.as_deref());
}

#[tauri::command(async)]
pub fn export_logs(m: M, path: String, filter: LogFilter) -> AppResult<usize> {
    let lines = m.logs.query(&LogFilter { limit: None, ..filter });
    let cfg = m.config.read().clone();
    let mut out = String::new();
    for l in &lines {
        let name = cfg.service(&l.service_id).map(|s| s.name.as_str()).unwrap_or(&l.service_id);
        out.push_str(&format!("{} [{:?}] {} ({}) {}\n", l.ts, l.level, name, l.source, l.text));
    }
    std::fs::write(&path, out)?;
    Ok(lines.len())
}

#[tauri::command(async)]
pub fn rotate_logs(m: M, service_id: Option<String>) -> usize {
    m.rotate_captures(true, service_id.as_deref())
}

#[tauri::command(async)]
pub fn get_events(m: M) -> Vec<Event> {
    m.events()
}

#[tauri::command(async)]
pub fn clear_events(m: M) {
    m.clear_events()
}

fn open_http_url(app: &AppHandle, url: &str) -> AppResult<()> {
    if !(url.starts_with("http://") || url.starts_with("https://")) || url.contains(char::is_whitespace) {
        return Err(AppError::Invalid("seules les URL http:// et https:// peuvent être ouvertes".into()));
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_url(url, None::<&str>).map_err(|e| AppError::Process(e.to_string()))
}

#[tauri::command(async)]
pub fn open_service_url(app: AppHandle, m: M, id: String, https: bool) -> AppResult<()> {
    let url = m.web_url(&id, https)?;
    open_http_url(&app, &url)
}

#[tauri::command(async)]
pub fn open_service_folder(m: M, id: String, key: String) -> AppResult<()> {
    m.open_folder(&id, &key)
}

#[tauri::command(async)]
pub fn open_config_file(m: M, id: String) -> AppResult<()> {
    m.open_config_file(&id)
}

#[tauri::command(async)]
pub fn open_data_dir(m: M) -> AppResult<()> {
    platform::open_path(m.data_dir())
}

#[tauri::command(async)]
pub fn set_secret(m: M, id: String, password: String) -> AppResult<()> {
    let s = m.config.read().service(&id).cloned().ok_or_else(|| AppError::NotFound(id.clone()))?;
    secrets::set_password(&id, &password)?;
    m.event(
        Some(&s),
        "info",
        if password.is_empty() { "Mot de passe supprimé du trousseau" } else { "Mot de passe enregistré dans le trousseau du système" },
    );
    Ok(())
}

#[tauri::command(async)]
pub fn has_secret(id: String) -> bool {
    secrets::has_password(&id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbTestResult {
    pub ready: Option<CommandOutput>,
    pub connection: Option<CommandOutput>,
}

#[tauri::command(async)]
pub fn test_db_connection(m: M, id: String) -> AppResult<DbTestResult> {
    let s = m.config.read().service(&id).cloned().ok_or_else(|| AppError::NotFound(id.clone()))?;
    let ServiceSettings::Postgres(pg) = &s.settings else {
        return Err(AppError::Invalid("ce service n'est pas PostgreSQL".into()));
    };
    let a = PostgresAdapter(pg);
    let run = |c: services::NativeCmd| -> Option<CommandOutput> {
        platform::run_with_timeout(c.to_command(), Duration::from_secs(15))
            .ok()
            .map(|o| CommandOutput { success: o.status.success(), output: platform::output_text(&o) })
    };
    let ready = a.isready_cmd().and_then(run);
    let pw = secrets::get_password(&id)?;
    let connection = run(a.psql_test_cmd(pw)?);
    Ok(DbTestResult { ready, connection })
}

/// État de l'agent launchd d'un service 4D en mode « service » (macOS ; `null` sinon).
#[tauri::command(async)]
pub fn agent_status(m: M, id: String) -> AppResult<Option<crate::manager::AgentStatus>> {
    m.agent_status(&id)
}

/// Services Windows créés par 4D Server (Fichier → Enregistrer l'application comme un Service).
#[tauri::command(async)]
pub fn list_4d_windows_services() -> Vec<Suggestion> {
    platform::list_4d_services().into_iter().map(|(name, display)| Suggestion { label: display, path: name }).collect()
}

#[tauri::command(async)]
pub fn detect_paths(kind: String) -> Vec<Suggestion> {
    detect::suggestions(&kind)
}

#[tauri::command(async)]
pub fn resolve_app_version(path: String) -> Option<String> {
    let p = PathBuf::from(path);
    if !p.exists() {
        return None;
    }
    platform::file_version(&p)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: String,
    pub os: String,
    pub arch: String,
}

#[tauri::command(async)]
pub fn app_info(app: AppHandle, m: M) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: m.data_dir().to_string_lossy().to_string(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
    }
}

// ---------------------------------------------------------------------------
// Mises à jour de l'application (paquets signés, clé publique dans tauri.conf.json)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    pub notes: Option<String>,
    pub date: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

fn update_error(e: tauri_plugin_updater::Error) -> AppError {
    AppError::Process(format!("mise à jour : {e}"))
}

async fn find_update(app: &AppHandle) -> AppResult<Option<tauri_plugin_updater::Update>> {
    use tauri_plugin_updater::UpdaterExt;
    app.updater().map_err(update_error)?.check().await.map_err(update_error)
}

/// Interroge le serveur de mises à jour. `None` : l'application est à jour.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> AppResult<Option<UpdateInfo>> {
    Ok(find_update(&app).await?.map(|u| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        notes: u.body.clone().filter(|b| !b.trim().is_empty()),
        date: u.date.and_then(|d| chrono::DateTime::from_timestamp(d.unix_timestamp(), 0)).map(|d| d.to_rfc3339()),
    }))
}

/// Télécharge, vérifie la signature, installe puis redémarre l'application.
/// Les services ne sont arrêtés que si l'option « Arrêter les services en quittant » est active.
#[tauri::command]
pub async fn install_update(app: AppHandle, m: State<'_, Arc<Manager>>) -> AppResult<()> {
    use tauri::Emitter;
    use tauri_plugin_updater::UpdaterExt;
    let m = m.inner().clone();
    let before_exit = m.clone();
    let update = app
        .updater_builder()
        // Windows : l'installeur NSIS est lancé puis le processus quitte via `std::process::exit`.
        .on_before_exit(move || before_exit.shutdown())
        .build()
        .map_err(update_error)?
        .check()
        .await
        .map_err(update_error)?
        .ok_or_else(|| AppError::Invalid("Aucune mise à jour disponible".into()))?;
    m.event(None, "info", format!("Installation de la mise à jour {}", update.version));
    let mut downloaded = 0u64;
    let emitter = app.clone();
    update
        .download_and_install(
            |chunk, total| {
                downloaded += chunk as u64;
                let _ = emitter.emit("update-progress", UpdateProgress { downloaded, total });
            },
            || {},
        )
        .await
        .map_err(update_error)?;
    m.shutdown();
    app.restart()
}
