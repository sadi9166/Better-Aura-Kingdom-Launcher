//! Where patch files come from. `Source` lets tests and replays use saved folders.

use anyhow::{anyhow, ensure, Context, Result};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

pub const DEFAULT_HOST: &str = "patch.en.ff.x-legend.com.tw";

pub trait Source: Sync {
    /// `rel` is relative to `/CLIENT_PATCH_SOURCE/`, using `/` separators.
    fn fetch(&self, rel: &str) -> Result<Vec<u8>>;
}

/// Saved patch folder (tests, offline replays).
pub struct DirSource(pub PathBuf);

impl Source for DirSource {
    fn fetch(&self, rel: &str) -> Result<Vec<u8>> {
        std::fs::read(self.0.join(rel)).with_context(|| format!("{rel}: not in saved folder"))
    }
}

/// Plain HTTP with a connection pool, retries with back-off and Content-Length validation.
pub struct Http {
    agent: ureq::Agent,
    host: String,
    base_path: String,
}

impl Http {
    pub fn new(host: &str) -> Http {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .max_idle_connections_per_host(16)
            .user_agent("AkosLauncher/0.1")
            .build();
        Http {
            agent,
            host: host.to_string(),
            base_path: "CLIENT_PATCH_SOURCE".to_string(),
        }
    }

    pub fn with_profile(profile: &crate::server::ServerProfile) -> Http {
        let mut h = Self::new(&profile.patch_host);
        h.base_path = profile.patch_base_path.trim_matches('/').to_string();
        h
    }

    fn once(&self, url: &str) -> Result<Vec<u8>> {
        let resp = match self.agent.get(url).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, _)) => return Err(anyhow!("HTTP {code}")),
            Err(e) => return Err(anyhow!("{e}")),
        };
        let want: Option<usize> = resp.header("Content-Length").and_then(|v| v.trim().parse().ok());
        let mut body = Vec::with_capacity(want.unwrap_or(0).min(64 << 20));
        resp.into_reader().take(2 << 30).read_to_end(&mut body)?;
        if let Some(n) = want {
            ensure!(body.len() == n, "short read ({} of {n} bytes)", body.len());
        }
        Ok(body)
    }
}

/// Builds the patch URL matching `Launcher.exe` (`FUN_0043c130`): replaces `'#'` and `' '` with `'_'`
/// and appends the minute-resolution cache-buster timestamp.
pub fn build_url_with_base(host: &str, base_path: &str, rel: &str, ts: &str) -> String {
    let sanitized: String = rel
        .chars()
        .map(|c| if c == '#' || c == ' ' { '_' } else { c })
        .collect();
    let base = base_path.trim_matches('/');
    format!("http://{host}/{base}/{sanitized}?{ts}")
}

/// Builds the patch URL for the default `CLIENT_PATCH_SOURCE` path.
pub fn build_url(host: &str, rel: &str, ts: &str) -> String {
    build_url_with_base(host, "CLIENT_PATCH_SOURCE", rel, ts)
}

impl Source for Http {
    fn fetch(&self, rel: &str) -> Result<Vec<u8>> {
        // The official launcher appends a minute-resolution timestamp as a cache buster; without it
        // a CDN may keep serving a stale version.txt.
        let url = build_url_with_base(
            &self.host,
            &self.base_path,
            rel,
            &stamp(std::time::SystemTime::now()),
        );
        let mut last = anyhow!("no attempt made");
        for attempt in 0..5u64 {
            match self.once(&url) {
                Ok(b) => return Ok(b),
                Err(e) => {
                    let missing = e.to_string() == "HTTP 404";
                    last = e;
                    if missing && attempt >= 1 {
                        break; // a missing file will not appear by retrying
                    }
                    std::thread::sleep(Duration::from_millis(400 * (attempt + 1)));
                }
            }
        }
        Err(last.context(rel.to_string()))
    }
}

/// `YYYYMMDDHHMM` in UTC.
pub fn stamp(t: std::time::SystemTime) -> String {
    let secs = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}{:02}{:02}", rem / 3600, rem % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn stamp_known_dates() {
        assert_eq!(stamp(UNIX_EPOCH), "197001010000");
        // 2024-02-29 23:59:00 UTC (leap day)
        assert_eq!(stamp(UNIX_EPOCH + Duration::from_secs(1_709_251_140)), "202402292359");
    }

    #[test]
    fn build_url_sanitizes_hash_and_space() {
        assert_eq!(
            build_url(DEFAULT_HOST, "2026121701/char/model/_#B2065.nif", "202612170907"),
            "http://patch.en.ff.x-legend.com.tw/CLIENT_PATCH_SOURCE/2026121701/char/model/__B2065.nif?202612170907"
        );
        assert_eq!(
            build_url(DEFAULT_HOST, "2026121701/my folder/_file name.txt", "202612170907"),
            "http://patch.en.ff.x-legend.com.tw/CLIENT_PATCH_SOURCE/2026121701/my_folder/_file_name.txt?202612170907"
        );
    }
}
