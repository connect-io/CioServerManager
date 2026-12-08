//! Console de logs : suivi en temps réel de fichiers, tampon circulaire, niveaux, rotation.

use chrono::Local;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const BUFFER_PER_SERVICE: usize = 3000;
/// Historique relu à l'ajout d'un fichier.
const INITIAL_TAIL_BYTES: u64 = 32 * 1024;
const MAX_READ_PER_TICK: u64 = 512 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub seq: u64,
    pub ts: String,
    pub service_id: String,
    /// Source : « stdout », « stderr », « error.log », « application »…
    pub source: String,
    pub level: LogLevel,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LogFilter {
    pub service_ids: Vec<String>,
    pub min_level: Option<LogLevel>,
    pub search: String,
    pub limit: Option<usize>,
    pub after_seq: Option<u64>,
}

impl LogFilter {
    pub fn matches(&self, l: &LogLine) -> bool {
        if !self.service_ids.is_empty() && !self.service_ids.contains(&l.service_id) {
            return false;
        }
        if let Some(min) = self.min_level {
            if l.level < min {
                return false;
            }
        }
        if let Some(after) = self.after_seq {
            if l.seq <= after {
                return false;
            }
        }
        self.search.is_empty() || l.text.to_lowercase().contains(&self.search.to_lowercase())
    }
}

/// Détermine le niveau de gravité d'une ligne par mots-clés usuels
/// (Nginx : [emerg]/[crit]/[error]/[warn], PostgreSQL : FATAL/ERROR/WARNING, Node : Error…).
pub fn classify(text: &str, source: &str) -> LogLevel {
    let t = text.to_lowercase();
    let has = |k: &str| t.contains(k);
    if has("[emerg]")
        || has("[alert]")
        || has("[crit]")
        || has("[error]")
        || has("fatal")
        || has("panic:")
        || has("error:")
        || has("error ")
        || has("erreur")
        || has("exception")
        || has("uncaught")
        || has("err!")
        || has("econnrefused")
        || has("eaddrinuse")
        || t.starts_with("error")
    {
        return LogLevel::Error;
    }
    if has("[warn]") || has("warning") || has("warn ") || has("warn:") || has("deprecat") || has("avertissement") {
        return LogLevel::Warn;
    }
    if has("[debug]") || has("debug:") || t.starts_with("debug") {
        return LogLevel::Debug;
    }
    // stderr sans mot-clé : souvent des avertissements (npm, Next.js).
    if source == "stderr" {
        return LogLevel::Warn;
    }
    LogLevel::Info
}

struct Tailer {
    service_id: String,
    source: String,
    path: PathBuf,
    offset: u64,
    partial: String,
}

pub struct LogHub {
    seq: AtomicU64,
    buffers: Mutex<HashMap<String, VecDeque<LogLine>>>,
    tailers: Mutex<Vec<Tailer>>,
}

impl Default for LogHub {
    fn default() -> Self {
        Self::new()
    }
}

impl LogHub {
    pub fn new() -> Self {
        Self { seq: AtomicU64::new(0), buffers: Mutex::new(HashMap::new()), tailers: Mutex::new(vec![]) }
    }

    pub fn push(&self, service_id: &str, source: &str, text: &str, level: Option<LogLevel>) -> LogLine {
        let line = LogLine {
            seq: self.seq.fetch_add(1, Ordering::SeqCst) + 1,
            ts: Local::now().to_rfc3339(),
            service_id: service_id.to_string(),
            source: source.to_string(),
            level: level.unwrap_or_else(|| classify(text, source)),
            text: text.to_string(),
        };
        let mut b = self.buffers.lock();
        let q = b.entry(service_id.to_string()).or_default();
        if q.len() >= BUFFER_PER_SERVICE {
            q.pop_front();
        }
        q.push_back(line.clone());
        line
    }

    pub fn query(&self, f: &LogFilter) -> Vec<LogLine> {
        let b = self.buffers.lock();
        let mut out: Vec<LogLine> = b.values().flat_map(|q| q.iter()).filter(|l| f.matches(l)).cloned().collect();
        out.sort_by_key(|l| l.seq);
        if let Some(limit) = f.limit {
            if out.len() > limit {
                out.drain(0..out.len() - limit);
            }
        }
        out
    }

    pub fn clear(&self, service_id: Option<&str>) {
        let mut b = self.buffers.lock();
        match service_id {
            Some(id) => {
                b.remove(id);
            }
            None => b.clear(),
        }
    }

    /// Synchronise la liste des fichiers suivis pour un service.
    pub fn set_files(&self, service_id: &str, files: Vec<(String, PathBuf)>) {
        let mut t = self.tailers.lock();
        t.retain(|x| x.service_id != service_id || files.iter().any(|(_, p)| *p == x.path));
        for (source, path) in files {
            if t.iter().any(|x| x.service_id == service_id && x.path == path) {
                continue;
            }
            let len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            t.push(Tailer {
                service_id: service_id.to_string(),
                source,
                path,
                offset: len.saturating_sub(INITIAL_TAIL_BYTES),
                partial: String::new(),
            });
        }
    }

    pub fn remove_service(&self, service_id: &str) {
        self.tailers.lock().retain(|x| x.service_id != service_id);
    }

    pub fn files_of(&self, service_id: &str) -> Vec<(String, PathBuf)> {
        self.tailers.lock().iter().filter(|t| t.service_id == service_id).map(|t| (t.source.clone(), t.path.clone())).collect()
    }

    /// Lit les nouvelles lignes de tous les fichiers suivis.
    pub fn poll(&self) -> Vec<LogLine> {
        let mut new_lines = vec![];
        let mut pending: Vec<(String, String, String)> = vec![];
        {
            let mut tailers = self.tailers.lock();
            for t in tailers.iter_mut() {
                let Ok(meta) = fs::metadata(&t.path) else { continue };
                let len = meta.len();
                if len < t.offset {
                    // Fichier tronqué ou remplacé (rotation) : reprise au début.
                    t.offset = 0;
                    t.partial.clear();
                }
                if len == t.offset {
                    continue;
                }
                let Ok(mut f) = File::open(&t.path) else { continue };
                if f.seek(SeekFrom::Start(t.offset)).is_err() {
                    continue;
                }
                let to_read = (len - t.offset).min(MAX_READ_PER_TICK);
                let mut buf = vec![0u8; to_read as usize];
                let Ok(n) = f.read(&mut buf) else { continue };
                buf.truncate(n);
                t.offset += n as u64;
                let chunk = decode(&buf);
                let mut text = std::mem::take(&mut t.partial);
                text.push_str(&chunk);
                let ends_nl = text.ends_with('\n');
                let mut parts: Vec<&str> = text.split('\n').collect();
                if !ends_nl {
                    t.partial = parts.pop().unwrap_or("").to_string();
                }
                for p in parts {
                    let p = p.trim_end_matches('\r');
                    if !p.trim().is_empty() {
                        pending.push((t.service_id.clone(), t.source.clone(), p.to_string()));
                    }
                }
            }
        }
        for (sid, src, text) in pending {
            new_lines.push(self.push(&sid, &src, &text, None));
        }
        new_lines
    }
}

/// Décodage tolérant : UTF-8, sinon UTF-16 (fichiers Windows), sinon remplacement.
fn decode(buf: &[u8]) -> String {
    match std::str::from_utf8(buf) {
        Ok(s) => s.to_string(),
        Err(_) => {
            if buf.len() >= 2 && buf.len() % 2 == 0 && buf.iter().skip(1).step_by(2).filter(|b| **b == 0).count() > buf.len() / 4 {
                let u16s: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&u16s)
            } else {
                String::from_utf8_lossy(buf).to_string()
            }
        }
    }
}

/// Ouvre un fichier de capture en ajout (stdout/stderr d'un service).
pub fn open_capture(path: &Path) -> std::io::Result<File> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

/// Rotation par copie puis troncature : le processus peut continuer d'écrire
/// dans le même descripteur (ouvert en ajout) sans interruption.
pub fn rotate_file(path: &Path, keep: u32, force: bool, max_bytes: u64) -> std::io::Result<bool> {
    let Ok(meta) = fs::metadata(path) else { return Ok(false) };
    if !force && meta.len() < max_bytes {
        return Ok(false);
    }
    if meta.len() == 0 {
        return Ok(false);
    }
    let keep = keep.max(1);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let numbered = |i: u32| path.with_file_name(format!("{name}.{i}"));
    let _ = fs::remove_file(numbered(keep));
    for i in (1..keep).rev() {
        let from = numbered(i);
        if from.exists() {
            let _ = fs::rename(&from, numbered(i + 1));
        }
    }
    fs::copy(path, numbered(1))?;
    OpenOptions::new().write(true).open(path)?.set_len(0)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn classify_levels() {
        assert_eq!(classify("2024/01/01 [emerg] 1#0: bind() failed", "error.log"), LogLevel::Error);
        assert_eq!(classify("FATAL:  database system is shutting down", "log"), LogLevel::Error);
        assert_eq!(classify("WARNING:  could not open", "log"), LogLevel::Warn);
        assert_eq!(classify("Server listening on 3000", "stdout"), LogLevel::Info);
        assert_eq!(classify("npm notice", "stderr"), LogLevel::Warn);
    }

    #[test]
    fn tail_follows_appends_and_truncation() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("svc été.log");
        fs::write(&p, "ancienne ligne\n").unwrap();
        let hub = LogHub::new();
        hub.set_files("s1", vec![("stdout".into(), p.clone())]);
        let l = hub.poll();
        assert_eq!(l.len(), 1);
        let mut f = OpenOptions::new().append(true).open(&p).unwrap();
        write!(f, "ligne 1\nligne 2 incomplète").unwrap();
        let l = hub.poll();
        assert_eq!(l.len(), 1);
        writeln!(f, " fin").unwrap();
        let l = hub.poll();
        assert_eq!(l[0].text, "ligne 2 incomplète fin");
        // Rotation
        assert!(rotate_file(&p, 3, true, 0).unwrap());
        assert!(dir.path().join("svc été.log.1").exists());
        writeln!(f, "après rotation").unwrap();
        let l = hub.poll();
        assert_eq!(l.last().unwrap().text, "après rotation");

        let q = hub.query(&LogFilter { search: "ROTATION".into(), ..Default::default() });
        assert_eq!(q.len(), 1);
        let q = hub.query(&LogFilter { service_ids: vec!["autre".into()], ..Default::default() });
        assert!(q.is_empty());
    }
}
