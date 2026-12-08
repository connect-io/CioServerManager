//! Adaptateur PostgreSQL (module facultatif) — pilotage via pg_ctl, pg_isready et psql.

use super::*;
use crate::config::PostgresSettings;
use crate::platform;

pub struct PostgresAdapter<'a>(pub &'a PostgresSettings);

fn exe_name(n: &str) -> String {
    if cfg!(windows) {
        format!("{n}.exe")
    } else {
        n.to_string()
    }
}

impl PostgresAdapter<'_> {
    pub fn pg_ctl(&self) -> Option<PathBuf> {
        if let Some(p) = non_empty(&self.0.pg_ctl_path) {
            return Some(p);
        }
        if let Some(i) = non_empty(&self.0.install_dir) {
            let p = i.join("bin").join(exe_name("pg_ctl"));
            if p.is_file() {
                return Some(p);
            }
        }
        platform::which("pg_ctl")
    }

    /// Outil situé dans le même dossier que pg_ctl (psql, pg_isready, postgres).
    pub fn tool(&self, name: &str) -> Option<PathBuf> {
        let dir = self.pg_ctl()?.parent()?.to_path_buf();
        let p = dir.join(exe_name(name));
        p.is_file().then_some(p).or_else(|| platform::which(name))
    }

    fn data_dir(&self) -> Option<PathBuf> {
        non_empty(&self.0.data_dir)
    }

    fn log_file(&self, ctx: &Ctx) -> PathBuf {
        non_empty(&self.0.log_file).unwrap_or_else(|| ctx.capture_dir.join("postgresql.log"))
    }

    fn host(&self) -> String {
        host_or_local(&self.0.host)
    }

    fn ctl(&self, args: Vec<OsString>) -> Option<NativeCmd> {
        Some(NativeCmd { program: self.pg_ctl()?, args, cwd: self.data_dir(), env: vec![] })
    }

    /// Options transmises au serveur via `pg_ctl -o` (pg_ctl les passe à un shell : valeurs contrôlées).
    fn server_options(&self) -> AppResult<Option<String>> {
        let mut opts = vec![];
        if let Some(p) = self.0.port {
            opts.push(format!("-p {p}"));
        }
        if let Some(conf) = non_empty(&self.0.conf_path) {
            let default = self.data_dir().map(|d| d.join("postgresql.conf"));
            if default.map(|d| !platform::same_path(&d, &conf)).unwrap_or(true) {
                let s = conf.to_string_lossy();
                if s.contains(['\'', '"', '`', '$', '\n']) {
                    return Err(AppError::Invalid("le chemin de postgresql.conf contient des caractères non pris en charge".into()));
                }
                if cfg!(windows) {
                    opts.push(format!("-c \"config_file={s}\""));
                } else {
                    opts.push(format!("-c 'config_file={s}'"));
                }
            }
        }
        Ok((!opts.is_empty()).then(|| opts.join(" ")))
    }

    fn pid_from_file(&self) -> Option<u32> {
        let f = self.data_dir()?.join("postmaster.pid");
        std::fs::read_to_string(f).ok()?.lines().next()?.trim().parse().ok()
    }

    /// Commande pg_isready.
    pub fn isready_cmd(&self) -> Option<NativeCmd> {
        let mut args: Vec<OsString> = vec!["-h".into(), self.0.host.trim().to_string().into()];
        if self.0.host.trim().is_empty() {
            args = vec!["-h".into(), "127.0.0.1".into()];
        }
        if let Some(p) = self.0.port {
            args.push("-p".into());
            args.push(p.to_string().into());
        }
        args.push("-t".into());
        args.push("5".into());
        Some(NativeCmd { program: self.tool("pg_isready")?, args, cwd: None, env: vec![] })
    }

    /// Commande psql de test de connexion ; le mot de passe est transmis par variable d'environnement.
    pub fn psql_test_cmd(&self, password: Option<String>) -> AppResult<NativeCmd> {
        let psql = self.tool("psql").ok_or_else(|| AppError::Invalid("psql introuvable".into()))?;
        let s = self.0;
        let host = if s.host.trim().is_empty() { "127.0.0.1".to_string() } else { s.host.trim().to_string() };
        let mut args: Vec<OsString> = vec!["-X".into(), "-A".into(), "-t".into(), "-w".into(), "-h".into(), host.into()];
        if let Some(p) = s.port {
            args.push("-p".into());
            args.push(p.to_string().into());
        }
        if !s.user.trim().is_empty() {
            args.push("-U".into());
            args.push(s.user.trim().to_string().into());
        }
        args.push("-d".into());
        args.push(if s.database.trim().is_empty() { "postgres".to_string() } else { s.database.trim().to_string() }.into());
        args.push("-c".into());
        args.push("SELECT version();".into());
        let mut env = vec![("PGCONNECT_TIMEOUT".to_string(), "5".to_string())];
        if let Some(pw) = password {
            env.push(("PGPASSWORD".into(), pw));
        }
        Ok(NativeCmd { program: psql, args, cwd: None, env })
    }
}

impl ServiceAdapter for PostgresAdapter<'_> {
    fn validate(&self, _ctx: &Ctx) -> Validation {
        let s = self.0;
        let mut v = Validation::default();
        v.optional_file("Dossier d'installation", &s.install_dir);
        match self.pg_ctl() {
            Some(p) if p.is_file() => v.info.push(format!("pg_ctl : {}", p.display())),
            Some(p) => v.errors.push(format!("pg_ctl introuvable : {}", p.display())),
            None => v.errors.push("pg_ctl non renseigné et absent du PATH".into()),
        }
        v.require_file("Dossier des données", &s.data_dir);
        if let Some(d) = self.data_dir() {
            if d.is_dir() && !d.join("PG_VERSION").is_file() {
                v.errors.push("le dossier des données ne contient pas PG_VERSION (cluster non initialisé ?)".into());
            }
        }
        v.optional_file("postgresql.conf", &s.conf_path);
        if let Err(e) = self.server_options() {
            v.errors.push(e.to_string());
        }
        if self.tool("psql").is_none() {
            v.warnings.push("psql introuvable : le test de connexion sera indisponible".into());
        }
        v
    }

    fn launch(&self, ctx: &Ctx) -> AppResult<LaunchSpec> {
        let pg_ctl = self.pg_ctl().ok_or_else(|| AppError::Invalid("pg_ctl introuvable".into()))?;
        let data = self.data_dir().ok_or_else(|| AppError::Invalid("dossier des données non renseigné".into()))?;
        let log = self.log_file(ctx);
        if let Some(dir) = log.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut args: Vec<OsString> = vec![
            "start".into(),
            "-D".into(),
            data.clone().into_os_string(),
            "-l".into(),
            log.into_os_string(),
            "-w".into(),
            "-t".into(),
            "60".into(),
        ];
        if let Some(o) = self.server_options()? {
            args.push("-o".into());
            args.push(o.into());
        }
        Ok(LaunchSpec { program: pg_ctl, args, cwd: Some(data), env: vec![], gui_app: false, daemonizes: true, capture_output: true })
    }

    fn stop_method(&self, _ctx: &Ctx) -> AppResult<StopMethod> {
        // Mode « fast » : arrêt propre (transactions annulées, point de contrôle écrit).
        let data = self.data_dir().ok_or_else(|| AppError::Invalid("dossier des données non renseigné".into()))?;
        self.ctl(vec!["stop".into(), "-D".into(), data.into_os_string(), "-m".into(), "fast".into(), "-w".into(), "-t".into(), "60".into()])
            .map(StopMethod::Command)
            .ok_or_else(|| AppError::Invalid("pg_ctl introuvable".into()))
    }

    fn force_stop_command(&self, _ctx: &Ctx) -> Option<NativeCmd> {
        // Mode « immediate » : équivalent à un arrêt brutal, récupération au prochain démarrage.
        let data = self.data_dir()?;
        self.ctl(vec!["stop".into(), "-D".into(), data.into_os_string(), "-m".into(), "immediate".into(), "-w".into()])
    }

    fn reload_command(&self, _ctx: &Ctx) -> Option<NativeCmd> {
        let data = self.data_dir()?;
        self.ctl(vec!["reload".into(), "-D".into(), data.into_os_string()])
    }

    fn identify(&self, p: &ProcInfo, snap: &Snapshot) -> Identity {
        let n = p.exe_name_lower();
        if n != "postgres" && n != "postgres.exe" {
            return Identity::None;
        }
        if let Some(parent) = p.parent.and_then(|pp| snap.procs.get(&pp)) {
            let pn = parent.exe_name_lower();
            if pn == "postgres" || pn == "postgres.exe" {
                return Identity::None;
            }
        }
        if self.pid_from_file() == Some(p.pid) {
            return Identity::Certain("PID du fichier postmaster.pid".into());
        }
        if let Some(d) = self.data_dir() {
            if platform::cmdline_contains_path(&p.cmd, &d) {
                return Identity::Certain("dossier de données dans la ligne de commande".into());
            }
        }
        Identity::Probable("serveur PostgreSQL d'un autre cluster".into())
    }

    fn pid_hint(&self) -> Option<u32> {
        self.pid_from_file()
    }

    fn configured_ports(&self) -> Vec<PortSpec> {
        self.0.port.map(|p| vec![PortSpec { label: "PostgreSQL".into(), port: p }]).unwrap_or_default()
    }

    fn default_health(&self) -> Option<(HealthKind, String)> {
        self.0.port.map(|p| (HealthKind::Tcp, format!("{}:{p}", self.host())))
    }

    fn log_files(&self, ctx: &Ctx) -> Vec<(String, PathBuf)> {
        let (o, e) = capture_files(ctx);
        let mut v = vec![("postgresql.log".to_string(), self.log_file(ctx)), ("stdout".into(), o), ("stderr".into(), e)];
        if let Some(d) = self.data_dir() {
            for sub in ["log", "pg_log"] {
                v.extend(super::fourd::recent_logs(&d.join(sub), 3));
            }
        }
        v
    }

    fn version(&self) -> Option<String> {
        first_line_version(NativeCmd { program: self.pg_ctl()?, args: vec!["--version".into()], cwd: None, env: vec![] })
    }

    fn folders(&self) -> Vec<(String, PathBuf)> {
        let mut v = vec![];
        if let Some(d) = self.data_dir() {
            v.push(("data".into(), d));
        }
        if let Some(i) = non_empty(&self.0.install_dir).or_else(|| self.pg_ctl().and_then(|p| p.parent().map(|x| x.to_path_buf()))) {
            v.push(("install".into(), i));
        }
        v
    }

    fn config_file(&self) -> Option<PathBuf> {
        non_empty(&self.0.conf_path).or_else(|| self.data_dir().map(|d| d.join("postgresql.conf")).filter(|p| p.is_file()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_and_stop_commands() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(exe_name("pg_ctl")), "").unwrap();
        let data = dir.path().join("données pg");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("postmaster.pid"), "4242\n/data\n").unwrap();
        let s = PostgresSettings {
            install_dir: dir.path().to_string_lossy().into(),
            data_dir: data.to_string_lossy().into(),
            port: Some(5544),
            ..Default::default()
        };
        let a = PostgresAdapter(&s);
        let ctx = Ctx { id: "pg", capture_dir: dir.path() };
        let l = a.launch(&ctx).unwrap();
        let args: Vec<String> = l.args.iter().map(|x| x.to_string_lossy().to_string()).collect();
        assert_eq!(args[0], "start");
        assert!(args.contains(&"-p 5544".to_string()));
        assert!(l.daemonizes);
        assert_eq!(a.pid_hint(), Some(4242));
        let StopMethod::Command(c) = a.stop_method(&ctx).unwrap() else { panic!() };
        assert!(c.args.iter().any(|x| x == "fast"));
        assert!(a.force_stop_command(&ctx).unwrap().args.iter().any(|x| x == "immediate"));
    }
}
