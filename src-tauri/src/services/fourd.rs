//! Adaptateur 4D : 4D Server (client/serveur) ou 4D monoposte, selon `FourDSettings::edition`.
//! Les deux éditions acceptent la même ligne de commande ; seul 4D Server a un serveur d'application.
//!
//! Arguments de ligne de commande conformes à la documentation officielle 4D
//! (https://developer.4d.com/docs/Admin/cli, pages v19, v20 et 21) :
//!   <applicationPath> [--project] [<projectPath | packagePath | 4dlinkPath> [--data <dataPath>]]
//!   [--opening-mode interpreted|compiled] [--create-data] [--user-param <chaîne>] [--headless]
//!   [--dataless] [--webadmin-settings-file] [--webadmin-access-key] [--webadmin-auto-start]
//!   [--webadmin-store-settings]
//!   + à partir de 4D v20 : [--utility] [--skip-onstartup] [--startup-method <méthode>]
//!
//! Sous macOS, la documentation autorise l'exécution directe du binaire interne au bundle
//! (`4D Server.app/Contents/MacOS/4D Server`), ce qui donne accès au PID et à stderr.
//! Aucun argument de ligne de commande ne permet d'arrêter 4D Server : l'arrêt propre se fait
//! via « Quitter » (Apple Event / WM_CLOSE), ou via une URL applicative appelant `QUIT 4D`
//! (seule possibilité documentée en mode headless, hors gestionnaire de tâches).

use super::*;
use crate::config::{FourDEdition, FourDLaunchMode, FourDSettings};
use crate::platform;

pub struct FourDAdapter<'a>(pub &'a FourDSettings);

/// Options documentées présentes dès 4D v19.
const OPTIONS_V19: &[&str] = &[
    "--version",
    "--help",
    "-?",
    "-h",
    "--project",
    "--data",
    "--opening-mode",
    "--create-data",
    "--user-param",
    "--headless",
    "--dataless",
    "--webadmin-settings-file",
    "--webadmin-access-key",
    "--webadmin-auto-start",
    "--webadmin-store-settings",
];
/// Options ajoutées dans 4D v20.
const OPTIONS_V20: &[&str] = &["--utility", "--skip-onstartup", "--startup-method"];
/// Options gérées par des champs dédiés (ne pas les dupliquer dans les arguments supplémentaires).
const MANAGED: &[&str] = &["--project", "--data", "--opening-mode", "--headless", "--skip-onstartup", "--user-param"];
/// Options incompatibles avec un serveur administré en continu.
const FORBIDDEN: &[&str] = &["--version", "--help", "-?", "-h", "--utility"];

/// Édition correspondant au nom de l'exécutable : binaire interne au bundle sous macOS
/// (`4D Server.app/Contents/MacOS/4D Server`, `4D.app/Contents/MacOS/4D`) ou `.exe` sous Windows.
pub fn edition_of_exe_name(name: &str) -> Option<FourDEdition> {
    let n = name.to_lowercase();
    let n = n.strip_suffix(".exe").unwrap_or(&n);
    match n {
        "4d server" | "4dserver" => Some(FourDEdition::Server),
        "4d" => Some(FourDEdition::Standalone),
        _ => None,
    }
}

/// Extrait la version majeure (« 19 R4 » → 19, « 20.4.1 » → 20).
pub fn major_version(v: &str) -> Option<u32> {
    let digits: String = v.trim().trim_start_matches(['v', 'V']).chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok().filter(|n| *n >= 11 && *n < 100)
}

impl FourDAdapter<'_> {
    fn structure(&self) -> Option<PathBuf> {
        non_empty(&self.0.structure_path)
    }

    /// Dossier racine de la base : <racine>/Project/X.4DProject → <racine> ; X.4DB → dossier parent.
    pub fn base_root(&self) -> Option<PathBuf> {
        let s = self.structure()?;
        let parent = s.parent()?.to_path_buf();
        let is_project = s.extension().map(|e| e.eq_ignore_ascii_case("4dproject")).unwrap_or(false);
        if is_project && parent.file_name().map(|n| n.eq_ignore_ascii_case("project")).unwrap_or(false) {
            return parent.parent().map(|p| p.to_path_buf());
        }
        if s.extension().map(|e| e.eq_ignore_ascii_case("4dbase")).unwrap_or(false) {
            return Some(s);
        }
        Some(parent)
    }

    fn data_folder(&self) -> Option<PathBuf> {
        non_empty(&self.0.data_path).and_then(|p| p.parent().map(|x| x.to_path_buf()))
    }

    fn resolved_exe(&self) -> Option<PathBuf> {
        platform::resolve_executable(Path::new(self.0.executable_path.trim())).ok()
    }

    pub fn effective_version(&self) -> Option<String> {
        if !self.0.version.trim().is_empty() {
            return Some(self.0.version.trim().to_string());
        }
        self.version()
    }

    fn major(&self) -> Option<u32> {
        major_version(&self.effective_version().unwrap_or_default())
    }

    fn host(&self) -> String {
        host_or_local(&self.0.host)
    }

    /// Arguments construits uniquement à partir d'options documentées.
    pub fn build_args(&self) -> AppResult<Vec<OsString>> {
        let s = self.0;
        let mut args: Vec<OsString> = vec![];
        let structure = self.structure().ok_or_else(|| AppError::Invalid("structure 4D non renseignée".into()))?;
        let ext = structure.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext == "4dproject" || ext == "4dlink" {
            args.push("--project".into());
        }
        args.push(structure.into_os_string());
        if let Some(d) = non_empty(&s.data_path) {
            args.push("--data".into());
            args.push(d.into_os_string());
        }
        match s.opening_mode.trim() {
            "" => {}
            m @ ("interpreted" | "compiled") => {
                args.push("--opening-mode".into());
                args.push(m.into());
            }
            other => return Err(AppError::Invalid(format!("mode d'ouverture inconnu : {other}"))),
        }
        if !s.user_param.is_empty() {
            if s.user_param.starts_with('-') {
                return Err(AppError::Invalid("--user-param ne doit pas commencer par « - » (documentation 4D)".into()));
            }
            args.push("--user-param".into());
            args.push(s.user_param.clone().into());
        }
        if s.headless {
            args.push("--headless".into());
        }
        if s.skip_on_startup {
            if let Some(m) = self.major() {
                if m < 20 {
                    return Err(AppError::Invalid("--skip-onstartup n'existe qu'à partir de 4D v20".into()));
                }
            }
            args.push("--skip-onstartup".into());
        }
        for a in split_args(&s.extra_args)? {
            let opt = a.split('=').next().unwrap_or("");
            if FORBIDDEN.contains(&opt) {
                return Err(AppError::Invalid(format!("l'option {opt} n'est pas compatible avec un serveur administré")));
            }
            if MANAGED.contains(&opt) {
                return Err(AppError::Invalid(format!("l'option {opt} est gérée par un champ dédié du formulaire")));
            }
            args.push(a.into());
        }
        Ok(args)
    }

    fn arg_warnings(&self, v: &mut Validation) {
        let major = self.major();
        let Ok(extra) = split_args(&self.0.extra_args) else { return };
        for a in extra.iter().filter(|a| a.starts_with('-')) {
            let opt = a.split('=').next().unwrap_or("");
            if OPTIONS_V19.contains(&opt) {
                continue;
            }
            if OPTIONS_V20.contains(&opt) {
                if major.map(|m| m < 20).unwrap_or(false) {
                    v.errors.push(format!("{opt} n'est disponible qu'à partir de 4D v20"));
                }
                continue;
            }
            v.warnings.push(format!("{opt} ne figure pas dans la documentation officielle de la ligne de commande 4D"));
        }
    }
}

impl ServiceAdapter for FourDAdapter<'_> {
    fn validate(&self, _ctx: &Ctx) -> Validation {
        let s = self.0;
        let mut v = Validation::default();
        let label = s.edition.label();
        v.require_file(&format!("Application {label}"), &s.executable_path);
        if !s.executable_path.trim().is_empty() && Path::new(s.executable_path.trim()).exists() {
            match platform::resolve_executable(Path::new(s.executable_path.trim())) {
                Ok(exe) => {
                    let n = exe.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    match edition_of_exe_name(&n) {
                        Some(e) if e == s.edition => {}
                        // L'identification des processus repose sur l'édition : une incohérence est bloquante.
                        Some(e) => v.errors.push(format!(
                            "l'application choisie est {} alors que le service est configuré en {label} : changez l'édition ou l'application",
                            e.label()
                        )),
                        None => v.warnings.push(format!("l'exécutable « {n} » ne semble pas être {label}")),
                    }
                }
                Err(e) => v.errors.push(e.to_string()),
            }
        }
        if s.launch_mode == FourDLaunchMode::Service {
            if cfg!(windows) {
                // Documentation 4D : seul 4D Server s'enregistre comme service Windows (menu Fichier).
                if s.edition != FourDEdition::Server {
                    v.errors.push("sous Windows, seul 4D Server peut être lancé comme service : choisissez le mode application".into());
                }
                if s.service.windows_service_name.trim().is_empty() {
                    v.errors.push(
                        "service Windows non choisi : dans 4D Server, utilisez Fichier → Enregistrer l'application comme un Service, puis sélectionnez-le".into(),
                    );
                }
            } else if cfg!(target_os = "macos") {
                v.info.push(format!(
                    "mode service : agent launchd{}{}",
                    if s.service.run_at_login { ", démarrage à l'ouverture de session" } else { "" },
                    if s.service.restart_on_crash { ", relance après un plantage" } else { "" }
                ));
            } else {
                v.errors.push("mode service non pris en charge sur ce système".into());
            }
        }
        if s.edition == FourDEdition::Standalone && s.app_server_port.is_some() {
            v.info.push("4D monoposte n'a pas de serveur d'application : le port correspondant est ignoré".into());
        }
        v.require_file("Structure 4D", &s.structure_path);
        if let Some(st) = self.structure() {
            let ext = st.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !["4dproject", "4db", "4dc", "4dbase", "4dlink"].contains(&ext.as_str()) {
                v.warnings.push(format!("extension de structure inhabituelle : .{ext}"));
            }
        }
        if !s.data_path.trim().is_empty() {
            v.require_file("Fichier de données", &s.data_path);
            if !s.data_path.to_lowercase().ends_with(".4dd") {
                v.warnings.push("le fichier de données devrait avoir l'extension .4DD".into());
            }
        } else {
            v.info.push("aucun fichier de données : 4D ouvrira le dernier fichier de données utilisé".into());
        }
        match self.effective_version() {
            Some(ver) => {
                v.info.push(format!("version 4D : {ver}"));
                if let Some(m) = major_version(&ver) {
                    if m < 19 {
                        v.warnings.push("versions antérieures à 4D v19 non prises en charge officiellement par ce gestionnaire".into());
                    }
                }
            }
            None => v.warnings.push("version 4D inconnue : les options v20+ ne peuvent pas être vérifiées".into()),
        }
        if s.headless && s.shutdown_url.trim().is_empty() {
            v.warnings.push(
                "mode headless sans URL d'arrêt : selon la documentation 4D, une application headless ne peut être fermée que par QUIT 4D ou le gestionnaire de tâches".into(),
            );
        }
        if !s.shutdown_url.trim().is_empty() && !s.shutdown_url.starts_with("http") {
            v.errors.push("l'URL d'arrêt doit commencer par http:// ou https://".into());
        }
        self.arg_warnings(&mut v);
        if let Err(e) = self.build_args() {
            if self.structure().is_some() {
                v.errors.push(e.to_string());
            }
        }
        v
    }

    fn launch(&self, _ctx: &Ctx) -> AppResult<LaunchSpec> {
        let exe = platform::resolve_executable(Path::new(self.0.executable_path.trim()))?;
        Ok(LaunchSpec {
            program: exe,
            args: self.build_args()?,
            cwd: self.base_root().filter(|p| p.is_dir()),
            env: vec![],
            gui_app: true,
            daemonizes: false,
            capture_output: true,
        })
    }

    fn stop_method(&self, _ctx: &Ctx) -> AppResult<StopMethod> {
        let url = self.0.shutdown_url.trim();
        if url.is_empty() {
            Ok(StopMethod::Signal)
        } else {
            Ok(StopMethod::HttpThenSignal(url.to_string()))
        }
    }

    fn identify(&self, p: &ProcInfo, _snap: &Snapshot) -> Identity {
        if edition_of_exe_name(&p.exe_name_lower()) != Some(self.0.edition) {
            return Identity::None;
        }
        let label = self.0.edition.label();
        let exe_ok = match (self.resolved_exe(), &p.exe) {
            (Some(want), Some(have)) => platform::same_path(&want, have),
            _ => false,
        };
        let structure = self.structure();
        let data = non_empty(&self.0.data_path);
        let cmd_struct = structure.as_ref().map(|s| platform::cmdline_contains_path(&p.cmd, s)).unwrap_or(false);
        let cmd_data = data.as_ref().map(|d| platform::cmdline_contains_path(&p.cmd, d)).unwrap_or(false);
        if exe_ok && (cmd_struct || cmd_data) {
            return Identity::Certain("exécutable et structure/données correspondants".into());
        }
        // Instance ouverte depuis le Finder/l'Explorateur : ligne de commande vide.
        // Sous macOS, le fichier de données verrouillé par le processus prouve l'appartenance.
        if exe_ok {
            if let Some(d) = &data {
                if platform::process_has_open_file(p.pid, d) {
                    return Identity::Certain("fichier de données ouvert par le processus".into());
                }
            }
            return Identity::Probable(format!("même exécutable {label}, structure non vérifiable"));
        }
        if cmd_struct {
            return Identity::Probable("structure correspondante, autre exécutable".into());
        }
        Identity::Probable(format!("processus {label} non associé"))
    }

    fn configured_ports(&self) -> Vec<PortSpec> {
        let s = self.0;
        let mut v = vec![];
        let mut add = |label: &str, p: Option<u16>| {
            if let Some(port) = p {
                v.push(PortSpec { label: label.into(), port });
            }
        };
        if s.edition == FourDEdition::Server {
            add("Serveur d'application", s.app_server_port);
        }
        add("Serveur SQL", s.sql_port);
        add("Web HTTP", s.http_port);
        add("Web HTTPS", s.https_port);
        v
    }

    fn default_health(&self) -> Option<(HealthKind, String)> {
        if let Some(p) = self.0.http_port {
            return Some((HealthKind::Http, format!("http://{}:{p}/", self.host())));
        }
        if let Some(p) = self.0.https_port {
            return Some((HealthKind::Http, format!("https://{}:{p}/", self.host())));
        }
        let tcp = if self.0.edition == FourDEdition::Server { self.0.app_server_port } else { None };
        tcp.or(self.0.sql_port).map(|p| (HealthKind::Tcp, format!("{}:{p}", self.host())))
    }

    fn log_files(&self, ctx: &Ctx) -> Vec<(String, PathBuf)> {
        let (out, err) = capture_files(ctx);
        let mut v = vec![("stdout".to_string(), out), ("stderr".to_string(), err)];
        let mut dirs = vec![];
        if let Some(r) = self.base_root() {
            dirs.push(r.join("Logs"));
        }
        if let Some(d) = self.data_folder() {
            dirs.push(d.join("Logs"));
        }
        dirs.dedup();
        for d in dirs {
            v.extend(recent_logs(&d, 6));
        }
        v
    }

    fn version(&self) -> Option<String> {
        let p = Path::new(self.0.executable_path.trim());
        if self.0.executable_path.trim().is_empty() || !p.exists() {
            return None;
        }
        platform::file_version(p)
    }

    fn folders(&self) -> Vec<(String, PathBuf)> {
        let mut v = vec![];
        if let Some(r) = self.structure().and_then(|s| s.parent().map(|p| p.to_path_buf())) {
            v.push(("structure".into(), r));
        }
        if let Some(d) = self.data_folder() {
            v.push(("data".into(), d));
        }
        if let Some(r) = self.base_root() {
            let l = r.join("Logs");
            if l.is_dir() {
                v.push(("logs".into(), l));
            }
        }
        v
    }

    fn web_url(&self, https: bool) -> Option<String> {
        if https {
            self.0.https_port.map(|p| format!("https://{}:{p}/", self.host()))
        } else {
            self.0.http_port.map(|p| format!("http://{}:{p}/", self.host()))
        }
    }
}

/// Fichiers de logs les plus récents d'un dossier (.txt, .log).
pub fn recent_logs(dir: &Path, max: usize) -> Vec<(String, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            (n.ends_with(".txt") || n.ends_with(".log")) && e.path().is_file()
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    files.into_iter().take(max).map(|(_, p)| (p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(dir: &Path) -> FourDSettings {
        let proj = dir.join("Ma Base").join("Project");
        std::fs::create_dir_all(&proj).unwrap();
        let st = proj.join("Ma Base.4DProject");
        std::fs::write(&st, "{}").unwrap();
        let data = dir.join("Données").join("data.4DD");
        std::fs::create_dir_all(data.parent().unwrap()).unwrap();
        std::fs::write(&data, "").unwrap();
        FourDSettings {
            structure_path: st.to_string_lossy().into(),
            data_path: data.to_string_lossy().into(),
            version: "19 R4".into(),
            ..Default::default()
        }
    }

    #[test]
    fn version_parsing() {
        assert_eq!(major_version("19 R4"), Some(19));
        assert_eq!(major_version("v20R7"), Some(20));
        assert_eq!(major_version("21.0.1"), Some(21));
        assert_eq!(major_version(""), None);
        assert_eq!(major_version("0.0.0"), None);
    }

    #[test]
    fn args_follow_documentation() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = settings(dir.path());
        s.headless = true;
        s.opening_mode = "compiled".into();
        let a = FourDAdapter(&s);
        let args: Vec<String> = a.build_args().unwrap().iter().map(|x| x.to_string_lossy().to_string()).collect();
        assert_eq!(args[0], "--project");
        assert!(args[1].ends_with("Ma Base.4DProject"));
        assert_eq!(args[2], "--data");
        assert!(args.contains(&"--headless".to_string()));
        assert!(args.windows(2).any(|w| w[0] == "--opening-mode" && w[1] == "compiled"));
        assert_eq!(a.base_root().unwrap(), dir.path().join("Ma Base"));
    }

    #[test]
    fn v20_options_rejected_on_v19() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = settings(dir.path());
        s.skip_on_startup = true;
        assert!(FourDAdapter(&s).build_args().is_err());
        s.version = "20 R2".into();
        assert!(FourDAdapter(&s).build_args().is_ok());
        s.skip_on_startup = false;
        s.version = "19".into();
        s.extra_args = "--startup-method Init --inventee".into();
        let v = FourDAdapter(&s).validate(&Ctx { id: "x", capture_dir: dir.path() });
        assert!(v.errors.iter().any(|e| e.contains("--startup-method")));
        assert!(v.warnings.iter().any(|w| w.contains("--inventee")));
    }

    #[test]
    fn edition_from_executable_name() {
        assert_eq!(edition_of_exe_name("4D Server"), Some(FourDEdition::Server));
        assert_eq!(edition_of_exe_name("4D Server.exe"), Some(FourDEdition::Server));
        assert_eq!(edition_of_exe_name("4D"), Some(FourDEdition::Standalone));
        assert_eq!(edition_of_exe_name("4d.exe"), Some(FourDEdition::Standalone));
        assert_eq!(edition_of_exe_name("4D Volume Desktop"), None);
        assert_eq!(edition_of_exe_name("4DHelper"), None);
    }

    #[test]
    fn standalone_edition() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = settings(dir.path());
        s.edition = FourDEdition::Standalone;
        s.app_server_port = Some(19813);
        s.sql_port = Some(19812);
        s.http_port = Some(8080);
        let a = FourDAdapter(&s);
        // Même ligne de commande que 4D Server.
        let args: Vec<String> = a.build_args().unwrap().iter().map(|x| x.to_string_lossy().to_string()).collect();
        assert_eq!(args[0], "--project");
        // Pas de serveur d'application en monoposte.
        let ports: Vec<u16> = a.configured_ports().iter().map(|p| p.port).collect();
        assert_eq!(ports, vec![19812, 8080]);
        // Un exécutable 4D Server est refusé pour un service monoposte.
        let app = dir.path().join("4D Server.exe");
        std::fs::write(&app, "").unwrap();
        s.executable_path = app.to_string_lossy().into();
        let v = FourDAdapter(&s).validate(&Ctx { id: "x", capture_dir: dir.path() });
        assert!(v.errors.iter().any(|e| e.contains("configuré en 4D monoposte")), "{:?}", v.errors);
    }

    #[test]
    fn forbidden_and_managed_extra_args() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = settings(dir.path());
        s.extra_args = "--utility".into();
        assert!(FourDAdapter(&s).build_args().is_err());
        s.extra_args = "--data autre.4DD".into();
        assert!(FourDAdapter(&s).build_args().is_err());
        s.extra_args = String::new();
        s.user_param = "-x".into();
        assert!(FourDAdapter(&s).build_args().is_err());
    }
}
