//! Vérifications de disponibilité : TCP et HTTP(S).

use serde::Serialize;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Health {
    /// Pas de vérification configurée ou service arrêté.
    Unknown,
    Healthy,
    Unhealthy,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResult {
    pub health: Health,
    pub detail: String,
    pub latency_ms: Option<u64>,
    pub checked_at: String,
}

impl HealthResult {
    pub fn unknown() -> Self {
        Self { health: Health::Unknown, detail: String::new(), latency_ms: None, checked_at: String::new() }
    }
}

fn now() -> String {
    chrono::Local::now().to_rfc3339()
}

pub fn check_tcp(target: &str, timeout: Duration) -> HealthResult {
    let start = Instant::now();
    let addrs: Vec<SocketAddr> = match target.to_socket_addrs() {
        Ok(a) => a.collect(),
        Err(e) => {
            return HealthResult {
                health: Health::Unhealthy,
                detail: format!("adresse invalide : {e}"),
                latency_ms: None,
                checked_at: now(),
            }
        }
    };
    for a in &addrs {
        if TcpStream::connect_timeout(a, timeout).is_ok() {
            return HealthResult {
                health: Health::Healthy,
                detail: format!("connexion TCP établie ({a})"),
                latency_ms: Some(start.elapsed().as_millis() as u64),
                checked_at: now(),
            };
        }
    }
    HealthResult { health: Health::Unhealthy, detail: format!("aucune réponse TCP sur {target}"), latency_ms: None, checked_at: now() }
}

fn agent(timeout: Duration) -> ureq::Agent {
    let mut b = ureq::AgentBuilder::new().timeout(timeout).redirects(0);
    // Les serveurs locaux utilisent souvent des certificats auto-signés : on vérifie
    // la disponibilité, pas la chaîne de confiance.
    if let Ok(tls) = native_tls::TlsConnector::builder().danger_accept_invalid_certs(true).danger_accept_invalid_hostnames(true).build() {
        b = b.tls_connector(Arc::new(tls));
    }
    b.build()
}

/// Requête GET ; tout code HTTP reçu prouve que le serveur répond. Par défaut, 2xx-4xx = sain.
pub fn check_http(url: &str, timeout: Duration, expected: &[u16]) -> HealthResult {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return HealthResult { health: Health::Unhealthy, detail: "URL invalide".into(), latency_ms: None, checked_at: now() };
    }
    let start = Instant::now();
    let res = agent(timeout).get(url).call();
    let latency = Some(start.elapsed().as_millis() as u64);
    let code = match res {
        Ok(r) => r.status(),
        Err(ureq::Error::Status(code, _)) => code,
        Err(e) => {
            return HealthResult {
                health: Health::Unhealthy,
                detail: format!("pas de réponse HTTP : {e}"),
                latency_ms: None,
                checked_at: now(),
            }
        }
    };
    let ok = if expected.is_empty() { (200..500).contains(&code) } else { expected.contains(&code) };
    HealthResult {
        health: if ok { Health::Healthy } else { Health::Unhealthy },
        detail: format!("HTTP {code}"),
        latency_ms: latency,
        checked_at: now(),
    }
}

/// Appel HTTP simple (URL d'arrêt 4D). Retourne le code HTTP.
pub fn http_get(url: &str, timeout: Duration) -> Result<u16, String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("URL invalide (http:// ou https:// requis)".into());
    }
    match agent(timeout).get(url).call() {
        Ok(r) => Ok(r.status()),
        Err(ureq::Error::Status(code, _)) => Ok(code),
        Err(e) => Err(e.to_string()),
    }
}

/// Analyse minimale d'un fichier .env : KEY=VALUE, commentaires, guillemets, `export`.
pub fn parse_env_file(text: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else { continue };
        let k = k.trim();
        if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let v = v.trim();
        let v = if (v.starts_with('"') && v.ends_with('"') && v.len() >= 2) || (v.starts_with('\'') && v.ends_with('\'') && v.len() >= 2) {
            let inner = &v[1..v.len() - 1];
            if v.starts_with('"') {
                inner.replace("\\n", "\n").replace("\\\"", "\"")
            } else {
                inner.to_string()
            }
        } else {
            // Retire un commentaire en fin de ligne.
            v.split(" #").next().unwrap_or("").trim().to_string()
        };
        out.push((k.to_string(), v));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn env_parsing() {
        let v = parse_env_file("# c\nexport A=1\nB=\"x y\"\nC='z'\nD=val # comment\nbad line\n1-X=2\n");
        assert_eq!(v, vec![("A".into(), "1".into()), ("B".into(), "x y".into()), ("C".into(), "z".into()), ("D".into(), "val".into())]);
    }

    #[test]
    fn tcp_and_http_checks() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().take(2).flatten() {
                let mut s = s;
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        assert_eq!(check_tcp(&format!("127.0.0.1:{port}"), Duration::from_secs(2)).health, Health::Healthy);
        let r = check_http(&format!("http://127.0.0.1:{port}/"), Duration::from_secs(2), &[]);
        assert_eq!(r.health, Health::Healthy, "{}", r.detail);
        assert_eq!(r.detail, "HTTP 404");
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(check_tcp(&format!("127.0.0.1:{free}"), Duration::from_millis(300)).health, Health::Unhealthy);
    }
}
