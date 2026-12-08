//! Adaptateur Nginx (installations manuelles, Homebrew, Windows).
//! Commandes : `nginx [-p prefix] [-c conf] -t | -s quit | -s reload | -v`.

use super::*;
use crate::config::NginxSettings;
use crate::platform;

pub struct NginxAdapter<'a>(pub &'a NginxSettings);

#[cfg(target_os = "macos")]
const HOMEBREW_PREFIXES: &[&str] = &["/opt/homebrew", "/usr/local"];
#[cfg(not(target_os = "macos"))]
const HOMEBREW_PREFIXES: &[&str] = &[];

impl NginxAdapter<'_> {
    pub fn exe(&self) -> Option<PathBuf> {
        non_empty(&self.0.executable_path).or_else(|| platform::which("nginx"))
    }

    fn prefix(&self) -> Option<PathBuf> {
        non_empty(&self.0.install_dir)
    }

    fn homebrew_prefix(&self) -> Option<&'static str> {
        let exe = self.exe()?;
        let s = exe.to_string_lossy().to_string();
        HOMEBREW_PREFIXES.iter().copied().find(|p| s.starts_with(p))
    }

    /// Fichier de configuration effectif (explicite, préfixe ou Homebrew).
    pub fn conf(&self) -> Option<PathBuf> {
        if let Some(c) = non_empty(&self.0.conf_path) {
            return Some(c);
        }
        if let Some(p) = self.prefix() {
            let c = p.join("conf").join("nginx.conf");
            if c.is_file() {
                return Some(c);
            }
        }
        if let Some(hb) = self.homebrew_prefix() {
            let c = Path::new(hb).join("etc/nginx/nginx.conf");
            if c.is_file() {
                return Some(c);
            }
        }
        if cfg!(windows) {
            if let Some(dir) = self.exe().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
                let c = dir.join("conf").join("nginx.conf");
                if c.is_file() {
                    return Some(c);
                }
            }
        }
        None
    }

    fn logs_dir(&self) -> Option<PathBuf> {
        if let Some(l) = non_empty(&self.0.logs_dir) {
            return Some(l);
        }
        if let Some(p) = self.prefix() {
            return Some(p.join("logs"));
        }
        if let Some(hb) = self.homebrew_prefix() {
            return Some(Path::new(hb).join("var/log/nginx"));
        }
        if cfg!(windows) {
            return self.exe().and_then(|e| e.parent().map(|p| p.join("logs")));
        }
        None
    }

    fn working_dir(&self) -> Option<PathBuf> {
        // Sous Windows, nginx résout les chemins relatifs depuis le répertoire courant.
        self.prefix().or_else(|| if cfg!(windows) { self.exe().and_then(|e| e.parent().map(|p| p.to_path_buf())) } else { None })
    }

    fn base_args(&self) -> Vec<OsString> {
        let mut a: Vec<OsString> = vec![];
        if let Some(p) = self.prefix() {
            let mut s = p.into_os_string();
            // nginx attend un préfixe terminé par un séparateur.
            if !s.to_string_lossy().ends_with(['/', '\\']) {
                s.push(std::path::MAIN_SEPARATOR_STR);
            }
            a.push("-p".into());
            a.push(s);
        }
        if let Some(c) = non_empty(&self.0.conf_path) {
            a.push("-c".into());
            a.push(c.into_os_string());
        }
        a
    }

    fn cmd(&self, extra: &[&str]) -> Option<NativeCmd> {
        let mut args = self.base_args();
        args.extend(extra.iter().map(OsString::from));
        Some(NativeCmd { program: self.exe()?, args, cwd: self.working_dir(), env: vec![] })
    }

    /// Emplacements possibles du fichier PID.
    fn pid_candidates(&self) -> Vec<PathBuf> {
        let mut v = vec![];
        if let Some(p) = non_empty(&self.0.pid_path) {
            v.push(p);
        }
        if let Some(conf) = self.conf() {
            if let Some(p) = pid_directive(&conf) {
                let p = PathBuf::from(&p);
                if p.is_absolute() {
                    v.push(p);
                } else if let Some(pre) = self.prefix() {
                    v.push(pre.join(p));
                }
            }
        }
        if let Some(l) = self.logs_dir() {
            v.push(l.join("nginx.pid"));
        }
        if let Some(pre) = self.prefix() {
            v.push(pre.join("logs").join("nginx.pid"));
        }
        if let Some(hb) = self.homebrew_prefix() {
            v.push(Path::new(hb).join("var/run/nginx.pid"));
        }
        v
    }
}

/// Lit la directive `pid` d'un nginx.conf.
fn pid_directive(conf: &Path) -> Option<String> {
    let text = std::fs::read_to_string(conf).ok()?;
    for line in text.lines() {
        let l = line.split('#').next().unwrap_or("").trim();
        if let Some(rest) = l.strip_prefix("pid") {
            if rest.starts_with(char::is_whitespace) {
                return Some(rest.trim().trim_end_matches(';').trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

fn read_pid(p: &Path) -> Option<u32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}

impl ServiceAdapter for NginxAdapter<'_> {
    fn validate(&self, _ctx: &Ctx) -> Validation {
        let s = self.0;
        let mut v = Validation::default();
        match self.exe() {
            Some(e) if e.is_file() => v.info.push(format!("exécutable : {}", e.display())),
            Some(e) => v.errors.push(format!("exécutable Nginx introuvable : {}", e.display())),
            None => v.errors.push("exécutable Nginx non renseigné et absent du PATH".into()),
        }
        v.optional_file("Dossier d'installation", &s.install_dir);
        v.optional_file("nginx.conf", &s.conf_path);
        v.optional_file("Dossier des logs", &s.logs_dir);
        match self.conf() {
            Some(c) => v.info.push(format!("configuration : {}", c.display())),
            None => v.warnings.push("fichier nginx.conf non déterminé : le fichier compilé par défaut sera utilisé".into()),
        }
        if let Err(e) = split_args(&s.extra_args) {
            v.errors.push(e.to_string());
        }
        if let Ok(a) = split_args(&s.extra_args) {
            if a.iter().any(|x| x == "-s" || x == "-t" || x == "-T" || x == "-v" || x == "-V" || x == "-h" || x == "-?") {
                v.errors.push("les options -s, -t, -v et -h sont gérées par les boutons dédiés".into());
            }
        }
        v
    }

    fn launch(&self, _ctx: &Ctx) -> AppResult<LaunchSpec> {
        let exe = self.exe().ok_or_else(|| AppError::Invalid("exécutable Nginx introuvable".into()))?;
        let mut args = self.base_args();
        let extra = split_args(&self.0.extra_args)?;
        let daemon_off = extra.windows(2).any(|w| w[0] == "-g" && w[1].replace(' ', "").contains("daemonoff"));
        args.extend(extra.into_iter().map(OsString::from));
        Ok(LaunchSpec {
            program: exe,
            args,
            cwd: self.working_dir(),
            env: vec![],
            gui_app: false,
            // Sous Unix, nginx passe en arrière-plan (fork) par défaut.
            daemonizes: cfg!(unix) && !daemon_off,
            capture_output: true,
        })
    }

    fn stop_method(&self, _ctx: &Ctx) -> AppResult<StopMethod> {
        // `-s quit` : arrêt gracieux (les connexions en cours sont terminées).
        self.cmd(&["-s", "quit"]).map(StopMethod::Command).ok_or_else(|| AppError::Invalid("exécutable Nginx introuvable".into()))
    }

    fn reload_command(&self, _ctx: &Ctx) -> Option<NativeCmd> {
        self.cmd(&["-s", "reload"])
    }

    fn test_command(&self, _ctx: &Ctx) -> Option<NativeCmd> {
        self.cmd(&["-t"])
    }

    fn identify(&self, p: &ProcInfo, snap: &Snapshot) -> Identity {
        let n = p.exe_name_lower();
        if n != "nginx" && n != "nginx.exe" {
            return Identity::None;
        }
        // Seul le processus maître est retenu (les workers sont ses enfants).
        if let Some(parent) = p.parent.and_then(|pp| snap.procs.get(&pp)) {
            let pn = parent.exe_name_lower();
            if pn == "nginx" || pn == "nginx.exe" {
                return Identity::None;
            }
        }
        let exe_ok = match (self.exe(), &p.exe) {
            (Some(want), Some(have)) => platform::same_path(&want, have),
            _ => false,
        };
        if !exe_ok {
            return Identity::Probable("processus Nginx d'une autre installation".into());
        }
        if self.pid_candidates().iter().filter_map(|c| read_pid(c)).any(|pid| pid == p.pid) {
            return Identity::Certain("PID du fichier nginx.pid".into());
        }
        if let Some(c) = non_empty(&self.0.conf_path) {
            if platform::cmdline_contains_path(&p.cmd, &c) {
                return Identity::Certain("exécutable et nginx.conf correspondants".into());
            }
            return Identity::Probable("même exécutable, autre configuration".into());
        }
        if self.prefix().is_none() {
            return Identity::Certain("même exécutable, configuration par défaut".into());
        }
        Identity::Probable("même exécutable, préfixe non vérifiable".into())
    }

    fn pid_hint(&self) -> Option<u32> {
        self.pid_candidates().iter().find_map(|p| read_pid(p))
    }

    fn configured_ports(&self) -> Vec<PortSpec> {
        let mut v = vec![];
        if let Some(p) = self.0.http_port {
            v.push(PortSpec { label: "HTTP".into(), port: p });
        }
        if let Some(p) = self.0.https_port {
            v.push(PortSpec { label: "HTTPS".into(), port: p });
        }
        v
    }

    fn default_health(&self) -> Option<(HealthKind, String)> {
        let h = host_or_local(&self.0.host);
        self.0
            .http_port
            .map(|p| (HealthKind::Http, format!("http://{h}:{p}/")))
            .or_else(|| self.0.https_port.map(|p| (HealthKind::Http, format!("https://{h}:{p}/"))))
    }

    fn log_files(&self, ctx: &Ctx) -> Vec<(String, PathBuf)> {
        let (_, err) = capture_files(ctx);
        let mut v = vec![("stderr".to_string(), err)];
        if let Some(l) = self.logs_dir() {
            v.push(("error.log".into(), l.join("error.log")));
            v.push(("access.log".into(), l.join("access.log")));
        }
        v
    }

    fn version(&self) -> Option<String> {
        let exe = self.exe()?;
        first_line_version(NativeCmd { program: exe, args: vec!["-v".into()], cwd: self.working_dir(), env: vec![] })
            .map(|l| l.trim_start_matches("nginx version:").trim().to_string())
    }

    fn folders(&self) -> Vec<(String, PathBuf)> {
        let mut v = vec![];
        if let Some(p) = self.prefix().or_else(|| self.exe().and_then(|e| e.parent().map(|p| p.to_path_buf()))) {
            v.push(("install".into(), p));
        }
        if let Some(c) = self.conf().and_then(|c| c.parent().map(|p| p.to_path_buf())) {
            v.push(("conf".into(), c));
        }
        if let Some(l) = self.logs_dir().filter(|l| l.is_dir()) {
            v.push(("logs".into(), l));
        }
        v
    }

    fn config_file(&self) -> Option<PathBuf> {
        self.conf()
    }

    fn web_url(&self, https: bool) -> Option<String> {
        let h = host_or_local(&self.0.host);
        if https {
            self.0.https_port.map(|p| format!("https://{h}:{p}/"))
        } else {
            self.0.http_port.map(|p| format!("http://{h}:{p}/"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_directive_parsing() {
        let dir = tempfile::tempdir().unwrap();
        let c = dir.path().join("nginx.conf");
        std::fs::write(&c, "# pid commented;\nworker_processes 1;\npid   /tmp/n x.pid; # c\n").unwrap();
        assert_eq!(pid_directive(&c).as_deref(), Some("/tmp/n x.pid"));
    }

    #[test]
    fn commands_use_prefix_and_conf() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("nginx");
        std::fs::write(&exe, "").unwrap();
        let s = NginxSettings {
            executable_path: exe.to_string_lossy().into(),
            install_dir: dir.path().to_string_lossy().into(),
            conf_path: dir.path().join("my conf.conf").to_string_lossy().into(),
            ..Default::default()
        };
        let a = NginxAdapter(&s);
        let t = a.test_command(&Ctx { id: "n", capture_dir: dir.path() }).unwrap();
        let args: Vec<String> = t.args.iter().map(|x| x.to_string_lossy().to_string()).collect();
        assert_eq!(args[0], "-p");
        assert!(args[1].ends_with(std::path::MAIN_SEPARATOR));
        assert_eq!(args[2], "-c");
        assert!(args[3].ends_with("my conf.conf"));
        assert_eq!(args[4], "-t");
        let StopMethod::Command(stop) = a.stop_method(&Ctx { id: "n", capture_dir: dir.path() }).unwrap() else { panic!() };
        assert_eq!(stop.args.last().unwrap(), "quit");
    }
}
