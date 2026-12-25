//! Server profile abstraction and non-blocking login-gateway availability check.

use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerProfile {
    pub id: String,
    pub display_name: String,
    pub patch_host: String,
    pub patch_base_path: String,
    pub game_exe: String,
    pub launch_arg: Option<String>,
    pub news_enabled: bool,
}

impl ServerProfile {
    pub fn akos_global() -> Self {
        Self {
            id: "akos-global".to_string(),
            display_name: "Aura Kingdom Global (AKOS)".to_string(),
            patch_host: crate::net::DEFAULT_HOST.to_string(),
            patch_base_path: "CLIENT_PATCH_SOURCE".to_string(),
            game_exe: "game.bin".to_string(),
            launch_arg: Some("EasyFun".to_string()),
            news_enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayEndpoint {
    pub name: String,
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerStatus {
    Online { reachable: usize, total: usize },
    Offline { total: usize, detail: String },
    NoGateways,
}

fn decode_ini_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if bytes.len() >= 4 && bytes[1] == 0 && bytes[3] == 0 {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Parses login gateway endpoints mirroring `Launcher.exe` (`FUN_00430c70`):
/// reads `connect.ini` if `UpgradeClient.bin` exists, otherwise `connects.ini` (with fallback).
pub fn parse_gateways(game_dir: &Path) -> Vec<GatewayEndpoint> {
    let connect = game_dir.join("connect.ini");
    let connects = game_dir.join("connects.ini");
    let chosen = if game_dir.join("UpgradeClient.bin").is_file() && connect.is_file() {
        connect
    } else if connects.is_file() {
        connects
    } else if connect.is_file() {
        connect
    } else {
        return Vec::new();
    };

    let Ok(bytes) = fs::read(&chosen) else {
        return Vec::new();
    };
    let text = decode_ini_text(&bytes);
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with("//")
            || line.starts_with('[')
        {
            continue;
        }
        let Some((name, rhs)) = line.split_once('=') else {
            continue;
        };
        let rhs = rhs.trim();
        let Some((host_str, port_str)) = rhs.split_once(',').or_else(|| rhs.split_once(':')) else {
            continue;
        };
        let host = host_str.trim();
        let Ok(port) = port_str.trim().split_whitespace().next().unwrap_or("").parse::<u16>() else {
            continue;
        };
        if host.is_empty() || port == 0 {
            continue;
        }
        let ep = GatewayEndpoint {
            name: name.trim().to_string(),
            host: host.to_string(),
            port,
        };
        if !out.iter().any(|e: &GatewayEndpoint| e.host == ep.host && e.port == ep.port) {
            out.push(ep);
        }
    }
    out
}

/// Probes up to 4 distinct login gateways concurrently with the given timeout.
pub fn check_game_server(game_dir: &Path, timeout: Duration) -> ServerStatus {
    let mut gateways = parse_gateways(game_dir);
    if gateways.is_empty() {
        return ServerStatus::NoGateways;
    }
    gateways.truncate(4);
    let total = gateways.len();
    let reachable = Mutex::new(0usize);
    let last_err = Mutex::new(String::new());

    std::thread::scope(|s| {
        for gw in &gateways {
            let reachable = &reachable;
            let last_err = &last_err;
            s.spawn(move || {
                let target = (gw.host.as_str(), gw.port);
                let addrs = match target.to_socket_addrs() {
                    Ok(it) => it.collect::<Vec<_>>(),
                    Err(e) => {
                        *last_err.lock().unwrap() = format!("{}:{} ({e})", gw.host, gw.port);
                        return;
                    }
                };
                if addrs.is_empty() {
                    *last_err.lock().unwrap() = format!("{}:{} (no address)", gw.host, gw.port);
                    return;
                }
                for addr in addrs {
                    match TcpStream::connect_timeout(&addr, timeout) {
                        Ok(_) => {
                            *reachable.lock().unwrap() += 1;
                            return;
                        }
                        Err(e) => {
                            *last_err.lock().unwrap() = format!("{}:{} ({e})", gw.host, gw.port);
                        }
                    }
                }
            });
        }
    });

    let ok_count = *reachable.lock().unwrap();
    if ok_count > 0 {
        ServerStatus::Online {
            reachable: ok_count,
            total,
        }
    } else {
        ServerStatus::Offline {
            total,
            detail: last_err.into_inner().unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("akos_srv_{tag}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn akos_global_defaults() {
        let p = ServerProfile::akos_global();
        assert_eq!(p.id, "akos-global");
        assert_eq!(p.patch_host, crate::net::DEFAULT_HOST);
        assert_eq!(p.patch_base_path, "CLIENT_PATCH_SOURCE");
        assert_eq!(p.game_exe, "game.bin");
        assert_eq!(p.launch_arg.as_deref(), Some("EasyFun"));
        assert!(p.news_enabled);
    }

    #[test]
    fn parse_gateways_connects_ini() {
        let dir = temp_dir("parse");
        let connects = "# comment\r\n\r\n// another\r\n[Login]\r\nGW1=127.0.0.1,5566\r\nGW2=127.0.0.1,5566\r\nGW3=10.0.0.2:7788\r\nBAD=127.0.0.1,0\r\n";
        fs::write(dir.join("connects.ini"), connects).unwrap();
        let eps = parse_gateways(&dir);
        assert_eq!(eps.len(), 2);
        assert_eq!(eps[0], GatewayEndpoint { name: "GW1".into(), host: "127.0.0.1".into(), port: 5566 });
        assert_eq!(eps[1], GatewayEndpoint { name: "GW3".into(), host: "10.0.0.2".into(), port: 7788 });

        // UpgradeClient.bin switches preference to connect.ini
        fs::write(dir.join("connect.ini"), "DEV=192.168.1.5,9999\r\n").unwrap();
        fs::write(dir.join("UpgradeClient.bin"), b"1").unwrap();
        let eps2 = parse_gateways(&dir);
        assert_eq!(eps2.len(), 1);
        assert_eq!(eps2[0].name, "DEV");
        assert_eq!(eps2[0].port, 9999);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_game_server_local_listener() {
        let dir = temp_dir("probe");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        fs::write(dir.join("connects.ini"), format!("LOCAL=127.0.0.1,{port}\r\n")).unwrap();

        let status = check_game_server(&dir, Duration::from_millis(500));
        assert_eq!(status, ServerStatus::Online { reachable: 1, total: 1 });

        drop(listener);
        let status_off = check_game_server(&dir, Duration::from_millis(500));
        match status_off {
            ServerStatus::Offline { total, .. } => assert_eq!(total, 1),
            other => panic!("expected Offline, got {other:?}"),
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
