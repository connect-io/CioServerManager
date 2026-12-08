//! Instantané réel du système : processus (sysinfo) et sockets en écoute (netstat2).

use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

#[derive(Debug, Clone)]
pub struct ProcInfo {
    pub pid: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub exe: Option<PathBuf>,
    pub cmd: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Secondes depuis l'époque Unix (sert à vérifier l'identité d'un PID).
    pub start_time: u64,
    pub cpu: f32,
    pub memory: u64,
}

impl ProcInfo {
    pub fn name_lower(&self) -> String {
        self.name.to_lowercase()
    }
    pub fn exe_name_lower(&self) -> String {
        self.exe.as_ref().and_then(|e| e.file_name()).map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_else(|| self.name_lower())
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct ListeningSocket {
    pub protocol: &'static str,
    pub ip: String,
    pub port: u16,
    pub pid: Option<u32>,
}

#[derive(Default, Clone)]
pub struct Snapshot {
    pub procs: HashMap<u32, ProcInfo>,
    pub children: HashMap<u32, Vec<u32>>,
    pub sockets: Vec<ListeningSocket>,
    pub cpu_count: usize,
    pub total_memory: u64,
}

impl Snapshot {
    /// PID racine + descendants (ordre largeur d'abord).
    pub fn tree(&self, root: u32) -> Vec<u32> {
        let mut out = vec![root];
        let mut i = 0;
        while i < out.len() {
            if let Some(ch) = self.children.get(&out[i]) {
                for c in ch {
                    if !out.contains(c) {
                        out.push(*c);
                    }
                }
            }
            i += 1;
        }
        out.retain(|p| self.procs.contains_key(p));
        out
    }

    pub fn sockets_of(&self, pids: &[u32]) -> Vec<ListeningSocket> {
        let mut v: Vec<ListeningSocket> =
            self.sockets.iter().filter(|s| s.pid.map(|p| pids.contains(&p)).unwrap_or(false)).cloned().collect();
        v.sort_by(|a, b| a.port.cmp(&b.port).then(a.ip.cmp(&b.ip)));
        v.dedup_by(|a, b| a.port == b.port && a.ip == b.ip);
        v
    }

    /// Processus en écoute sur un port TCP (toutes adresses).
    pub fn port_owners(&self, port: u16) -> Vec<&ListeningSocket> {
        self.sockets.iter().filter(|s| s.port == port && s.protocol == "tcp").collect()
    }
}

pub struct SysMonitor {
    sys: System,
}

impl Default for SysMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl SysMonitor {
    pub fn new() -> Self {
        Self { sys: System::new() }
    }

    pub fn refresh(&mut self) -> Snapshot {
        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet);
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        self.sys.refresh_memory();
        let cpu_count = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);

        let mut procs = HashMap::with_capacity(self.sys.processes().len());
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (pid, p) in self.sys.processes() {
            // Ignore les threads (Linux) : seuls les processus nous intéressent.
            // Les processus zombies (terminés, non encore récupérés) sont considérés comme arrêtés.
            if p.thread_kind().is_some() || p.status() == ProcessStatus::Zombie {
                continue;
            }
            let pid = pid.as_u32();
            let parent = p.parent().map(|pp| pp.as_u32());
            if let Some(pp) = parent {
                children.entry(pp).or_default().push(pid);
            }
            procs.insert(
                pid,
                ProcInfo {
                    pid,
                    parent,
                    name: p.name().to_string_lossy().to_string(),
                    exe: p.exe().map(|e| e.to_path_buf()),
                    cmd: p.cmd().iter().map(|s| s.to_string_lossy().to_string()).collect(),
                    cwd: p.cwd().map(|c| c.to_path_buf()),
                    start_time: p.start_time(),
                    cpu: p.cpu_usage(),
                    memory: p.memory(),
                },
            );
        }
        Snapshot { procs, children, sockets: listening_sockets(), cpu_count, total_memory: self.sys.total_memory() }
    }

    /// Informations fraîches sur un seul PID (vérification d'identité avant arrêt).
    pub fn refresh_pid(&mut self, pid: u32) -> Option<ProcInfo> {
        let p = Pid::from_u32(pid);
        let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always).with_cmd(UpdateKind::Always).with_cwd(UpdateKind::Always);
        self.sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[p]), true, kind);
        let pr = self.sys.process(p)?;
        if pr.status() == ProcessStatus::Zombie {
            return None;
        }
        Some(ProcInfo {
            pid,
            parent: pr.parent().map(|pp| pp.as_u32()),
            name: pr.name().to_string_lossy().to_string(),
            exe: pr.exe().map(|e| e.to_path_buf()),
            cmd: pr.cmd().iter().map(|s| s.to_string_lossy().to_string()).collect(),
            cwd: pr.cwd().map(|c| c.to_path_buf()),
            start_time: pr.start_time(),
            cpu: pr.cpu_usage(),
            memory: pr.memory(),
        })
    }
}

/// Sockets TCP en écoute (IPv4 et IPv6) avec le PID propriétaire.
pub fn listening_sockets() -> Vec<ListeningSocket> {
    use netstat2::{get_sockets_info, AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState};
    let af = AddressFamilyFlags::IPV4 | AddressFamilyFlags::IPV6;
    let Ok(infos) = get_sockets_info(af, ProtocolFlags::TCP) else {
        return vec![];
    };
    let mut out = Vec::new();
    for si in infos {
        if let ProtocolSocketInfo::Tcp(t) = &si.protocol_socket_info {
            if t.state != TcpState::Listen {
                continue;
            }
            let pids = if si.associated_pids.is_empty() { vec![None] } else { si.associated_pids.iter().map(|p| Some(*p)).collect() };
            for pid in pids {
                out.push(ListeningSocket { protocol: "tcp", ip: t.local_addr.to_string(), port: t.local_port, pid });
            }
        }
    }
    out.sort_by(|a, b| a.port.cmp(&b.port).then(a.ip.cmp(&b.ip)));
    out.dedup();
    out
}

/// Vérifie si un port TCP peut être ouvert localement (tentative de bind).
pub fn port_is_free(port: u16) -> bool {
    use std::net::TcpListener;
    TcpListener::bind(("0.0.0.0", port)).is_ok() && TcpListener::bind(("127.0.0.1", port)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_own_listening_socket() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let mut m = SysMonitor::new();
        let snap = m.refresh();
        let me = std::process::id();
        assert!(snap.procs.contains_key(&me));
        let owners = snap.port_owners(port);
        assert!(owners.iter().any(|s| s.pid == Some(me)), "socket {port} non détecté");
        assert!(!port_is_free(port));
        assert!(snap.tree(me).contains(&me));
    }
}
