//! Server profile abstraction and non-blocking login-gateway availability check.

use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientKind {
    Akos,
    Aktw,
    Akto,
    Akap,
}

impl ClientKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Akos => "AKOS Global",
            Self::Aktw => "AKTW (Taiwan)",
            Self::Akto => "AKTO (Private)",
            Self::Akap => "AKAP (Allure of the Past)",
        }
    }

    pub fn is_official(self) -> bool {
        matches!(self, Self::Akos | Self::Aktw)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleInfo {
    pub host: String,
    pub patch_source: String,
    pub label: String,
}

fn cstr_slice(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

/// Decrypts an X-Legend 428-byte (`0x1ac`) `locale.info` file using ZipCrypto key `"localinfo"`.
pub fn read_locale_info(path: &Path) -> Option<LocaleInfo> {
    let raw = fs::read(path).ok()?;
    if raw.len() < 0x1ac {
        return None;
    }
    let mut buf = raw[..0x1ac].to_vec();
    crate::package::zipcrypto(&mut buf, b"localinfo");
    Some(LocaleInfo {
        host: cstr_slice(&buf[0x000..0x080]),
        patch_source: cstr_slice(&buf[0x080..0x184]),
        label: cstr_slice(&buf[0x184..0x1a4]),
    })
}

fn is_pe64(path: &Path) -> Option<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = fs::File::open(path).ok()?;
    let mut mz = [0u8; 64];
    f.read_exact(&mut mz).ok()?;
    if &mz[0..2] != b"MZ" {
        return None;
    }
    let e_lfanew = u32::from_le_bytes([mz[0x3c], mz[0x3d], mz[0x3e], mz[0x3f]]) as u64;
    f.seek(SeekFrom::Start(e_lfanew)).ok()?;
    let mut pe = [0u8; 6];
    f.read_exact(&mut pe).ok()?;
    if &pe[0..4] != b"PE\0\0" {
        return None;
    }
    let machine = u16::from_le_bytes([pe[4], pe[5]]);
    Some(machine == 0x8664)
}

/// Priority-ordered, rewrite-proof client detection (`AKAP` → `AKTO` → `locale.info` → fallback).
pub fn detect_client(dir: &Path) -> Option<ClientKind> {
    // 1. AKAP: 64-bit client + NFS archive stack (unambiguous)
    let has_ak_client = dir.join("ak.client.exe").is_file();
    let has_nfs = dir.join("nfs").is_dir() && dir.join("packageindex").is_file();
    let game_is_x64 = is_pe64(&dir.join("game.bin")).unwrap_or(false);
    if has_ak_client || has_nfs || game_is_x64 {
        return Some(ClientKind::Akap);
    }

    // 2. AKTO: Checked BEFORE locale.info because old AKTO installs can leave locale.info behind
    let akto_markers = [
        dir.join("master.dat").is_file(),
        dir.join("master.ini").is_file(),
        dir.join("sl.dat").is_file(),
        dir.join("MemDog.dll").is_file(),
        dir.join("aurakingdom_install.ico").is_file(),
    ];
    if akto_markers.iter().filter(|&&m| m).count() >= 2 {
        return Some(ClientKind::Akto);
    }

    // 3. AKOS vs AKTW via decrypted locale.info (428-byte ZipCrypto, key = "localinfo")
    if let Some(info) = read_locale_info(&dir.join("locale.info")) {
        if info.host.contains("x-legend.com.tw")
            || info.patch_source == "CLIENT_PATCH_SOURCE"
            || info.label.contains("UpgradeClient IS")
        {
            return Some(ClientKind::Akos);
        }
        if info.host.contains("ffonline.com.tw")
            || info.patch_source == "ff2"
            || info.label.contains("UpgradeClient TW")
        {
            return Some(ClientKind::Aktw);
        }
    }

    // 4. Fallback file-tree markers
    if dir.join("xlsdksetup").is_dir() || dir.join("XLSDKWinLibR.dll").is_file() {
        return Some(ClientKind::Akos);
    }
    if dir.join("GamePatchDataFileList.txt").is_file()
        || dir.join("GameTargetDataFileList.txt").is_file()
        || (dir.join("base").is_dir() && dir.join("xigncode").is_dir())
    {
        return Some(ClientKind::Aktw);
    }

    None
}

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

    fn write_encrypted_locale_info(path: &Path, host: &str, src: &str, label: &str) {
        let mut buf = vec![0u8; 0x1ac];
        buf[..host.len()].copy_from_slice(host.as_bytes());
        buf[0x80..0x80 + src.len()].copy_from_slice(src.as_bytes());
        buf[0x184..0x184 + label.len()].copy_from_slice(label.as_bytes());
        buf[0x1a8] = 1;
        // ZipCrypto encrypt (inverse of decrypt using same keystream progression from plain bytes)
        fn crc(k: u32, c: u8) -> u32 {
            let mut x = (k ^ c as u32) & 255;
            for _ in 0..8 {
                x = if x & 1 != 0 { (x >> 1) ^ 0xEDB8_8320 } else { x >> 1 };
            }
            (k >> 8) ^ x
        }
        let mut k = [0x1234_5678u32, 0x2345_6789, 0x3456_7890];
        let update = |k: &mut [u32; 3], c: u8| {
            k[0] = crc(k[0], c);
            k[1] = k[1].wrapping_add(k[0] & 255).wrapping_mul(0x0808_8405).wrapping_add(1);
            k[2] = crc(k[2], (k[1] >> 24) as u8);
        };
        for &c in b"localinfo" {
            update(&mut k, c);
        }
        for b in &mut buf {
            let plain = *b;
            let t = (k[2] & 0xFFFD) | 2;
            *b ^= ((t ^ 1).wrapping_mul(t) >> 8) as u8;
            update(&mut k, plain);
        }
        fs::write(path, buf).unwrap();
    }

    #[test]
    fn detect_client_priority_and_locale_info() {
        // AKAP via ak.client.exe
        let akap = temp_dir("det_akap");
        fs::write(akap.join("ak.client.exe"), b"").unwrap();
        assert_eq!(detect_client(&akap), Some(ClientKind::Akap));
        let _ = fs::remove_dir_all(&akap);

        // AKTO wins over leftover AKOS locale.info
        let akto = temp_dir("det_akto");
        write_encrypted_locale_info(
            &akto.join("locale.info"),
            "patch.en.ff.x-legend.com.tw",
            "CLIENT_PATCH_SOURCE",
            "UpgradeClient IS",
        );
        fs::write(akto.join("master.dat"), b"").unwrap();
        fs::write(akto.join("master.ini"), b"").unwrap();
        assert_eq!(detect_client(&akto), Some(ClientKind::Akto));
        let _ = fs::remove_dir_all(&akto);

        // AKOS via encrypted locale.info
        let akos = temp_dir("det_akos");
        write_encrypted_locale_info(
            &akos.join("locale.info"),
            "patch.en.ff.x-legend.com.tw",
            "CLIENT_PATCH_SOURCE",
            "UpgradeClient IS",
        );
        assert_eq!(detect_client(&akos), Some(ClientKind::Akos));
        let _ = fs::remove_dir_all(&akos);

        // AKTW via encrypted locale.info
        let aktw = temp_dir("det_aktw");
        write_encrypted_locale_info(
            &aktw.join("locale.info"),
            "ftp.ffonline.com.tw",
            "ff2",
            "UpgradeClient TW",
        );
        assert_eq!(detect_client(&aktw), Some(ClientKind::Aktw));
        let _ = fs::remove_dir_all(&aktw);

        // Fallback markers
        let fb_os = temp_dir("det_fb_os");
        fs::create_dir_all(fb_os.join("xlsdksetup")).unwrap();
        assert_eq!(detect_client(&fb_os), Some(ClientKind::Akos));
        let _ = fs::remove_dir_all(&fb_os);

        let fb_tw = temp_dir("det_fb_tw");
        fs::write(fb_tw.join("GamePatchDataFileList.txt"), b"").unwrap();
        assert_eq!(detect_client(&fb_tw), Some(ClientKind::Aktw));
        let _ = fs::remove_dir_all(&fb_tw);
    }
}
