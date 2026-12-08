//! Adaptateur Node.js (node, npm, npx, pnpm, yarn, bun — y compris Next.js).
//! La commande saisie est découpée en arguments et le programme doit appartenir à une
//! liste autorisée : aucune commande arbitraire n'est transmise à un shell.

use super::*;
use crate::config::{NodeMode, NodeSettings};
use crate::health::parse_env_file;
use crate::platform;

pub struct NodeAdapter<'a>(pub &'a NodeSettings);

pub const ALLOWED_PROGRAMS: &[&str] = &["node", "npm", "npx", "pnpm", "yarn", "bun"];

#[derive(Debug, PartialEq)]
pub struct ParsedCommand {
    pub program: String,
    pub args: Vec<String>,
}

/// Valide et découpe la commande de démarrage.
pub fn parse_command(cmd: &str) -> AppResult<ParsedCommand> {
    let parts = split_args(cmd)?;
    let Some((first, rest)) = parts.split_first() else {
        return Err(AppError::Invalid("commande de démarrage vide".into()));
    };
    let stem = Path::new(first).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !ALLOWED_PROGRAMS.contains(&stem.as_str()) {
        return Err(AppError::Invalid(format!("programme « {first} » non autorisé (autorisés : {})", ALLOWED_PROGRAMS.join(", "))));
    }
    // Opérateurs de shell : sans effet ici (pas de shell), donc forcément une erreur de saisie.
    for a in rest {
        if matches!(a.as_str(), "&&" | "||" | ";" | "|" | ">" | ">>" | "<" | "&") {
            return Err(AppError::Invalid(format!("opérateur de shell « {a} » non pris en charge : utilisez un script package.json")));
        }
    }
    Ok(ParsedCommand { program: first.clone(), args: rest.to_vec() })
}

impl NodeAdapter<'_> {
    pub fn node_exe(&self) -> Option<PathBuf> {
        non_empty(&self.0.node_path).or_else(|| platform::which("node"))
    }

    fn node_dir(&self) -> Option<PathBuf> {
        self.node_exe().and_then(|n| n.parent().map(|p| p.to_path_buf()))
    }

    fn cwd(&self) -> Option<PathBuf> {
        non_empty(&self.0.working_dir).or_else(|| non_empty(&self.0.project_dir))
    }

    /// Résout le programme : d'abord à côté de l'exécutable node choisi, puis dans le PATH.
    pub fn resolve_program(&self, program: &str) -> AppResult<PathBuf> {
        let p = Path::new(program);
        if p.is_absolute() {
            return if p.is_file() { Ok(p.to_path_buf()) } else { Err(AppError::Invalid(format!("introuvable : {program}"))) };
        }
        if program == "node" {
            return self.node_exe().ok_or_else(|| AppError::Invalid("exécutable node introuvable".into()));
        }
        if let Some(dir) = self.node_dir() {
            let names: Vec<String> = if cfg!(windows) {
                vec![format!("{program}.cmd"), format!("{program}.exe"), program.to_string()]
            } else {
                vec![program.to_string()]
            };
            for n in names {
                let c = dir.join(n);
                if c.is_file() {
                    return Ok(c);
                }
            }
        }
        platform::which(program).ok_or_else(|| AppError::Invalid(format!("« {program} » introuvable (ni à côté de node, ni dans le PATH)")))
    }

    fn env(&self) -> AppResult<Vec<(String, String)>> {
        let s = self.0;
        let mut env: Vec<(String, String)> = vec![];
        let mut set = |k: &str, v: String| {
            env.retain(|(ek, _)| ek != k);
            env.push((k.to_string(), v));
        };
        set(
            "NODE_ENV",
            match s.mode {
                NodeMode::Production => "production".into(),
                NodeMode::Development => "development".into(),
            },
        );
        if !s.host.trim().is_empty() {
            set("HOST", s.host.trim().to_string());
            set("HOSTNAME", s.host.trim().to_string());
        }
        if let Some(f) = non_empty(&s.env_file) {
            let f = if f.is_relative() { self.cwd().map(|c| c.join(&f)).unwrap_or(f) } else { f };
            let text =
                std::fs::read_to_string(&f).map_err(|e| AppError::Invalid(format!("fichier .env illisible ({}) : {e}", f.display())))?;
            for (k, v) in parse_env_file(&text) {
                set(&k, v);
            }
        }
        // Le port configuré est celui surveillé : il prime sur le fichier .env.
        if let Some(p) = s.port {
            set("PORT", p.to_string());
        }
        for v in &s.env {
            if v.key.trim().is_empty() {
                continue;
            }
            if !v.key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(AppError::Invalid(format!("nom de variable invalide : {}", v.key)));
            }
            set(v.key.trim(), v.value.clone());
        }
        // Le dossier de node passe en tête du PATH : les scripts npm utilisent la même version.
        if let Some(dir) = self.node_dir() {
            let mut paths = vec![dir];
            if let Some(old) = std::env::var_os("PATH") {
                paths.extend(std::env::split_paths(&old));
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                set("PATH", joined.to_string_lossy().to_string());
            }
        }
        Ok(env)
    }

    fn is_next_project(&self) -> bool {
        let Some(dir) = non_empty(&self.0.project_dir) else { return false };
        std::fs::read_to_string(dir.join("package.json")).map(|t| t.contains("\"next\"")).unwrap_or(false)
    }

    fn host(&self) -> String {
        host_or_local(&self.0.host)
    }
}

impl ServiceAdapter for NodeAdapter<'_> {
    fn validate(&self, _ctx: &Ctx) -> Validation {
        let s = self.0;
        let mut v = Validation::default();
        match self.node_exe() {
            Some(n) if n.is_file() => {}
            Some(n) => v.errors.push(format!("exécutable node introuvable : {}", n.display())),
            None => v.errors.push("exécutable node non renseigné et absent du PATH".into()),
        }
        v.require_file("Dossier du projet", &s.project_dir);
        v.optional_file("Répertoire de travail", &s.working_dir);
        match parse_command(&s.command) {
            Ok(c) => {
                if let Err(e) = self.resolve_program(&c.program) {
                    v.errors.push(e.to_string());
                }
                if c.program.ends_with("npm") || c.program.ends_with("pnpm") || c.program.ends_with("yarn") {
                    if let Some(dir) = non_empty(&s.project_dir) {
                        let pkg = dir.join("package.json");
                        if !pkg.is_file() {
                            v.errors.push("package.json absent du dossier du projet".into());
                        } else if let Some(script) = script_name(&c) {
                            let text = std::fs::read_to_string(&pkg).unwrap_or_default();
                            let has = serde_json::from_str::<serde_json::Value>(&text)
                                .ok()
                                .and_then(|j| j.get("scripts").and_then(|x| x.get(&script)).map(|_| ()))
                                .is_some();
                            if !has {
                                v.errors.push(format!("script « {script} » absent de package.json"));
                            }
                        }
                    }
                }
            }
            Err(e) => v.errors.push(e.to_string()),
        }
        if !s.env_file.trim().is_empty() {
            let f = PathBuf::from(s.env_file.trim());
            let f = if f.is_relative() { self.cwd().map(|c| c.join(&f)).unwrap_or(f) } else { f };
            if !f.is_file() {
                v.errors.push(format!("fichier .env introuvable : {}", f.display()));
            }
        }
        if let Err(e) = self.env() {
            if s.env_file.trim().is_empty() {
                v.errors.push(e.to_string());
            }
        }
        if self.is_next_project() {
            v.info.push("projet Next.js détecté".into());
            if s.mode == NodeMode::Production && s.command.contains("dev") {
                v.warnings.push("mode production avec une commande « dev »".into());
            }
        }
        if s.port.is_none() {
            v.warnings.push("aucun port configuré : la vérification HTTP sera désactivée".into());
        }
        v
    }

    fn launch(&self, _ctx: &Ctx) -> AppResult<LaunchSpec> {
        let c = parse_command(&self.0.command)?;
        let program = self.resolve_program(&c.program)?;
        Ok(LaunchSpec {
            program,
            args: c.args.into_iter().map(OsString::from).collect(),
            cwd: self.cwd(),
            env: self.env()?,
            gui_app: false,
            daemonizes: false,
            capture_output: true,
        })
    }

    fn stop_method(&self, _ctx: &Ctx) -> AppResult<StopMethod> {
        Ok(StopMethod::Signal)
    }

    fn identify(&self, p: &ProcInfo, snap: &Snapshot) -> Identity {
        let n = p.exe_name_lower();
        if !(n == "node" || n == "node.exe" || n == "bun" || n == "bun.exe") {
            return Identity::None;
        }
        let Some(dir) = self.cwd() else { return Identity::None };
        let cwd_ok = p.cwd.as_ref().map(|c| platform::same_path(c, &dir)).unwrap_or(false) || platform::cmdline_contains_path(&p.cmd, &dir);
        if !cwd_ok {
            return Identity::None;
        }
        // Racine de l'arborescence uniquement (npm → node).
        if let Some(parent) = p.parent.and_then(|pp| snap.procs.get(&pp)) {
            let pn = parent.exe_name_lower();
            let parent_cwd_ok = parent.cwd.as_ref().map(|c| platform::same_path(c, &dir)).unwrap_or(false);
            if (pn == "node" || pn == "node.exe") && parent_cwd_ok {
                return Identity::None;
            }
        }
        if let Some(port) = self.0.port {
            let tree = snap.tree(p.pid);
            if snap.sockets_of(&tree).iter().any(|s| s.port == port) {
                return Identity::Certain("processus node du projet en écoute sur le port configuré".into());
            }
        }
        Identity::Probable("processus node dans le dossier du projet".into())
    }

    fn configured_ports(&self) -> Vec<PortSpec> {
        self.0.port.map(|p| vec![PortSpec { label: "Application".into(), port: p }]).unwrap_or_default()
    }

    fn default_health(&self) -> Option<(HealthKind, String)> {
        self.0.port.map(|p| (HealthKind::Http, format!("http://{}:{p}/", self.host())))
    }

    fn log_files(&self, ctx: &Ctx) -> Vec<(String, PathBuf)> {
        let (o, e) = capture_files(ctx);
        vec![("stdout".into(), o), ("stderr".into(), e)]
    }

    fn version(&self) -> Option<String> {
        first_line_version(NativeCmd { program: self.node_exe()?, args: vec!["--version".into()], cwd: None, env: vec![] })
    }

    fn folders(&self) -> Vec<(String, PathBuf)> {
        non_empty(&self.0.project_dir).map(|p| vec![("project".into(), p)]).unwrap_or_default()
    }

    fn config_file(&self) -> Option<PathBuf> {
        non_empty(&self.0.project_dir).map(|p| p.join("package.json")).filter(|p| p.is_file())
    }

    fn web_url(&self, https: bool) -> Option<String> {
        let scheme = if https { "https" } else { "http" };
        self.0.port.map(|p| format!("{scheme}://{}:{p}/", self.host()))
    }
}

/// Nom du script npm/pnpm/yarn invoqué (« npm run dev » → dev, « npm start » → start, « yarn start » → start).
fn script_name(c: &ParsedCommand) -> Option<String> {
    let args: Vec<&str> = c.args.iter().map(|s| s.as_str()).filter(|a| !a.starts_with('-')).collect();
    match args.as_slice() {
        ["run", name, ..] | ["run-script", name, ..] => Some(name.to_string()),
        ["start", ..] => Some("start".into()),
        [name, ..] if c.program.ends_with("yarn") || c.program.ends_with("pnpm") => {
            (!matches!(*name, "install" | "add" | "exec" | "dlx")).then(|| name.to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_allowlist() {
        assert_eq!(
            parse_command("npm run start:prod").unwrap(),
            ParsedCommand { program: "npm".into(), args: vec!["run".into(), "start:prod".into()] }
        );
        assert!(parse_command("node server.js").is_ok());
        assert!(parse_command("pnpm start").is_ok());
        assert!(parse_command("yarn start").is_ok());
        assert!(parse_command("bash -c 'rm -rf /'").is_err());
        assert!(parse_command("npm run build && npm start").is_err());
        assert!(parse_command("").is_err());
    }

    #[test]
    fn script_names() {
        let s = |c: &str| script_name(&parse_command(c).unwrap());
        assert_eq!(s("npm run dev").as_deref(), Some("dev"));
        assert_eq!(s("npm start").as_deref(), Some("start"));
        assert_eq!(s("yarn start").as_deref(), Some("start"));
        assert_eq!(s("pnpm start").as_deref(), Some("start"));
        assert_eq!(s("node server.js"), None);
    }

    #[test]
    fn env_merging() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".env"), "A=from_file\nPORT=1\n").unwrap();
        let s = NodeSettings {
            project_dir: dir.path().to_string_lossy().into(),
            env_file: ".env".into(),
            env: vec![crate::config::EnvVar { key: "A".into(), value: "override".into() }],
            port: Some(4321),
            mode: NodeMode::Development,
            ..Default::default()
        };
        let env = NodeAdapter(&s).env().unwrap();
        let get = |k: &str| env.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(get("A").as_deref(), Some("override"));
        assert_eq!(get("PORT").as_deref(), Some("4321"));
        assert_eq!(get("NODE_ENV").as_deref(), Some("development"));
    }
}
