//! Tests d'intégration : pilotage de vrais processus via l'orchestrateur.
//! Chaque test est ignoré si l'outil correspondant (node, nginx, pg_ctl/initdb) est absent.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use usm_lib::config::*;
use usm_lib::health::Health;
use usm_lib::manager::{Manager, ServiceView, Status};
use usm_lib::platform;

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn service(id: &str, settings: ServiceSettings) -> ServiceConfig {
    ServiceConfig {
        id: id.into(),
        name: format!("Test {id}"),
        enabled: true,
        auto_start: false,
        start_order: 0,
        depends_on: vec![],
        health: HealthCheckConfig { interval_secs: 2, ..Default::default() },
        stop_timeout_secs: 15,
        start_timeout_secs: 30,
        system_service: None,
        settings,
    }
}

fn manager_with(dir: &Path, services: Vec<ServiceConfig>) -> Arc<Manager> {
    let m = Manager::new(dir.join("data"));
    let mut cfg = AppConfig::default();
    cfg.general.postgres_module_enabled = true;
    cfg.general.notifications = false;
    cfg.profiles.get_mut("developpement").unwrap().services = services;
    m.save_config(cfg).unwrap();
    m.tick();
    m
}

fn view(m: &Arc<Manager>, id: &str) -> ServiceView {
    m.overview().services.into_iter().find(|s| s.id == id).unwrap()
}

/// Fait tourner la surveillance jusqu'à ce que la condition soit vraie.
fn wait_for(m: &Arc<Manager>, id: &str, timeout: Duration, what: &str, pred: impl Fn(&ServiceView) -> bool) -> ServiceView {
    let deadline = Instant::now() + timeout;
    loop {
        m.tick();
        let v = view(m, id);
        if pred(&v) {
            return v;
        }
        if Instant::now() > deadline {
            let events: Vec<String> = m.events().iter().map(|e| e.message.clone()).collect();
            panic!("délai dépassé en attendant « {what} » : statut {:?}, erreur {:?}, événements {events:#?}", v.status, v.last_error);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn write_node_app(dir: &Path, port: u16) -> PathBuf {
    let proj = dir.join("Mon Projet été");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(
        proj.join("server.js"),
        "const http=require('http');const p=process.env.PORT;\
         http.createServer((q,r)=>{if(q.url==='/crash'){r.end('bye');setTimeout(()=>process.exit(3),50);return;}r.end('ok '+process.env.GREETING)}).listen(p,'127.0.0.1',()=>console.log('écoute sur '+p));\
         process.on('SIGTERM',()=>{console.log('arrêt propre');process.exit(0)});",
    )
    .unwrap();
    std::fs::write(proj.join("package.json"), r#"{"name":"t","scripts":{"start":"node server.js"}}"#).unwrap();
    let _ = port;
    proj
}

#[test]
fn node_app_full_lifecycle() {
    let Some(node) = platform::which("node") else {
        eprintln!("node absent : test ignoré");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let proj = write_node_app(dir.path(), port);
    let s = service(
        "node1",
        ServiceSettings::Node(NodeSettings {
            node_path: node.to_string_lossy().into(),
            project_dir: proj.to_string_lossy().into(),
            command: "npm run start".into(),
            port: Some(port),
            env: vec![EnvVar { key: "GREETING".into(), value: "bonjour".into() }],
            restart_on_crash: true,
            max_restarts: 1,
            ..Default::default()
        }),
    );
    let m = manager_with(dir.path(), vec![s]);

    // Démarrage réel puis passage à l'état opérationnel (vérification HTTP).
    m.start("node1").unwrap();
    assert!(m.start("node1").is_err(), "un second démarrage doit être refusé");
    let v = wait_for(&m, "node1", Duration::from_secs(30), "opérationnel", |v| {
        v.status == Status::Running && v.health.health == Health::Healthy
    });
    assert!(v.pid.is_some());
    assert!(v.owned && !v.external);
    assert!(v.process_count >= 2, "npm + node attendus, obtenu {}", v.process_count);
    assert!(v.open_ports.iter().any(|p| p.port == port), "port {port} non détecté : {:?}", v.open_ports);
    assert!(v.configured_ports[0].owned_by_service);
    assert!(v.memory > 0);
    let body = ureq::get(&format!("http://127.0.0.1:{port}/")).call().unwrap().into_string().unwrap();
    assert_eq!(body, "ok bonjour");

    // Logs capturés.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        m.logs.poll();
        let lines = m.logs.query(&Default::default());
        if lines.iter().any(|l| l.text.contains("écoute sur")) {
            break;
        }
        assert!(Instant::now() < deadline, "log stdout non capturé");
        std::thread::sleep(Duration::from_millis(200));
    }

    // Plantage → redémarrage automatique (1 tentative).
    let first_pid = v.pid;
    let _ = ureq::get(&format!("http://127.0.0.1:{port}/crash")).call();
    let v = wait_for(&m, "node1", Duration::from_secs(30), "redémarré après plantage", |v| {
        v.status == Status::Running && v.pid.is_some() && v.pid != first_pid && v.health.health == Health::Healthy
    });
    assert!(m.events().iter().any(|e| e.message.contains("Redémarrage automatique")));
    let _ = v;

    // Arrêt propre (SIGTERM sur l'arborescence).
    m.stop("node1").unwrap();
    wait_for(&m, "node1", Duration::from_secs(20), "arrêté", |v| v.status == Status::Stopped && v.pid.is_none());
    assert!(usm_lib::sysmon::port_is_free(port));
}

#[test]
fn external_instance_detected_and_unidentified_process_protected() {
    let Some(node) = platform::which("node") else { return };
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let proj = write_node_app(dir.path(), port);

    // Instance lancée en dehors de l'application.
    let mut ext = std::process::Command::new(&node)
        .arg("server.js")
        .current_dir(&proj)
        .env("PORT", port.to_string())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();

    let s = service(
        "node2",
        ServiceSettings::Node(NodeSettings {
            node_path: node.to_string_lossy().into(),
            project_dir: proj.to_string_lossy().into(),
            command: "node server.js".into(),
            port: Some(port),
            ..Default::default()
        }),
    );
    let m = manager_with(dir.path(), vec![s]);
    let v = wait_for(&m, "node2", Duration::from_secs(15), "instance externe détectée", |v| v.pid.is_some());
    assert_eq!(v.pid, Some(ext.id()));
    assert!(v.external);
    assert_eq!(v.status, Status::Running);
    // Le démarrage d'une seconde instance est refusé.
    assert!(m.start("node2").is_err());
    // Instance identifiée avec certitude (cwd + port) : arrêt autorisé.
    m.stop("node2").unwrap();
    wait_for(&m, "node2", Duration::from_secs(15), "instance externe arrêtée", |v| v.pid.is_none());
    let _ = ext.wait();

    // Un processus étranger qui occupe le port : démarrage refusé, conflit signalé.
    let blocker = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    m.tick();
    let err = m.start("node2").unwrap_err().to_string();
    assert!(err.contains("Conflit de ports"), "{err}");
    assert!(m.overview().conflicts.iter().any(|c| c.port == port && c.kind == "occupied"));
    drop(blocker);
}

#[test]
fn nginx_start_reload_stop() {
    let Some(nginx) = platform::which("nginx") else {
        eprintln!("nginx absent : test ignoré");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let prefix = dir.path().join("nginx préfixe");
    for d in ["logs", "conf", "html", "tmp"] {
        std::fs::create_dir_all(prefix.join(d)).unwrap();
    }
    let port = free_port();
    let conf = prefix.join("conf").join("nginx.conf");
    std::fs::write(
        &conf,
        format!(
            "worker_processes 1;\npid logs/nginx.pid;\nerror_log logs/error.log;\nevents {{ worker_connections 64; }}\n\
             http {{ access_log logs/access.log; client_body_temp_path tmp; proxy_temp_path tmp; fastcgi_temp_path tmp; uwsgi_temp_path tmp; scgi_temp_path tmp;\n\
             server {{ listen 127.0.0.1:{port}; location / {{ return 200 'nginx ok'; }} }} }}\n"
        ),
    )
    .unwrap();
    let s = service(
        "ng",
        ServiceSettings::Nginx(NginxSettings {
            executable_path: nginx.to_string_lossy().into(),
            install_dir: prefix.to_string_lossy().into(),
            conf_path: conf.to_string_lossy().into(),
            logs_dir: prefix.join("logs").to_string_lossy().into(),
            http_port: Some(port),
            ..Default::default()
        }),
    );
    let m = manager_with(dir.path(), vec![s]);
    let t = m.test_config("ng").unwrap();
    assert!(t.success, "{}", t.output);

    m.start("ng").unwrap();
    let v = wait_for(&m, "ng", Duration::from_secs(20), "nginx opérationnel", |v| {
        v.status == Status::Running && v.health.health == Health::Healthy
    });
    let master = v.pid.unwrap();
    let pidfile: u32 = std::fs::read_to_string(prefix.join("logs/nginx.pid")).unwrap().trim().parse().unwrap();
    assert_eq!(master, pidfile, "le PID suivi doit être celui du processus maître");
    assert!(v.owned, "{:?} {:?}", v.identity, m.events().iter().map(|e| e.message.clone()).collect::<Vec<_>>());
    assert!(v.process_count >= 2, "maître + worker attendus");

    let r = m.reload("ng").unwrap();
    assert!(r.success, "{}", r.output);

    // Configuration cassée : rechargement refusé sans toucher au serveur.
    let good = std::fs::read_to_string(&conf).unwrap();
    std::fs::write(&conf, "invalid;").unwrap();
    let r = m.reload("ng").unwrap();
    assert!(!r.success);
    std::fs::write(&conf, good).unwrap();
    m.tick();
    assert_eq!(view(&m, "ng").pid, Some(master));

    m.stop("ng").unwrap();
    wait_for(&m, "ng", Duration::from_secs(20), "nginx arrêté", |v| v.status == Status::Stopped && v.pid.is_none());
}

#[test]
fn postgres_start_stop() {
    let Some(pg_ctl) = platform::which("pg_ctl") else {
        eprintln!("pg_ctl absent : test ignoré");
        return;
    };
    let initdb = pg_ctl.with_file_name("initdb");
    if !initdb.is_file() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("données pg");
    let o = std::process::Command::new(&initdb).arg("-D").arg(&data).arg("-A").arg("trust").arg("-U").arg("postgres").output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let port = free_port();
    let s = service(
        "pg",
        ServiceSettings::Postgres(PostgresSettings {
            pg_ctl_path: pg_ctl.to_string_lossy().into(),
            data_dir: data.to_string_lossy().into(),
            port: Some(port),
            user: "postgres".into(),
            ..Default::default()
        }),
    );
    let m = manager_with(dir.path(), vec![s]);
    m.start("pg").unwrap();
    let v = wait_for(&m, "pg", Duration::from_secs(40), "postgres opérationnel", |v| {
        v.status == Status::Running && v.health.health == Health::Healthy
    });
    let pm: u32 = std::fs::read_to_string(data.join("postmaster.pid")).unwrap().lines().next().unwrap().trim().parse().unwrap();
    assert_eq!(v.pid, Some(pm));
    assert!(v.open_ports.iter().any(|p| p.port == port));
    m.stop("pg").unwrap();
    wait_for(&m, "pg", Duration::from_secs(40), "postgres arrêté", |v| v.status == Status::Stopped);
}

#[test]
fn start_all_respects_dependencies() {
    let Some(node) = platform::which("node") else { return };
    let dir = tempfile::tempdir().unwrap();
    let (pa, pb) = (free_port(), free_port());
    let mk = |id: &str, port: u16, deps: Vec<String>| {
        let proj = dir.path().join(id);
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(proj.join("server.js"), "require('http').createServer((q,r)=>r.end('ok')).listen(process.env.PORT,'127.0.0.1');process.on('SIGTERM',()=>process.exit(0));").unwrap();
        let mut s = service(
            id,
            ServiceSettings::Node(NodeSettings {
                node_path: node.to_string_lossy().into(),
                project_dir: proj.to_string_lossy().into(),
                command: "node server.js".into(),
                port: Some(port),
                ..Default::default()
            }),
        );
        s.depends_on = deps;
        s
    };
    let a = mk("a", pa, vec![]);
    let b = mk("b", pb, vec!["a".into()]);
    let m = manager_with(dir.path(), vec![b, a]);
    let mon = m.clone();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop2 = stop.clone();
    let h = std::thread::spawn(move || {
        while !stop2.load(std::sync::atomic::Ordering::SeqCst) {
            mon.tick();
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    m.start_all(false).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !(view(&m, "a").status == Status::Running && view(&m, "b").status == Status::Running) {
        assert!(Instant::now() < deadline, "démarrage groupé incomplet");
        std::thread::sleep(Duration::from_millis(200));
    }
    let started_a =
        m.events().iter().position(|e| e.service_id.as_deref() == Some("a") && e.message.starts_with("Démarrage demandé")).unwrap();
    let started_b =
        m.events().iter().position(|e| e.service_id.as_deref() == Some("b") && e.message.starts_with("Démarrage demandé")).unwrap();
    assert!(started_a < started_b, "la dépendance doit démarrer en premier");
    m.stop_all(true).unwrap();
    assert!(view(&m, "a").pid.is_none() && view(&m, "b").pid.is_none());
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    h.join().unwrap();
}

/// Le fichier d'exemple AnaCom (exemples/anacom-macos.json) doit s'importer et se valider sans erreur.
/// Ignoré hors de la machine où AnaCom et 4D 21.2 sont installés (chemins absolus propres à ce Mac).
#[test]
fn anacom_example_config_is_valid() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../exemples/anacom-macos.json");
    let text = std::fs::read_to_string(&file).unwrap();
    let cfg = parse_import(&text).expect("fichier de configuration AnaCom illisible");

    // Lisible et complet : les identifiants et éditions attendus sont présents.
    let services = cfg.profiles["developpement"].services.clone();
    let ids: Vec<&str> = services.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["anacom-postgres", "anacom-4d-monoposte", "anacom-4d-server", "anacom-web"]);
    let edition = |id: &str| match &services.iter().find(|s| s.id == id).unwrap().settings {
        ServiceSettings::FourD(f) => f.edition,
        _ => panic!("{id} n'est pas un service 4D"),
    };
    assert_eq!(edition("anacom-4d-monoposte"), FourDEdition::Standalone);
    assert_eq!(edition("anacom-4d-server"), FourDEdition::Server);
    // Export puis réimport : rien n'est perdu (le fichier ne contient aucun secret).
    let again = parse_import(&serde_json::to_string(&cfg.sanitized_for_export()).unwrap()).unwrap();
    assert_eq!(again, cfg);

    if !Path::new("/Applications/4D 21.2/4D.app").exists() || !Path::new("/Users/remyscanu/Documents/GitHub/AnaCom").exists() {
        eprintln!("AnaCom ou 4D 21.2 absent : validation des chemins ignorée");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let m = Manager::new(dir.path().join("data"));
    m.save_config(cfg).unwrap();
    m.tick();
    for s in &services {
        let v = m.validate(s);
        assert!(v.errors.is_empty(), "{} : {:?}", s.name, v.errors);
        eprintln!("{} : avertissements {:?} ; infos {:?}", s.name, v.warnings, v.info);
    }
    let ov = m.overview().services;
    for s in &ov {
        eprintln!("{} [{}] : {:?}, PID {:?}, externe {}", s.name, s.kind_label, s.status, s.pid, s.external);
    }
    let names: Vec<(String, String)> = ov.into_iter().map(|s| (s.name, s.kind_label)).collect();
    eprintln!("services affichés : {names:?}");
    assert!(names.iter().any(|(_, k)| k == "4D monoposte"));
    assert!(names.iter().any(|(_, k)| k == "4D Server"));
}

/// 4D en mode « service » sous macOS : agent launchd réel, avec un faux exécutable « 4D »
/// (programme C qui attend SIGTERM). Écrit dans ~/Library/LaunchAgents, donc exécuté
/// seulement si CIO_TEST_LAUNCHD=1 ; l'agent de test est supprimé à la fin.
#[cfg(target_os = "macos")]
#[test]
fn fourd_service_mode_launchd_agent() {
    if std::env::var("CIO_TEST_LAUNCHD").is_err() {
        eprintln!("test launchd non demandé (CIO_TEST_LAUNCHD=1 pour l'exécuter)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("fake4d.c");
    std::fs::write(
        &src,
        "#include <signal.h>\n#include <unistd.h>\nstatic volatile sig_atomic_t s=0; static void h(int x){(void)x;s=1;}\n\
         int main(void){signal(SIGTERM,h); while(!s) pause(); return 0;}\n",
    )
    .unwrap();
    let exe = dir.path().join("4D");
    let st = std::process::Command::new("cc").arg(&src).arg("-o").arg(&exe).status().unwrap();
    assert!(st.success(), "compilation du faux 4D impossible");
    let base = dir.path().join("Base test");
    std::fs::create_dir_all(base.join("Project")).unwrap();
    let structure = base.join("Project").join("Base test.4DProject");
    std::fs::write(&structure, "{}").unwrap();

    let id = format!("test-launchd-{}", std::process::id());
    let mut s = service(
        &id,
        ServiceSettings::FourD(FourDSettings {
            edition: FourDEdition::Standalone,
            launch_mode: FourDLaunchMode::Service,
            service: FourDServiceOptions { run_at_login: false, restart_on_crash: true, windows_service_name: String::new() },
            executable_path: exe.to_string_lossy().into(),
            structure_path: structure.to_string_lossy().into(),
            version: "21".into(),
            ..Default::default()
        }),
    );
    s.health = HealthCheckConfig { kind: HealthKind::None, ..Default::default() };
    let label = s.managed_agent_label().unwrap();
    let m = manager_with(dir.path(), vec![s]);

    let cleanup = || {
        let _ = platform::agent_unload(&label);
        let _ = std::fs::remove_file(platform::agent_plist_path(&label));
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m.start(&id).unwrap();
        let v = wait_for(&m, &id, Duration::from_secs(20), "démarrage via launchd", |v| v.status == Status::Running && v.pid.is_some());
        let pid = v.pid.unwrap();
        assert_eq!(platform::agent_state(&label).1, Some(pid), "le processus doit appartenir à l'agent launchd");
        let plist = std::fs::read_to_string(platform::agent_plist_path(&label)).unwrap();
        assert!(plist.contains("<string>--project</string>") && plist.contains("Base test.4DProject"));

        // Plantage : launchd relance 4D (KeepAlive, délai de 10 s imposé par launchd).
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        let v = wait_for(&m, &id, Duration::from_secs(30), "relance après plantage", |v| v.pid.is_some() && v.pid != Some(pid));
        let pid2 = v.pid.unwrap();
        eprintln!("relancé par launchd : PID {pid} → {pid2}");

        // Arrêt propre : pas de relance.
        m.stop(&id).unwrap();
        wait_for(&m, &id, Duration::from_secs(20), "arrêt", |v| v.status == Status::Stopped && v.pid.is_none());
        std::thread::sleep(Duration::from_secs(12));
        assert_eq!(platform::agent_state(&label).1, None, "un arrêt propre ne doit pas être relancé");
    }));
    cleanup();
    assert!(!platform::agent_plist_path(&label).exists());
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}
