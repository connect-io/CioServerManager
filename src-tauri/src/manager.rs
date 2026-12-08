//! Orchestrateur : état d'exécution des services, surveillance, démarrage/arrêt,
//! dépendances, conflits de ports, historique des événements.

use crate::config::{AppConfig, ConfigStore, HealthKind, ServiceConfig, ServiceSettings};
use crate::error::{AppError, AppResult};
use crate::health::{self, Health, HealthResult};
use crate::logs::{self, LogHub, LogLevel};
use crate::platform::{self, SystemAction};
use crate::services::{self, Ctx, Identity, LaunchSpec, PortSpec, StopMethod};
use crate::sysmon::{ListeningSocket, Snapshot, SysMonitor};
use chrono::{DateTime, Local, TimeZone};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_EVENTS: usize = 1000;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Stopped,
    Starting,
    Running,
    Stopping,
    Error,
}

#[derive(Debug, Clone)]
struct Runtime {
    status: Status,
    pid: Option<u32>,
    pid_start: Option<u64>,
    /// Lancé par l'application (session courante ou précédente).
    owned: bool,
    identity: Option<String>,
    started_at: Option<DateTime<Local>>,
    last_error: Option<String>,
    deadline: Option<Instant>,
    /// Démarrage en arrière-plan (nginx/pg_ctl) : le vrai PID est recherché après la sortie du lanceur.
    awaiting_daemon: bool,
    can_force: bool,
    restart_count: u32,
    alive_since: Option<Instant>,
    unverified: Vec<UnverifiedProc>,
    /// PID du lanceur terminé (nginx/pg_ctl) : jamais adopté, même s'il figure encore dans un instantané.
    exited_launcher: Option<u32>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            status: Status::Stopped,
            pid: None,
            pid_start: None,
            owned: false,
            identity: None,
            started_at: None,
            last_error: None,
            deadline: None,
            awaiting_daemon: false,
            can_force: false,
            restart_count: 0,
            alive_since: None,
            unverified: vec![],
            exited_launcher: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnverifiedProc {
    pub pid: u32,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortState {
    pub label: String,
    pub port: u16,
    pub open: bool,
    /// Ouvert par le service lui-même.
    pub owned_by_service: bool,
    pub owner_pid: Option<u32>,
    pub owner_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceView {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub kind_label: String,
    pub enabled: bool,
    pub module_enabled: bool,
    pub auto_start: bool,
    pub start_order: i32,
    pub depends_on: Vec<String>,
    pub status: Status,
    pub health: HealthResult,
    pub health_configured: bool,
    pub pid: Option<u32>,
    pub process_count: usize,
    pub owned: bool,
    pub external: bool,
    pub identity: Option<String>,
    pub unverified: Vec<UnverifiedProc>,
    pub configured_ports: Vec<PortState>,
    pub open_ports: Vec<ListeningSocket>,
    pub listen_ips: Vec<String>,
    pub uptime_secs: Option<u64>,
    /// % de la capacité totale de la machine.
    pub cpu: f32,
    pub memory: u64,
    pub last_started_at: Option<String>,
    pub last_error: Option<String>,
    pub can_force_stop: bool,
    pub can_reload: bool,
    pub can_test: bool,
    pub web_url: Option<String>,
    pub web_url_https: Option<String>,
    pub system_service: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub cpu: f32,
    pub memory: u64,
    pub running: usize,
    pub operational: usize,
    pub errors: usize,
    pub total: usize,
    pub machine_memory: u64,
    pub cpu_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub services: Vec<ServiceView>,
    pub totals: Totals,
    pub conflicts: Vec<PortConflict>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortConflict {
    pub port: u16,
    /// « duplicate » (plusieurs services configurés) ou « occupied » (processus étranger).
    pub kind: String,
    pub services: Vec<String>,
    pub owner_pid: Option<u32>,
    pub owner_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortEntry {
    pub protocol: String,
    pub ip: String,
    pub port: u16,
    pub pid: Option<u32>,
    pub process_name: Option<String>,
    pub process_path: Option<String>,
    pub service_id: Option<String>,
    pub service_name: Option<String>,
    pub configured_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub seq: u64,
    pub ts: String,
    pub service_id: Option<String>,
    pub service_name: Option<String>,
    /// info | success | warn | error
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PersistedRuntime {
    pid: u32,
    pid_start: u64,
    started_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandOutput {
    pub success: bool,
    pub output: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDetails {
    pub version: Option<String>,
    pub folders: Vec<(String, String)>,
    pub config_file: Option<String>,
    pub log_files: Vec<(String, String)>,
    pub validation: services::Validation,
    pub launch_preview: Option<String>,
}

/// Fonction de rappel vers l'interface (événements Tauri, notifications).
pub trait Notifier: Send + Sync {
    fn emit_overview(&self, o: &Overview);
    fn emit_logs(&self, lines: &[logs::LogLine]);
    fn emit_event(&self, e: &Event);
    fn notify(&self, title: &str, body: &str);
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub label: String,
    pub path: String,
    pub installed: bool,
    pub loaded: bool,
    pub pid: Option<u32>,
}

/// Clé du cache d'identification : (id du service, PID, heure de démarrage du processus).
type IdentKey = (String, u32, u64);

pub struct Manager {
    pub store: ConfigStore,
    pub config: RwLock<AppConfig>,
    runtime: Mutex<HashMap<String, Runtime>>,
    children: Mutex<HashMap<String, Child>>,
    snapshot: RwLock<Arc<Snapshot>>,
    sysmon: Mutex<SysMonitor>,
    pub logs: LogHub,
    events: Mutex<VecDeque<Event>>,
    event_seq: AtomicU64,
    health: Mutex<HashMap<String, HealthResult>>,
    health_due: Mutex<HashMap<String, Instant>>,
    health_running: Mutex<HashSet<String>>,
    ident_cache: Mutex<HashMap<IdentKey, (Identity, Instant)>>,
    versions: Mutex<HashMap<String, (Instant, Option<String>)>>,
    data_dir: PathBuf,
    notifier: RwLock<Option<Arc<dyn Notifier>>>,
    last_overview: RwLock<Option<Overview>>,
    pub shutting_down: AtomicBool,
    /// Synchronise les agents launchd avec la configuration (désactivé dans les tests).
    pub manage_agents: AtomicBool,
}

impl Manager {
    pub fn new(data_dir: PathBuf) -> Arc<Self> {
        let store = ConfigStore::new(data_dir.clone());
        let config = store.load();
        let m = Arc::new(Self {
            store,
            config: RwLock::new(config),
            runtime: Mutex::new(HashMap::new()),
            children: Mutex::new(HashMap::new()),
            snapshot: RwLock::new(Arc::new(Snapshot::default())),
            sysmon: Mutex::new(SysMonitor::new()),
            logs: LogHub::new(),
            events: Mutex::new(VecDeque::new()),
            event_seq: AtomicU64::new(0),
            health: Mutex::new(HashMap::new()),
            health_due: Mutex::new(HashMap::new()),
            health_running: Mutex::new(HashSet::new()),
            ident_cache: Mutex::new(HashMap::new()),
            versions: Mutex::new(HashMap::new()),
            data_dir,
            notifier: RwLock::new(None),
            last_overview: RwLock::new(None),
            shutting_down: AtomicBool::new(false),
            manage_agents: AtomicBool::new(false),
        });
        m.load_events();
        m.restore_runtime();
        m
    }

    pub fn set_notifier(&self, n: Arc<dyn Notifier>) {
        *self.notifier.write() = Some(n);
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn capture_dir(&self, id: &str) -> PathBuf {
        self.data_dir.join("logs").join(sanitize_id(id))
    }

    fn cfg(&self) -> AppConfig {
        self.config.read().clone()
    }

    fn service_cfg(&self, id: &str) -> AppResult<ServiceConfig> {
        self.config.read().service(id).cloned().ok_or_else(|| AppError::NotFound(id.to_string()))
    }

    // -----------------------------------------------------------------------
    // Événements
    // -----------------------------------------------------------------------

    fn events_file(&self) -> PathBuf {
        self.data_dir.join("events.jsonl")
    }

    fn load_events(&self) {
        let Ok(text) = fs::read_to_string(self.events_file()) else { return };
        let mut ev = self.events.lock();
        for line in text.lines().rev().take(MAX_EVENTS).collect::<Vec<_>>().into_iter().rev() {
            if let Ok(e) = serde_json::from_str::<Event>(line) {
                self.event_seq.fetch_max(e.seq, Ordering::SeqCst);
                ev.push_back(e);
            }
        }
    }

    pub fn event(&self, service: Option<&ServiceConfig>, level: &str, message: impl Into<String>) {
        let e = Event {
            seq: self.event_seq.fetch_add(1, Ordering::SeqCst) + 1,
            ts: Local::now().to_rfc3339(),
            service_id: service.map(|s| s.id.clone()),
            service_name: service.map(|s| s.name.clone()),
            level: level.into(),
            message: message.into(),
        };
        {
            let mut ev = self.events.lock();
            if ev.len() >= MAX_EVENTS {
                ev.pop_front();
            }
            ev.push_back(e.clone());
        }
        // Journal persistant (rotation simple à 2 Mo).
        let path = self.events_file();
        let _ = logs::rotate_file(&path, 2, false, 2 * 1024 * 1024);
        if let Ok(mut f) = logs::open_capture(&path) {
            use std::io::Write;
            let _ = writeln!(f, "{}", serde_json::to_string(&e).unwrap_or_default());
        }
        if let Some(s) = service {
            let lvl = match level {
                "error" => LogLevel::Error,
                "warn" => LogLevel::Warn,
                _ => LogLevel::Info,
            };
            let line = self.logs.push(&s.id, "gestionnaire", &e.message, Some(lvl));
            if let Some(n) = self.notifier.read().clone() {
                n.emit_logs(&[line]);
            }
        }
        let notify = self.config.read().general.notifications;
        if let Some(n) = self.notifier.read().clone() {
            n.emit_event(&e);
            if notify && (level == "error" || level == "warn" || level == "success") {
                let title = service.map(|s| s.name.clone()).unwrap_or_else(|| "CIO Server Manager".into());
                n.notify(&title, &e.message);
            }
        }
    }

    pub fn events(&self) -> Vec<Event> {
        self.events.lock().iter().cloned().collect()
    }

    pub fn clear_events(&self) {
        self.events.lock().clear();
        let _ = fs::remove_file(self.events_file());
    }

    // -----------------------------------------------------------------------
    // Persistance de l'état d'exécution (ré-adoption après redémarrage de l'application)
    // -----------------------------------------------------------------------

    fn runtime_file(&self) -> PathBuf {
        self.data_dir.join("runtime.json")
    }

    fn persist_runtime(&self) {
        let rt = self.runtime.lock();
        let map: HashMap<String, PersistedRuntime> = rt
            .iter()
            .filter(|(_, r)| r.owned && r.pid.is_some() && r.pid_start.is_some())
            .map(|(id, r)| {
                (
                    id.clone(),
                    PersistedRuntime {
                        pid: r.pid.unwrap(),
                        pid_start: r.pid_start.unwrap(),
                        started_at: r.started_at.map(|d| d.to_rfc3339()),
                    },
                )
            })
            .collect();
        drop(rt);
        if let Ok(text) = serde_json::to_vec_pretty(&map) {
            let _ = fs::create_dir_all(&self.data_dir);
            let _ = fs::write(self.runtime_file(), text);
        }
    }

    fn restore_runtime(&self) {
        let Ok(text) = fs::read_to_string(self.runtime_file()) else { return };
        let Ok(map) = serde_json::from_str::<HashMap<String, PersistedRuntime>>(&text) else { return };
        let mut sm = self.sysmon.lock();
        let mut rt = self.runtime.lock();
        for (id, p) in map {
            if let Some(info) = sm.refresh_pid(p.pid) {
                if info.start_time == p.pid_start {
                    rt.insert(
                        id,
                        Runtime {
                            status: Status::Running,
                            pid: Some(p.pid),
                            pid_start: Some(p.pid_start),
                            owned: true,
                            identity: Some("lancé par l'application (session précédente)".into()),
                            started_at: p.started_at.and_then(|s| DateTime::parse_from_rfc3339(&s).ok()).map(|d| d.with_timezone(&Local)),
                            alive_since: Some(Instant::now()),
                            ..Default::default()
                        },
                    );
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Configuration
    // -----------------------------------------------------------------------

    pub fn save_config(&self, mut cfg: AppConfig) -> AppResult<AppConfig> {
        cfg.normalize();
        // Détection des cycles de dépendances.
        for p in cfg.profiles.values() {
            if let Some(cycle) = dependency_cycle(&p.services) {
                return Err(AppError::Invalid(format!("dépendance circulaire : {cycle}")));
            }
        }
        self.store.save(&cfg)?;
        let old_ids: HashSet<String> = self.config.read().services().iter().map(|s| s.id.clone()).collect();
        *self.config.write() = cfg.clone();
        self.ident_cache.lock().clear();
        self.versions.lock().clear();
        self.health_due.lock().clear();
        let new_ids: HashSet<String> = cfg.services().iter().map(|s| s.id.clone()).collect();
        for gone in old_ids.difference(&new_ids) {
            self.logs.remove_service(gone);
            let mut rt = self.runtime.lock();
            if let Some(r) = rt.get(gone) {
                if r.pid.is_none() {
                    rt.remove(gone);
                }
            }
        }
        self.reconcile_agents();
        Ok(cfg)
    }

    /// 4D en mode « service » (macOS) : installe ou met à jour l'agent launchd de chaque service
    /// actif du profil, et supprime les agents devenus inutiles (sauf si 4D tourne encore).
    pub fn reconcile_agents(&self) {
        #[cfg(target_os = "macos")]
        if self.manage_agents.load(Ordering::SeqCst) {
            let cfg = self.cfg();
            let mut wanted = HashSet::new();
            for s in cfg.services().iter().filter(|s| s.enabled) {
                let Some(label) = s.managed_agent_label() else { continue };
                wanted.insert(label.clone());
                match self.write_agent_for(s, &label) {
                    Ok(true) => self.event(Some(s), "info", format!("Agent launchd installé ou mis à jour ({label})")),
                    Ok(false) => {}
                    Err(e) => self.event(Some(s), "warn", format!("Agent launchd non installé : {e}")),
                }
            }
            for label in platform::installed_agents(crate::config::AGENT_LABEL_PREFIX) {
                if wanted.contains(&label) {
                    continue;
                }
                match platform::agent_remove(&label) {
                    Ok(()) => self.event(None, "info", format!("Agent launchd supprimé ({label})")),
                    Err(e) => self.event(None, "warn", format!("Agent launchd conservé : {e}")),
                }
            }
        }
    }

    /// Écrit l'agent launchd d'un service 4D à partir de la ligne de commande documentée.
    #[cfg(target_os = "macos")]
    fn write_agent_for(&self, s: &ServiceConfig, label: &str) -> AppResult<bool> {
        let ServiceSettings::FourD(f) = &s.settings else { return Err(AppError::Invalid("service non 4D".into())) };
        let capture_dir = self.capture_dir(&s.id);
        std::fs::create_dir_all(&capture_dir)?;
        let ctx = Ctx { id: &s.id, capture_dir: &capture_dir };
        let spec = services::adapter(s).launch(&ctx)?;
        let (out, err) = services::capture_files(&ctx);
        let xml = platform::agent_plist(&platform::AgentSpec {
            label,
            program: &spec.program,
            args: &spec.args,
            cwd: spec.cwd.as_deref(),
            stdout: &out,
            stderr: &err,
            run_at_login: f.service.run_at_login,
            restart_on_crash: f.service.restart_on_crash,
            exit_timeout_secs: s.stop_timeout_secs,
        })?;
        let changed = platform::write_agent(label, &xml)?;
        // Nouvelle définition : launchd la relira au prochain chargement (si 4D ne tourne pas).
        if changed && platform::agent_state(label).1.is_none() {
            platform::agent_unload(label)?;
        }
        Ok(changed)
    }

    /// État de l'agent launchd d'un service 4D en mode « service » (macOS).
    pub fn agent_status(&self, id: &str) -> AppResult<Option<AgentStatus>> {
        let s = self.service_cfg(id)?;
        let Some(label) = s.managed_agent_label() else { return Ok(None) };
        #[cfg(target_os = "macos")]
        {
            let path = platform::agent_plist_path(&label);
            let (loaded, pid) = platform::agent_state(&label);
            Ok(Some(AgentStatus { installed: path.exists(), path: path.to_string_lossy().into(), label, loaded, pid }))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = label;
            Ok(None)
        }
    }

    // -----------------------------------------------------------------------
    // Surveillance
    // -----------------------------------------------------------------------

    /// Boucle principale de surveillance (thread dédié).
    pub fn run_monitor(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::Builder::new()
            .name("usm-monitor".into())
            .spawn(move || loop {
                if me.shutting_down.load(Ordering::SeqCst) {
                    break;
                }
                let interval = me.config.read().general.monitor_interval_ms;
                me.tick();
                std::thread::sleep(Duration::from_millis(interval));
            })
            .expect("thread de surveillance");

        let me = self.clone();
        std::thread::Builder::new()
            .name("usm-logs".into())
            .spawn(move || {
                let mut last_rotate = Instant::now();
                loop {
                    if me.shutting_down.load(Ordering::SeqCst) {
                        break;
                    }
                    let lines = me.logs.poll();
                    if !lines.is_empty() {
                        if let Some(n) = me.notifier.read().clone() {
                            n.emit_logs(&lines);
                        }
                    }
                    if last_rotate.elapsed() > Duration::from_secs(30) {
                        last_rotate = Instant::now();
                        me.rotate_captures(false, None);
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            })
            .expect("thread des logs");
    }

    /// Rotation des fichiers de capture (stdout/stderr) gérés par l'application.
    pub fn rotate_captures(&self, force: bool, only: Option<&str>) -> usize {
        let g = self.config.read().general.clone();
        let ids: Vec<String> = self.config.read().services().iter().map(|s| s.id.clone()).collect();
        let mut n = 0;
        for id in ids.iter().filter(|i| only.map(|o| o == i.as_str()).unwrap_or(true)) {
            let dir = self.capture_dir(id);
            for f in ["stdout.log", "stderr.log", "postgresql.log"] {
                if let Ok(true) = logs::rotate_file(&dir.join(f), g.log_rotate_keep, force, g.log_rotate_size_mb * 1024 * 1024) {
                    n += 1;
                }
            }
        }
        n
    }

    pub fn tick(self: &Arc<Self>) {
        let snap = Arc::new(self.sysmon.lock().refresh());
        *self.snapshot.write() = snap.clone();
        let cfg = self.cfg();
        let mut changed_runtime = false;

        // 1. Processus lancés par l'application dans cette session.
        let mut exits: Vec<(String, std::process::ExitStatus)> = vec![];
        {
            let mut ch = self.children.lock();
            ch.retain(|id, c| match c.try_wait() {
                Ok(Some(st)) => {
                    exits.push((id.clone(), st));
                    false
                }
                Ok(None) => true,
                Err(_) => false,
            });
        }
        for (id, st) in exits {
            if let Some(s) = cfg.service(&id) {
                self.on_child_exit(s, st);
                changed_runtime = true;
            }
        }

        // 2. Mise à jour de chaque service.
        for s in cfg.services() {
            if !cfg.module_enabled(s) {
                continue;
            }
            if self.update_service(s, &snap) {
                changed_runtime = true;
            }
        }
        if changed_runtime {
            self.persist_runtime();
        }

        // 3. Vérifications de disponibilité, suivi des logs.
        for s in cfg.services() {
            if cfg.module_enabled(s) {
                self.schedule_health(s);
                let ctx = Ctx { id: &s.id, capture_dir: &self.capture_dir(&s.id) };
                let files = services::adapter(s).log_files(&ctx);
                self.logs.set_files(&s.id, files);
            }
        }

        let o = self.build_overview(&cfg, &snap);
        *self.last_overview.write() = Some(o.clone());
        if let Some(n) = self.notifier.read().clone() {
            n.emit_overview(&o);
        }
    }

    fn on_child_exit(self: &Arc<Self>, s: &ServiceConfig, st: std::process::ExitStatus) {
        let code = st.code().map(|c| c.to_string()).unwrap_or_else(|| "signal".into());
        let mut rt = self.runtime.lock();
        let r = rt.entry(s.id.clone()).or_default();
        if r.awaiting_daemon && st.success() {
            // Le lanceur (nginx/pg_ctl) a terminé : le serveur tourne en arrière-plan.
            r.exited_launcher = r.pid;
            r.pid = None;
            r.pid_start = None;
            return;
        }
        let was = r.status;
        r.pid = None;
        r.pid_start = None;
        r.alive_since = None;
        r.awaiting_daemon = false;
        match was {
            Status::Stopping | Status::Stopped => {
                r.status = Status::Stopped;
                r.can_force = false;
                r.deadline = None;
                drop(rt);
                self.event(Some(s), "success", format!("Service arrêté (code de sortie {code})"));
            }
            _ => {
                let tail = self.stderr_tail(&s.id);
                let msg = if was == Status::Starting {
                    format!("Échec du démarrage (code de sortie {code}){tail}")
                } else {
                    format!("Le processus s'est arrêté de façon inattendue (code de sortie {code}){tail}")
                };
                r.status = Status::Error;
                r.last_error = Some(msg.clone());
                r.deadline = None;
                let restart = match &s.settings {
                    ServiceSettings::Node(n) => n.restart_on_crash && was == Status::Running && r.restart_count < n.max_restarts,
                    _ => false,
                };
                if restart {
                    r.restart_count += 1;
                }
                let count = r.restart_count;
                drop(rt);
                self.event(Some(s), "error", msg);
                if restart {
                    self.event(Some(s), "warn", format!("Redémarrage automatique après plantage (tentative {count})"));
                    let me = self.clone();
                    let id = s.id.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(2));
                        if let Err(e) = me.start_inner(&id, true) {
                            if let Ok(s) = me.service_cfg(&id) {
                                me.event(Some(&s), "error", format!("Redémarrage automatique impossible : {e}"));
                            }
                        }
                    });
                }
            }
        }
    }

    fn stderr_tail(&self, id: &str) -> String {
        let p = self.capture_dir(id).join("stderr.log");
        let Ok(text) = fs::read_to_string(p) else { return String::new() };
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("===")).collect();
        match lines.last() {
            Some(l) => format!(" — {}", l.chars().take(300).collect::<String>()),
            None => String::new(),
        }
    }

    /// Identifie un processus pour un service (avec cache par PID + heure de démarrage).
    fn identify_cached(&self, s: &ServiceConfig, pid: u32, snap: &Snapshot) -> Identity {
        let Some(p) = snap.procs.get(&pid) else { return Identity::None };
        let key = (s.id.clone(), pid, p.start_time);
        // Les résultats « probables » peuvent évoluer (port ouvert, fichier PID écrit) : courte validité.
        if let Some((i, t)) = self.ident_cache.lock().get(&key) {
            if !matches!(i, Identity::Probable(_)) || t.elapsed() < Duration::from_secs(8) {
                return i.clone();
            }
        }
        let i = services::adapter(s).identify(p, snap);
        let mut c = self.ident_cache.lock();
        if c.len() > 5000 {
            c.clear();
        }
        c.insert(key, (i.clone(), Instant::now()));
        i
    }

    /// Met à jour l'état d'un service. Retourne vrai si l'état persistant a changé.
    fn update_service(self: &Arc<Self>, s: &ServiceConfig, snap: &Snapshot) -> bool {
        let mut rt_all = self.runtime.lock();
        let r = rt_all.entry(s.id.clone()).or_default();
        let mut changed = false;
        let mut events: Vec<(&str, String)> = vec![];

        // PID connu : toujours vivant et identique ?
        if let Some(pid) = r.pid {
            let alive = snap.procs.get(&pid).map(|p| Some(p.start_time) == r.pid_start || r.pid_start.is_none()).unwrap_or(false)
                && !platform::is_zombie(pid);
            if !alive && !self.children.lock().contains_key(&s.id) {
                let was = r.status;
                r.pid = None;
                r.pid_start = None;
                r.alive_since = None;
                changed = true;
                match was {
                    Status::Stopping => {
                        r.status = Status::Stopped;
                        r.can_force = false;
                        r.deadline = None;
                        events.push(("success", "Service arrêté".into()));
                    }
                    _ if r.awaiting_daemon => {}
                    Status::Starting | Status::Running => {
                        if r.owned {
                            r.status = Status::Error;
                            let msg = "Le processus s'est arrêté de façon inattendue".to_string();
                            r.last_error = Some(msg.clone());
                            events.push(("error", msg));
                        } else {
                            r.status = Status::Stopped;
                            events.push(("info", "Instance externe arrêtée".into()));
                        }
                    }
                    _ => {}
                }
            }
        }

        // Recherche d'une instance (fichier PID, puis analyse des processus).
        if r.pid.is_none() {
            let adapter = services::adapter(s);
            let mut found: Option<(u32, String)> = None;
            let skip = r.exited_launcher;
            if let Some(hint) = adapter.pid_hint() {
                if snap.procs.contains_key(&hint) && Some(hint) != skip && !platform::is_zombie(hint) {
                    if let Identity::Certain(why) = self.identify_cached(s, hint, snap) {
                        found = Some((hint, why));
                    }
                }
            }
            let mut unverified = vec![];
            if found.is_none() {
                for (pid, p) in &snap.procs {
                    if Some(*pid) == skip {
                        continue;
                    }
                    match self.identify_cached(s, *pid, snap) {
                        // Un zombie (terminé, non récupéré) n'est jamais adopté.
                        Identity::Certain(_) if platform::is_zombie(*pid) => {}
                        Identity::Certain(why) => {
                            found = Some((*pid, why));
                            break;
                        }
                        Identity::Probable(why) => unverified.push(UnverifiedProc { pid: *pid, name: p.name.clone(), reason: why }),
                        Identity::None => {}
                    }
                }
            }
            r.unverified = unverified;
            if let Some((pid, why)) = found {
                let p = &snap.procs[&pid];
                r.pid = Some(pid);
                r.pid_start = Some(p.start_time);
                r.identity = Some(why);
                r.alive_since = Some(Instant::now());
                changed = true;
                if r.awaiting_daemon {
                    // Serveur passé en arrière-plan après un lancement par l'application.
                    r.owned = true;
                    r.awaiting_daemon = false;
                } else if r.status != Status::Starting {
                    r.owned = false;
                    r.status = Status::Running;
                    r.started_at = Local.timestamp_opt(p.start_time as i64, 0).single();
                    events.push(("info", format!("Instance détectée (démarrée en dehors de l'application, PID {pid})")));
                }
            }
        } else {
            r.unverified.clear();
        }

        // Transitions temporisées.
        let now = Instant::now();
        let health = self.health.lock().get(&s.id).cloned();
        match r.status {
            Status::Starting => {
                let alive_for = r.alive_since.map(|t| now.duration_since(t)).unwrap_or_default();
                let health_kind = effective_health(s).map(|(k, _)| k);
                let healthy = health.as_ref().map(|h| h.health == Health::Healthy).unwrap_or(false);
                if r.pid.is_some() && (healthy || (health_kind.is_none() && alive_for > Duration::from_secs(2))) {
                    r.status = Status::Running;
                    r.deadline = None;
                    r.last_error = None;
                    events
                        .push(("success", if healthy { "Service démarré et opérationnel".into() } else { "Service démarré".to_string() }));
                } else if r.deadline.map(|d| now > d).unwrap_or(false) {
                    r.deadline = None;
                    if r.pid.is_some() {
                        r.status = Status::Running;
                        events.push(("warn", "Service démarré mais la vérification de disponibilité échoue".into()));
                    } else {
                        r.status = Status::Error;
                        r.awaiting_daemon = false;
                        let msg = format!("Délai de démarrage dépassé ({} s){}", s.start_timeout_secs, self.stderr_tail(&s.id));
                        r.last_error = Some(msg.clone());
                        events.push(("error", msg));
                    }
                }
            }
            Status::Stopping => {
                if r.deadline.map(|d| now > d).unwrap_or(false) && r.pid.is_some() {
                    r.deadline = None;
                    r.status = Status::Error;
                    r.can_force = true;
                    let msg = format!("Arrêt non confirmé après {} s : un arrêt forcé peut être demandé", s.stop_timeout_secs);
                    r.last_error = Some(msg.clone());
                    events.push(("warn", msg));
                }
            }
            Status::Stopped | Status::Error => {
                if r.pid.is_some() && r.status == Status::Stopped {
                    r.status = Status::Running;
                }
            }
            Status::Running => {}
        }
        drop(rt_all);
        for (lvl, msg) in events {
            self.event(Some(s), lvl, msg);
        }
        changed
    }

    fn schedule_health(self: &Arc<Self>, s: &ServiceConfig) {
        let (status, alive) = {
            let rt = self.runtime.lock();
            rt.get(&s.id).map(|r| (r.status, r.pid.is_some())).unwrap_or((Status::Stopped, false))
        };
        let Some((kind, target)) = effective_health(s) else {
            self.health.lock().remove(&s.id);
            return;
        };
        if !alive {
            self.health.lock().insert(s.id.clone(), HealthResult::unknown());
            return;
        }
        let now = Instant::now();
        let interval = if status == Status::Starting { Duration::from_secs(1) } else { Duration::from_secs(s.health.interval_secs.max(2)) };
        {
            let mut due = self.health_due.lock();
            if due.get(&s.id).map(|d| now < *d).unwrap_or(false) {
                return;
            }
            due.insert(s.id.clone(), now + interval);
        }
        if !self.health_running.lock().insert(s.id.clone()) {
            return;
        }
        let me = self.clone();
        let id = s.id.clone();
        let timeout = Duration::from_millis(s.health.timeout_ms.clamp(200, 30_000));
        let expected = s.health.expected_status.clone();
        std::thread::spawn(move || {
            let res = match kind {
                HealthKind::Http => health::check_http(&target, timeout, &expected),
                _ => health::check_tcp(&target, timeout),
            };
            me.health.lock().insert(id.clone(), res);
            me.health_running.lock().remove(&id);
        });
    }

    fn build_overview(&self, cfg: &AppConfig, snap: &Snapshot) -> Overview {
        let rt = self.runtime.lock().clone();
        let health = self.health.lock().clone();
        let mut views = vec![];
        let mut totals = Totals {
            cpu: 0.0,
            memory: 0,
            running: 0,
            operational: 0,
            errors: 0,
            total: 0,
            machine_memory: snap.total_memory,
            cpu_count: snap.cpu_count,
        };
        // PIDs appartenant à chaque service (pour l'attribution des ports).
        let mut trees: HashMap<String, Vec<u32>> = HashMap::new();
        for s in cfg.services() {
            if let Some(pid) = rt.get(&s.id).and_then(|r| r.pid) {
                trees.insert(s.id.clone(), snap.tree(pid));
            }
        }
        for s in cfg.services() {
            let module_enabled = cfg.module_enabled(s);
            let r = rt.get(&s.id).cloned().unwrap_or_default();
            let adapter = services::adapter(s);
            let tree = trees.get(&s.id).cloned().unwrap_or_default();
            let (cpu, mem) = tree.iter().filter_map(|p| snap.procs.get(p)).fold((0f32, 0u64), |acc, p| (acc.0 + p.cpu, acc.1 + p.memory));
            let cpu = cpu / snap.cpu_count.max(1) as f32;
            let open_ports = snap.sockets_of(&tree);
            let mut listen_ips: Vec<String> = open_ports.iter().map(|s| s.ip.clone()).collect();
            listen_ips.sort();
            listen_ips.dedup();
            let configured_ports =
                adapter.configured_ports().into_iter().map(|PortSpec { label, port }| port_state(label, port, &tree, snap)).collect();
            let uptime = r.pid.and_then(|p| snap.procs.get(&p)).map(|p| {
                let now = Local::now().timestamp().max(0) as u64;
                now.saturating_sub(p.start_time)
            });
            let started = r
                .started_at
                .or_else(|| r.pid.and_then(|p| snap.procs.get(&p)).and_then(|p| Local.timestamp_opt(p.start_time as i64, 0).single()));
            let h =
                if r.pid.is_some() { health.get(&s.id).cloned().unwrap_or_else(HealthResult::unknown) } else { HealthResult::unknown() };
            if module_enabled {
                totals.total += 1;
                if r.pid.is_some() {
                    totals.running += 1;
                    totals.cpu += cpu;
                    totals.memory += mem;
                    if h.health == Health::Healthy {
                        totals.operational += 1;
                    }
                }
                if r.status == Status::Error {
                    totals.errors += 1;
                }
            }
            views.push(ServiceView {
                id: s.id.clone(),
                name: s.name.clone(),
                kind: kind_id(&s.settings).into(),
                kind_label: s.settings.kind_label().into(),
                enabled: s.enabled,
                module_enabled,
                auto_start: s.auto_start,
                start_order: s.start_order,
                depends_on: s.depends_on.clone(),
                status: r.status,
                health: h,
                health_configured: effective_health(s).is_some(),
                pid: r.pid,
                process_count: tree.len(),
                owned: r.owned,
                external: r.pid.is_some() && !r.owned,
                identity: r.identity.clone().filter(|_| r.pid.is_some()),
                unverified: r.unverified.clone(),
                configured_ports,
                open_ports,
                listen_ips,
                uptime_secs: uptime,
                cpu,
                memory: mem,
                last_started_at: started.map(|d| d.to_rfc3339()),
                last_error: r.last_error.clone(),
                can_force_stop: r.pid.is_some() && (r.can_force || r.status == Status::Stopping || r.status == Status::Error),
                can_reload: adapter.reload_command(&Ctx { id: &s.id, capture_dir: Path::new("") }).is_some(),
                can_test: adapter.test_command(&Ctx { id: &s.id, capture_dir: Path::new("") }).is_some(),
                web_url: adapter.web_url(false),
                web_url_https: adapter.web_url(true),
                system_service: s.effective_system_service().map(|b| format!("{:?} : {}", b.manager, b.name)),
            });
        }
        let conflicts = port_conflicts(cfg, snap, &trees);
        Overview { services: views, totals, conflicts, updated_at: Local::now().to_rfc3339() }
    }

    pub fn overview(&self) -> Overview {
        if let Some(o) = self.last_overview.read().clone() {
            return o;
        }
        let cfg = self.cfg();
        let snap = self.snapshot.read().clone();
        self.build_overview(&cfg, &snap)
    }

    // -----------------------------------------------------------------------
    // Ports
    // -----------------------------------------------------------------------

    pub fn ports(&self) -> Vec<PortEntry> {
        let cfg = self.cfg();
        let snap = self.snapshot.read().clone();
        let rt = self.runtime.lock().clone();
        let mut owner: HashMap<u32, (String, String)> = HashMap::new();
        for s in cfg.services() {
            if let Some(pid) = rt.get(&s.id).and_then(|r| r.pid) {
                for p in snap.tree(pid) {
                    owner.insert(p, (s.id.clone(), s.name.clone()));
                }
            }
        }
        let mut configured: HashMap<u16, Vec<String>> = HashMap::new();
        for s in cfg.services().iter().filter(|s| cfg.module_enabled(s)) {
            for p in services::adapter(s).configured_ports() {
                configured.entry(p.port).or_default().push(s.name.clone());
            }
        }
        snap.sockets
            .iter()
            .map(|so| {
                let proc_ = so.pid.and_then(|p| snap.procs.get(&p));
                let own = so.pid.and_then(|p| owner.get(&p));
                PortEntry {
                    protocol: so.protocol.into(),
                    ip: so.ip.clone(),
                    port: so.port,
                    pid: so.pid,
                    process_name: proc_.map(|p| p.name.clone()),
                    process_path: proc_.and_then(|p| p.exe.as_ref().map(|e| e.to_string_lossy().to_string())),
                    service_id: own.map(|o| o.0.clone()),
                    service_name: own.map(|o| o.1.clone()),
                    configured_by: configured.get(&so.port).cloned().unwrap_or_default(),
                }
            })
            .collect()
    }

    pub fn check_port(&self, port: u16) -> Vec<PortEntry> {
        self.ports().into_iter().filter(|p| p.port == port).collect()
    }

    // -----------------------------------------------------------------------
    // Démarrage
    // -----------------------------------------------------------------------

    pub fn start(self: &Arc<Self>, id: &str) -> AppResult<()> {
        // Dépendances d'abord (dans l'ordre), puis le service.
        let cfg = self.cfg();
        let order = start_sequence(&cfg, &[id.to_string()], true)?;
        if order.len() <= 1 {
            return self.start_inner(id, false);
        }
        let me = self.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            for sid in order {
                let running = me.status_of(&sid).map(|s| matches!(s, Status::Running | Status::Starting)).unwrap_or(false);
                if !running {
                    if let Err(e) = me.start_inner(&sid, false) {
                        if let Ok(s) = me.service_cfg(&sid) {
                            me.event(Some(&s), "error", format!("Démarrage impossible : {e}"));
                        }
                        if sid != id {
                            if let Ok(t) = me.service_cfg(&id) {
                                me.event(Some(&t), "error", "Dépendance indisponible : démarrage annulé");
                            }
                            return;
                        }
                    }
                }
                if sid != id && !me.wait_ready(&sid) {
                    if let Ok(t) = me.service_cfg(&id) {
                        me.event(Some(&t), "error", "Dépendance non opérationnelle : démarrage annulé");
                    }
                    return;
                }
            }
        });
        Ok(())
    }

    fn status_of(&self, id: &str) -> Option<Status> {
        self.runtime.lock().get(id).map(|r| r.status)
    }

    /// Attend qu'un service soit démarré (et sain si une vérification existe).
    fn wait_ready(&self, id: &str) -> bool {
        let Ok(s) = self.service_cfg(id) else { return false };
        let deadline = Instant::now() + Duration::from_secs(s.start_timeout_secs + 5);
        while Instant::now() < deadline {
            match self.status_of(id) {
                Some(Status::Running) => {
                    let healthy =
                        effective_health(&s).is_none() || self.health.lock().get(id).map(|h| h.health == Health::Healthy).unwrap_or(false);
                    if healthy {
                        return true;
                    }
                }
                Some(Status::Error) | Some(Status::Stopped) => return false,
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        false
    }

    fn wait_stopped(&self, id: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.status_of(id) {
                Some(Status::Stopped) | None => return true,
                Some(Status::Error) => {
                    if self.runtime.lock().get(id).map(|r| r.pid.is_none()).unwrap_or(true) {
                        return true;
                    }
                    if self.runtime.lock().get(id).map(|r| r.can_force).unwrap_or(false) {
                        return false;
                    }
                }
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        false
    }

    /// Vérifie que les ports configurés ne sont pas occupés par un autre processus.
    pub fn check_ports_free(&self, s: &ServiceConfig) -> AppResult<()> {
        let snap = self.snapshot.read().clone();
        let mut problems = vec![];
        for p in services::adapter(s).configured_ports() {
            if let Some(o) = snap.port_owners(p.port).into_iter().next() {
                let name = o.pid.and_then(|pid| snap.procs.get(&pid)).map(|x| x.name.clone()).unwrap_or_else(|| "processus inconnu".into());
                problems.push(format!(
                    "port {} ({}) occupé par {} (PID {})",
                    p.port,
                    p.label,
                    name,
                    o.pid.map(|x| x.to_string()).unwrap_or("?".into())
                ));
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(AppError::Invalid(format!("Conflit de ports : {}", problems.join(" ; "))))
        }
    }

    fn start_inner(self: &Arc<Self>, id: &str, auto_restart: bool) -> AppResult<()> {
        let cfg = self.cfg();
        let s = cfg.service(id).cloned().ok_or_else(|| AppError::NotFound(id.into()))?;
        if !cfg.module_enabled(&s) {
            return Err(AppError::Invalid("le module PostgreSQL est désactivé dans les paramètres généraux".into()));
        }
        if !s.enabled {
            return Err(AppError::Invalid("service désactivé".into()));
        }
        let capture_dir = self.capture_dir(id);
        let ctx = Ctx { id, capture_dir: &capture_dir };
        let adapter = services::adapter(&s);

        // Garde contre les démarrages multiples (vérification + réservation atomiques).
        {
            let mut rt = self.runtime.lock();
            let r = rt.entry(id.to_string()).or_default();
            match r.status {
                Status::Starting => return Err(AppError::Invalid("démarrage déjà en cours".into())),
                Status::Stopping => return Err(AppError::Invalid("arrêt en cours".into())),
                Status::Running if r.pid.is_some() => return Err(AppError::Invalid("le service est déjà démarré".into())),
                _ => {}
            }
            if r.pid.is_some() {
                return Err(AppError::Invalid("un processus du service est toujours actif : arrêtez-le d'abord".into()));
            }
            r.status = Status::Starting;
            r.deadline = Some(Instant::now() + Duration::from_secs(s.start_timeout_secs.max(5)));
            r.last_error = None;
            r.can_force = false;
            if !auto_restart {
                r.restart_count = 0;
            }
        }
        let fail = |me: &Arc<Self>, e: AppError| -> AppResult<()> {
            let mut rt = me.runtime.lock();
            let r = rt.entry(id.to_string()).or_default();
            r.status = Status::Error;
            r.deadline = None;
            r.last_error = Some(e.to_string());
            drop(rt);
            me.event(Some(&s), "error", format!("Démarrage impossible : {e}"));
            Err(e)
        };

        // Instance déjà présente (lancée en dehors de l'application) ?
        let snap = self.snapshot.read().clone();
        for pid in snap.procs.keys() {
            if let Identity::Certain(_) = self.identify_cached(&s, *pid, &snap) {
                let mut rt = self.runtime.lock();
                let r = rt.entry(id.to_string()).or_default();
                r.status = Status::Stopped;
                r.deadline = None;
                drop(rt);
                return Err(AppError::Invalid(format!("une instance est déjà en cours d'exécution (PID {pid})")));
            }
        }

        let v = adapter.validate(&ctx);
        if !v.ok() {
            return fail(self, AppError::Invalid(v.errors.join(" ; ")));
        }
        if let Err(e) = self.check_ports_free(&s) {
            return fail(self, e);
        }
        // Nginx : test de la configuration avant démarrage.
        if let Some(t) = adapter.test_command(&ctx) {
            match platform::run_with_timeout(t.to_command(), Duration::from_secs(20)) {
                Ok(o) if o.status.success() => {}
                Ok(o) => return fail(self, AppError::Invalid(format!("configuration invalide : {}", platform::output_text(&o)))),
                Err(e) => return fail(self, e),
            }
        }

        // 4D en mode service (macOS) : agent launchd généré à partir de la même ligne de commande.
        #[cfg(target_os = "macos")]
        if let Some(label) = s.managed_agent_label() {
            if let Err(e) = self.write_agent_for(&s, &label) {
                return fail(self, e);
            }
            self.event(Some(&s), "info", format!("Démarrage via l'agent launchd ({label})"));
            if let Err(e) = platform::agent_start(&label) {
                return fail(self, e);
            }
            self.runtime.lock().entry(id.to_string()).or_default().awaiting_daemon = true;
            return Ok(());
        }
        if let Some(b) = &s.effective_system_service() {
            self.event(Some(&s), "info", format!("Démarrage via le gestionnaire système ({})", b.name));
            let me = self.clone();
            let b = b.clone();
            let sc = s.clone();
            std::thread::spawn(move || {
                if let Err(e) = platform::system_service_control(&b, SystemAction::Start) {
                    let mut rt = me.runtime.lock();
                    let r = rt.entry(sc.id.clone()).or_default();
                    r.status = Status::Error;
                    r.last_error = Some(e.to_string());
                    drop(rt);
                    me.event(Some(&sc), "error", format!("Échec du démarrage : {e}"));
                } else {
                    me.runtime.lock().entry(sc.id.clone()).or_default().awaiting_daemon = true;
                }
            });
            return Ok(());
        }

        let spec = match adapter.launch(&ctx) {
            Ok(sp) => sp,
            Err(e) => return fail(self, e),
        };
        match self.spawn(&s, &spec, &capture_dir) {
            Ok(child) => {
                let pid = child.id();
                let pid_start = self.sysmon.lock().refresh_pid(pid).map(|p| p.start_time);
                {
                    let mut rt = self.runtime.lock();
                    let r = rt.entry(id.to_string()).or_default();
                    r.pid = Some(pid);
                    r.pid_start = pid_start;
                    r.owned = true;
                    r.identity = Some("lancé par l'application".into());
                    r.started_at = Some(Local::now());
                    r.awaiting_daemon = spec.daemonizes;
                    r.alive_since = Some(Instant::now());
                }
                self.children.lock().insert(id.to_string(), child);
                self.health_due.lock().remove(id);
                self.persist_runtime();
                self.event(Some(&s), "info", format!("Démarrage demandé (PID {pid})"));
                Ok(())
            }
            Err(e) => fail(self, e),
        }
    }

    fn spawn(&self, s: &ServiceConfig, spec: &LaunchSpec, capture_dir: &Path) -> AppResult<Child> {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args);
        if let Some(cwd) = &spec.cwd {
            cmd.current_dir(cwd);
        }
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::null());
        if spec.capture_output {
            let g = self.config.read().general.clone();
            for f in ["stdout.log", "stderr.log"] {
                let _ = logs::rotate_file(&capture_dir.join(f), g.log_rotate_keep, false, g.log_rotate_size_mb * 1024 * 1024);
            }
            let out = logs::open_capture(&capture_dir.join("stdout.log"))?;
            let err = logs::open_capture(&capture_dir.join("stderr.log"))?;
            {
                use std::io::Write;
                let header = format!(
                    "=== {} — démarrage de « {} » : {} {} ===\n",
                    Local::now().format("%Y-%m-%d %H:%M:%S"),
                    s.name,
                    spec.program.display(),
                    spec.args.iter().map(|a| quote_arg(&a.to_string_lossy())).collect::<Vec<_>>().join(" ")
                );
                let mut o2 = &out;
                let _ = o2.write_all(header.as_bytes());
            }
            cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err));
        } else {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
        platform::prepare_detached(&mut cmd, spec.gui_app);
        cmd.spawn().map_err(|e| AppError::Process(format!("impossible de lancer {} : {e}", spec.program.display())))
    }

    // -----------------------------------------------------------------------
    // Arrêt
    // -----------------------------------------------------------------------

    /// Vérifie, juste avant un arrêt, que le PID appartient bien au service.
    fn verify_identity(&self, s: &ServiceConfig) -> AppResult<(u32, Vec<u32>)> {
        let (pid, pid_start, owned) = {
            let rt = self.runtime.lock();
            let r = rt.get(&s.id).ok_or_else(|| AppError::Invalid("service non démarré".into()))?;
            (r.pid.ok_or_else(|| AppError::Invalid("aucun processus associé au service".into()))?, r.pid_start, r.owned)
        };
        let fresh = self.sysmon.lock().refresh_pid(pid).ok_or_else(|| AppError::Invalid("le processus n'existe plus".into()))?;
        if let Some(st) = pid_start {
            if fresh.start_time != st {
                return Err(AppError::Invalid(format!("le PID {pid} a été réattribué à un autre processus : arrêt refusé")));
            }
        }
        let snap = self.snapshot.read().clone();
        if !owned {
            let mut snap2 = (*snap).clone();
            snap2.procs.insert(pid, fresh.clone());
            match services::adapter(s).identify(&fresh, &snap2) {
                Identity::Certain(_) => {}
                _ => {
                    return Err(AppError::Invalid(format!(
                        "le processus {pid} n'est pas identifié avec certitude comme appartenant à ce service : arrêt refusé"
                    )))
                }
            }
        }
        let tree = snap.tree(pid);
        Ok((pid, if tree.is_empty() { vec![pid] } else { tree }))
    }

    pub fn stop(self: &Arc<Self>, id: &str) -> AppResult<()> {
        let s = self.service_cfg(id)?;
        {
            let rt = self.runtime.lock();
            if let Some(r) = rt.get(id) {
                if r.status == Status::Stopping {
                    return Err(AppError::Invalid("arrêt déjà en cours".into()));
                }
                if r.pid.is_none() {
                    drop(rt);
                    let mut rt = self.runtime.lock();
                    if let Some(r) = rt.get_mut(id) {
                        r.status = Status::Stopped;
                        r.deadline = None;
                        r.awaiting_daemon = false;
                    }
                    return Ok(());
                }
            } else {
                return Ok(());
            }
        }
        // Service lancé via un gestionnaire système. Agent launchd de 4D : arrêt propre habituel
        // (« Quitter » / URL d'arrêt), jamais un signal envoyé par launchd.
        if let Some(b) = s.effective_system_service().filter(|_| s.managed_agent_label().is_none()) {
            self.set_stopping(&s);
            let me = self.clone();
            std::thread::spawn(move || {
                if let Err(e) = platform::system_service_control(&b, SystemAction::Stop) {
                    me.event(Some(&s), "error", format!("Échec de l'arrêt : {e}"));
                }
            });
            return Ok(());
        }
        let (pid, tree) = self.verify_identity(&s)?;
        let capture_dir = self.capture_dir(id);
        let ctx = Ctx { id, capture_dir: &capture_dir };
        let method = services::adapter(&s).stop_method(&ctx)?;
        let gui = matches!(s.settings, ServiceSettings::FourD(_));
        self.set_stopping(&s);
        self.event(Some(&s), "info", format!("Arrêt propre demandé (PID {pid})"));
        let me = self.clone();
        std::thread::spawn(move || {
            let res = match method {
                StopMethod::Signal => platform::request_graceful_stop(pid, &tree, gui),
                StopMethod::Command(c) => {
                    match platform::run_with_timeout(c.to_command(), Duration::from_secs(s.stop_timeout_secs.max(5) + 5)) {
                        Ok(o) if o.status.success() => Ok(()),
                        Ok(o) => Err(AppError::Process(platform::output_text(&o))),
                        Err(e) => Err(e),
                    }
                }
                StopMethod::HttpThenSignal(url) => match health::http_get(&url, Duration::from_secs(10)) {
                    Ok(code) if code < 400 => {
                        me.event(Some(&s), "info", format!("URL d'arrêt appelée (HTTP {code})"));
                        Ok(())
                    }
                    other => {
                        let why = match other {
                            Ok(c) => format!("HTTP {c}"),
                            Err(e) => e,
                        };
                        me.event(Some(&s), "warn", format!("URL d'arrêt sans succès ({why}) : demande de fermeture au système"));
                        platform::request_graceful_stop(pid, &tree, gui)
                    }
                },
            };
            if let Err(e) = res {
                me.event(Some(&s), "error", format!("Échec de la demande d'arrêt : {e}"));
            }
        });
        Ok(())
    }

    fn set_stopping(&self, s: &ServiceConfig) {
        let mut rt = self.runtime.lock();
        let r = rt.entry(s.id.clone()).or_default();
        r.status = Status::Stopping;
        r.deadline = Some(Instant::now() + Duration::from_secs(s.stop_timeout_secs.max(3)));
        r.can_force = false;
        r.restart_count = 0;
    }

    /// Arrêt forcé : uniquement après confirmation explicite et vérification d'identité.
    pub fn force_stop(self: &Arc<Self>, id: &str, confirmed: bool) -> AppResult<()> {
        if !confirmed {
            return Err(AppError::Invalid("l'arrêt forcé nécessite une confirmation explicite".into()));
        }
        let s = self.service_cfg(id)?;
        let (pid, tree) = self.verify_identity(&s)?;
        let capture_dir = self.capture_dir(id);
        let ctx = Ctx { id, capture_dir: &capture_dir };
        self.set_stopping(&s);
        self.event(Some(&s), "warn", format!("Arrêt forcé confirmé par l'utilisateur (PID {pid})"));
        // Agent launchd : déchargé d'abord, sinon KeepAlive relancerait 4D aussitôt.
        #[cfg(target_os = "macos")]
        if let Some(label) = s.managed_agent_label() {
            if platform::agent_unload(&label).is_ok() {
                std::thread::sleep(Duration::from_secs(1));
                let alive: Vec<u32> = tree.iter().copied().filter(|p| self.sysmon.lock().refresh_pid(*p).is_some()).collect();
                if !alive.is_empty() {
                    platform::force_kill(&alive)?;
                }
                return Ok(());
            }
        }
        match services::adapter(&s).force_stop_command(&ctx) {
            Some(c) => {
                let o = platform::run_with_timeout(c.to_command(), Duration::from_secs(30))?;
                if !o.status.success() {
                    platform::force_kill(&tree)?;
                }
            }
            None => platform::force_kill(&tree)?,
        }
        Ok(())
    }

    pub fn restart(self: &Arc<Self>, id: &str) -> AppResult<()> {
        let s = self.service_cfg(id)?;
        let running = self.runtime.lock().get(id).map(|r| r.pid.is_some()).unwrap_or(false);
        if !running {
            return self.start(id);
        }
        // Validation avant l'arrêt : on ne coupe pas un service qu'on ne pourra pas relancer.
        let capture_dir = self.capture_dir(id);
        let v = services::adapter(&s).validate(&Ctx { id, capture_dir: &capture_dir });
        if !v.ok() {
            return Err(AppError::Invalid(format!("redémarrage annulé, configuration invalide : {}", v.errors.join(" ; "))));
        }
        if let Some(b) = s.effective_system_service().filter(|_| s.managed_agent_label().is_none()) {
            self.set_stopping(&s);
            let me = self.clone();
            std::thread::spawn(move || match platform::system_service_control(&b, SystemAction::Restart) {
                Ok(_) => me.event(Some(&s), "info", "Redémarrage demandé au gestionnaire système"),
                Err(e) => me.event(Some(&s), "error", format!("Échec du redémarrage : {e}")),
            });
            return Ok(());
        }
        self.stop(id)?;
        let me = self.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            if me.wait_stopped(&id, Duration::from_secs(s.stop_timeout_secs + 5)) {
                std::thread::sleep(Duration::from_millis(500));
                if let Err(e) = me.start_inner(&id, false) {
                    me.event(Some(&s), "error", format!("Redémarrage : démarrage impossible : {e}"));
                }
            } else {
                me.event(Some(&s), "error", "Redémarrage interrompu : l'arrêt n'a pas abouti");
            }
        });
        Ok(())
    }

    pub fn reload(self: &Arc<Self>, id: &str) -> AppResult<CommandOutput> {
        let s = self.service_cfg(id)?;
        let capture_dir = self.capture_dir(id);
        let ctx = Ctx { id, capture_dir: &capture_dir };
        let adapter = services::adapter(&s);
        if self.runtime.lock().get(id).and_then(|r| r.pid).is_none() {
            return Err(AppError::Invalid("le service n'est pas démarré".into()));
        }
        self.verify_identity(&s)?;
        if let Some(t) = adapter.test_command(&ctx) {
            let o = platform::run_with_timeout(t.to_command(), Duration::from_secs(20))?;
            if !o.status.success() {
                let text = platform::output_text(&o);
                self.event(Some(&s), "error", "Rechargement annulé : configuration invalide");
                return Ok(CommandOutput { success: false, output: text });
            }
        }
        let c = adapter.reload_command(&ctx).ok_or_else(|| AppError::Invalid("rechargement non pris en charge".into()))?;
        let o = platform::run_with_timeout(c.to_command(), Duration::from_secs(30))?;
        let ok = o.status.success();
        self.event(Some(&s), if ok { "success" } else { "error" }, if ok { "Configuration rechargée" } else { "Échec du rechargement" });
        Ok(CommandOutput { success: ok, output: platform::output_text(&o) })
    }

    pub fn test_config(&self, id: &str) -> AppResult<CommandOutput> {
        let s = self.service_cfg(id)?;
        let capture_dir = self.capture_dir(id);
        let ctx = Ctx { id, capture_dir: &capture_dir };
        let c =
            services::adapter(&s).test_command(&ctx).ok_or_else(|| AppError::Invalid("test de configuration non pris en charge".into()))?;
        let o = platform::run_with_timeout(c.to_command(), Duration::from_secs(20))?;
        Ok(CommandOutput { success: o.status.success(), output: platform::output_text(&o) })
    }

    // -----------------------------------------------------------------------
    // Opérations groupées
    // -----------------------------------------------------------------------

    pub fn start_all(self: &Arc<Self>, only_auto: bool) -> AppResult<()> {
        let cfg = self.cfg();
        let ids: Vec<String> = cfg
            .services()
            .iter()
            .filter(|s| s.enabled && cfg.module_enabled(s) && (!only_auto || s.auto_start))
            .map(|s| s.id.clone())
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        let order = start_sequence(&cfg, &ids, true)?;
        self.event(None, "info", format!("Démarrage groupé de {} service(s)", order.len()));
        let me = self.clone();
        std::thread::spawn(move || {
            let mut failed: HashSet<String> = HashSet::new();
            for id in order {
                let Ok(s) = me.service_cfg(&id) else { continue };
                if s.depends_on.iter().any(|d| failed.contains(d)) {
                    me.event(Some(&s), "warn", "Ignoré : une dépendance n'a pas démarré");
                    failed.insert(id);
                    continue;
                }
                let already = me.runtime.lock().get(&id).map(|r| r.pid.is_some()).unwrap_or(false);
                if !already {
                    if let Err(e) = me.start_inner(&id, false) {
                        let msg = e.to_string();
                        if !msg.contains("déjà") {
                            failed.insert(id);
                            continue;
                        }
                    }
                }
                if !me.wait_ready(&id) {
                    me.event(Some(&s), "warn", "Service non opérationnel dans le délai imparti");
                    if me.status_of(&id) != Some(Status::Running) {
                        failed.insert(id);
                    }
                }
            }
            me.event(
                None,
                if failed.is_empty() { "success" } else { "warn" },
                if failed.is_empty() {
                    "Démarrage groupé terminé".to_string()
                } else {
                    format!("Démarrage groupé terminé avec {} échec(s)", failed.len())
                },
            );
        });
        Ok(())
    }

    /// Arrêt groupé dans l'ordre inverse du démarrage. `blocking` : attend la fin (fermeture de l'application).
    pub fn stop_all(self: &Arc<Self>, blocking: bool) -> AppResult<()> {
        let cfg = self.cfg();
        let ids: Vec<String> = cfg.services().iter().filter(|s| s.enabled && cfg.module_enabled(s)).map(|s| s.id.clone()).collect();
        let mut order = start_sequence(&cfg, &ids, false)?;
        order.reverse();
        self.event(None, "info", "Arrêt groupé des services");
        let me = self.clone();
        let job = move || {
            for id in order {
                let running = me.runtime.lock().get(&id).map(|r| r.pid.is_some()).unwrap_or(false);
                if !running {
                    continue;
                }
                let Ok(s) = me.service_cfg(&id) else { continue };
                match me.stop(&id) {
                    Ok(()) => {
                        if !me.wait_stopped(&id, Duration::from_secs(s.stop_timeout_secs + 5)) {
                            me.event(Some(&s), "warn", "Arrêt non confirmé");
                        }
                    }
                    Err(e) => me.event(Some(&s), "error", format!("Arrêt impossible : {e}")),
                }
            }
            me.event(None, "info", "Arrêt groupé terminé");
        };
        if blocking {
            job();
        } else {
            std::thread::spawn(job);
        }
        Ok(())
    }

    pub fn restart_all(self: &Arc<Self>) -> AppResult<()> {
        let me = self.clone();
        std::thread::spawn(move || {
            let _ = me.stop_all(true);
            if let Err(e) = me.start_all(false) {
                me.event(None, "error", format!("Redémarrage groupé : {e}"));
            }
        });
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Informations
    // -----------------------------------------------------------------------

    pub fn validate(&self, s: &ServiceConfig) -> services::Validation {
        let capture_dir = self.capture_dir(&s.id);
        let mut v = services::adapter(s).validate(&Ctx { id: &s.id, capture_dir: &capture_dir });
        // Doublons de ports avec les autres services du profil.
        let cfg = self.cfg();
        let mine = services::adapter(s).configured_ports();
        // Les services désactivés ne peuvent pas démarrer : ils ne créent pas de conflit.
        for o in cfg.services().iter().filter(|o| o.id != s.id && o.enabled && cfg.module_enabled(o)) {
            for p in services::adapter(o).configured_ports() {
                if mine.iter().any(|m| m.port == p.port) {
                    v.warnings.push(format!("le port {} est aussi configuré pour « {} »", p.port, o.name));
                }
            }
        }
        // Port occupé par un processus étranger (si le service n'est pas démarré).
        let running = self.runtime.lock().get(&s.id).map(|r| r.pid.is_some()).unwrap_or(false);
        if !running {
            if let Err(e) = self.check_ports_free(s) {
                v.warnings.push(e.to_string());
            }
        }
        v
    }

    pub fn details(&self, id: &str) -> AppResult<ServiceDetails> {
        let s = self.service_cfg(id)?;
        let capture_dir = self.capture_dir(id);
        let ctx = Ctx { id, capture_dir: &capture_dir };
        let adapter = services::adapter(&s);
        let version = {
            let cached = self.versions.lock().get(id).cloned();
            match cached {
                Some((t, v)) if t.elapsed() < Duration::from_secs(300) => v,
                _ => {
                    let v = match &s.settings {
                        ServiceSettings::FourD(f) => services::fourd::FourDAdapter(f).effective_version(),
                        _ => adapter.version(),
                    };
                    self.versions.lock().insert(id.to_string(), (Instant::now(), v.clone()));
                    v
                }
            }
        };
        let launch_preview = adapter.launch(&ctx).ok().map(|l| {
            format!(
                "{} {}",
                quote_arg(&l.program.to_string_lossy()),
                l.args.iter().map(|a| quote_arg(&a.to_string_lossy())).collect::<Vec<_>>().join(" ")
            )
        });
        Ok(ServiceDetails {
            version,
            folders: adapter.folders().into_iter().map(|(k, p)| (k, p.to_string_lossy().to_string())).collect(),
            config_file: adapter.config_file().map(|p| p.to_string_lossy().to_string()),
            log_files: adapter.log_files(&ctx).into_iter().map(|(k, p)| (k, p.to_string_lossy().to_string())).collect(),
            validation: self.validate(&s),
            launch_preview,
        })
    }

    pub fn open_folder(&self, id: &str, key: &str) -> AppResult<()> {
        let s = self.service_cfg(id)?;
        let capture_dir = self.capture_dir(id);
        if key == "capture" {
            fs::create_dir_all(&capture_dir)?;
            return platform::open_path(&capture_dir);
        }
        let folders = services::adapter(&s).folders();
        let (_, p) =
            folders.into_iter().find(|(k, _)| k == key).ok_or_else(|| AppError::Invalid(format!("dossier « {key} » indisponible")))?;
        platform::open_path(&p)
    }

    pub fn open_config_file(&self, id: &str) -> AppResult<()> {
        let s = self.service_cfg(id)?;
        let p = services::adapter(&s).config_file().ok_or_else(|| AppError::Invalid("aucun fichier de configuration".into()))?;
        let editor = self.config.read().general.editor_path.clone();
        platform::open_in_editor(&p, &editor)
    }

    pub fn web_url(&self, id: &str, https: bool) -> AppResult<String> {
        let s = self.service_cfg(id)?;
        let url = services::adapter(&s).web_url(https);
        url.ok_or_else(|| AppError::Invalid("aucune URL Web configurée".into()))
    }

    /// Arrêt de l'application : arrête les services si l'option est activée.
    pub fn shutdown(self: &Arc<Self>) {
        if self.shutting_down.swap(true, Ordering::SeqCst) {
            return;
        }
        if self.config.read().general.stop_services_on_exit {
            let _ = self.stop_all(true);
        }
        self.persist_runtime();
    }
}

// ---------------------------------------------------------------------------
// Fonctions utilitaires
// ---------------------------------------------------------------------------

pub fn kind_id(s: &ServiceSettings) -> &'static str {
    match s {
        ServiceSettings::FourD(_) => "fourd",
        ServiceSettings::Nginx(_) => "nginx",
        ServiceSettings::Node(_) => "node",
        ServiceSettings::Postgres(_) => "postgres",
    }
}

fn sanitize_id(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

fn quote_arg(a: &str) -> String {
    if a.is_empty() || a.contains([' ', '"', '\'']) {
        format!("\"{}\"", a.replace('"', "\\\""))
    } else {
        a.to_string()
    }
}

/// Vérification effective : configuration explicite, ou valeur par défaut de l'adaptateur.
pub fn effective_health(s: &ServiceConfig) -> Option<(HealthKind, String)> {
    match s.health.kind {
        HealthKind::None => None,
        HealthKind::Auto => services::adapter(s).default_health(),
        HealthKind::Http => {
            let t = s.health.target.trim();
            if t.is_empty() {
                services::adapter(s).default_health().filter(|(k, _)| *k == HealthKind::Http)
            } else {
                Some((HealthKind::Http, t.to_string()))
            }
        }
        HealthKind::Tcp => {
            let t = s.health.target.trim();
            if t.is_empty() {
                services::adapter(s).configured_ports().first().map(|p| (HealthKind::Tcp, format!("127.0.0.1:{}", p.port)))
            } else {
                Some((HealthKind::Tcp, t.to_string()))
            }
        }
    }
}

fn port_state(label: String, port: u16, tree: &[u32], snap: &Snapshot) -> PortState {
    let owners = snap.port_owners(port);
    let own = owners.iter().find(|o| o.pid.map(|p| tree.contains(&p)).unwrap_or(false));
    let first = own.or(owners.first());
    PortState {
        label,
        port,
        open: !owners.is_empty(),
        owned_by_service: own.is_some(),
        owner_pid: first.and_then(|o| o.pid),
        owner_name: first.and_then(|o| o.pid).and_then(|p| snap.procs.get(&p)).map(|p| p.name.clone()),
    }
}

fn port_conflicts(cfg: &AppConfig, snap: &Snapshot, trees: &HashMap<String, Vec<u32>>) -> Vec<PortConflict> {
    let mut by_port: HashMap<u16, Vec<&ServiceConfig>> = HashMap::new();
    for s in cfg.services().iter().filter(|s| s.enabled && cfg.module_enabled(s)) {
        for p in services::adapter(s).configured_ports() {
            by_port.entry(p.port).or_default().push(s);
        }
    }
    let mut out = vec![];
    let mut ports: Vec<_> = by_port.into_iter().collect();
    ports.sort_by_key(|(p, _)| *p);
    for (port, svcs) in ports {
        let mut names: Vec<String> = svcs.iter().map(|s| s.name.clone()).collect();
        names.dedup();
        if names.len() > 1 {
            out.push(PortConflict { port, kind: "duplicate".into(), services: names.clone(), owner_pid: None, owner_name: None });
        }
        let all_tree: Vec<u32> = svcs.iter().flat_map(|s| trees.get(&s.id).cloned().unwrap_or_default()).collect();
        if let Some(o) = snap.port_owners(port).into_iter().find(|o| !o.pid.map(|p| all_tree.contains(&p)).unwrap_or(false)) {
            out.push(PortConflict {
                port,
                kind: "occupied".into(),
                services: names,
                owner_pid: o.pid,
                owner_name: o.pid.and_then(|p| snap.procs.get(&p)).map(|p| p.name.clone()),
            });
        }
    }
    out
}

/// Renvoie une description du premier cycle de dépendances trouvé.
pub fn dependency_cycle(services: &[ServiceConfig]) -> Option<String> {
    let map: HashMap<&str, &ServiceConfig> = services.iter().map(|s| (s.id.as_str(), s)).collect();
    fn visit<'a>(
        id: &'a str,
        map: &HashMap<&'a str, &'a ServiceConfig>,
        stack: &mut Vec<&'a str>,
        done: &mut HashSet<&'a str>,
    ) -> Option<String> {
        if done.contains(id) {
            return None;
        }
        if let Some(pos) = stack.iter().position(|x| *x == id) {
            let names: Vec<String> = stack[pos..]
                .iter()
                .chain(std::iter::once(&id))
                .map(|i| map.get(i).map(|s| s.name.clone()).unwrap_or_else(|| i.to_string()))
                .collect();
            return Some(names.join(" → "));
        }
        stack.push(id);
        if let Some(s) = map.get(id) {
            for d in &s.depends_on {
                if let Some(c) = visit(d.as_str(), map, stack, done) {
                    return Some(c);
                }
            }
        }
        stack.pop();
        done.insert(id);
        None
    }
    let mut done = HashSet::new();
    for s in services {
        if let Some(c) = visit(&s.id, &map, &mut vec![], &mut done) {
            return Some(c);
        }
    }
    None
}

/// Ordre de démarrage : dépendances d'abord, puis `start_order`, puis nom.
/// `include_deps` : ajoute les dépendances (activées) des services demandés.
pub fn start_sequence(cfg: &AppConfig, ids: &[String], include_deps: bool) -> AppResult<Vec<String>> {
    let services = cfg.services();
    if let Some(c) = dependency_cycle(services) {
        return Err(AppError::Invalid(format!("dépendance circulaire : {c}")));
    }
    let map: HashMap<&str, &ServiceConfig> = services.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut wanted: Vec<String> = ids.to_vec();
    if include_deps {
        let mut i = 0;
        while i < wanted.len() {
            if let Some(s) = map.get(wanted[i].as_str()) {
                for d in &s.depends_on {
                    if !wanted.contains(d) {
                        if let Some(ds) = map.get(d.as_str()) {
                            if !ds.enabled || !cfg.module_enabled(ds) {
                                return Err(AppError::Invalid(format!("la dépendance « {} » est désactivée", ds.name)));
                            }
                        }
                        wanted.push(d.clone());
                    }
                }
            }
            i += 1;
        }
    }
    let set: HashSet<&str> = wanted.iter().map(|s| s.as_str()).collect();
    let mut remaining: Vec<&ServiceConfig> = services.iter().filter(|s| set.contains(s.id.as_str())).collect();
    remaining.sort_by(|a, b| a.start_order.cmp(&b.start_order).then(a.name.cmp(&b.name)));
    let mut out: Vec<String> = vec![];
    while !remaining.is_empty() {
        let pos = remaining
            .iter()
            .position(|s| s.depends_on.iter().all(|d| !set.contains(d.as_str()) || out.contains(d)))
            .ok_or_else(|| AppError::Invalid("ordre de démarrage indéterminable".into()))?;
        out.push(remaining.remove(pos).id.clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{NodeSettings, Profile};

    fn svc(id: &str, order: i32, deps: &[&str]) -> ServiceConfig {
        ServiceConfig {
            id: id.into(),
            name: id.to_uppercase(),
            enabled: true,
            auto_start: true,
            start_order: order,
            depends_on: deps.iter().map(|d| d.to_string()).collect(),
            health: Default::default(),
            stop_timeout_secs: 5,
            start_timeout_secs: 5,
            system_service: None,
            settings: ServiceSettings::Node(NodeSettings::default()),
        }
    }

    fn cfg(services: Vec<ServiceConfig>) -> AppConfig {
        let mut c = AppConfig::default();
        c.profiles.insert("developpement".into(), Profile { services });
        c
    }

    #[test]
    fn sequence_respects_dependencies_then_order() {
        let c = cfg(vec![svc("web", 0, &["api"]), svc("api", 5, &["db"]), svc("db", 9, &[]), svc("other", 1, &[])]);
        let all: Vec<String> = c.services().iter().map(|s| s.id.clone()).collect();
        let seq = start_sequence(&c, &all, true).unwrap();
        let pos = |x: &str| seq.iter().position(|s| s == x).unwrap();
        assert!(pos("db") < pos("api") && pos("api") < pos("web"));
        assert!(pos("other") < pos("api"));
        let only = start_sequence(&c, &["web".to_string()], true).unwrap();
        assert_eq!(only, vec!["db", "api", "web"]);
    }

    #[test]
    fn cycles_are_detected() {
        let c = cfg(vec![svc("a", 0, &["b"]), svc("b", 0, &["a"])]);
        assert!(dependency_cycle(c.services()).is_some());
        assert!(start_sequence(&c, &["a".into()], true).is_err());
    }

    #[test]
    fn disabled_dependency_blocks_start() {
        let mut b = svc("b", 0, &[]);
        b.enabled = false;
        let c = cfg(vec![svc("a", 0, &["b"]), b]);
        assert!(start_sequence(&c, &["a".into()], true).is_err());
    }
}
