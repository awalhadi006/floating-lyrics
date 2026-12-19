use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/awalhadi006/floating-lyrics/releases/latest";
const UA: &str = concat!("floating-lyrics/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug)]
pub struct Release {
    /// Tanpa awalan `v`, mis. "1.2.0".
    pub version: String,
    pub url: String,
    pub size: u64,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(5)))
        .user_agent(UA)
        .build()
        .into()
}

/// `Ok(None)` = sudah versi terbaru. Galat jaringan/API tidak perlu ditampilkan.
pub fn check() -> Result<Option<Release>, String> {
    let resp = agent()
        .get(API)
        .call()
        .map_err(|e| format!("cek versi gagal: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("GitHub API HTTP {status}"));
    }
    let body = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("baca respons gagal: {e}"))?;
    let rel = parse_release(&body).ok_or("asset .exe tidak ditemukan di rilis")?;
    Ok(newer(&rel.version, VERSION).then_some(rel))
}

pub fn parse_release(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    let asset = v["assets"].as_array()?.iter().find(|a| {
        a["name"]
            .as_str()
            .is_some_and(|n| n.to_ascii_lowercase().ends_with(".exe"))
    })?;
    Some(Release {
        version,
        url: asset["browser_download_url"].as_str()?.to_string(),
        size: asset["size"].as_u64().unwrap_or(0),
    })
}

pub fn newer(latest: &str, current: &str) -> bool {
    parts(latest) > parts(current)
}

fn parts(v: &str) -> [u64; 3] {
    let mut out = [0u64; 3];
    for (i, p) in v.trim_start_matches('v').split('.').take(3).enumerate() {
        out[i] = p.split('-').next().unwrap_or("0").parse().unwrap_or(0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_compares_numeric_versions() {
        assert!(newer("v1.2.0", "1.1.1"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2.0", "1.9.9"));
        assert!(!newer("1.2.0", "1.2.0"));
        assert!(!newer("1.0.9", "1.1.0"));
    }

    #[test]
    fn parse_release_picks_exe_asset() {
        let json = r#"{
            "tag_name": "v1.2.0",
            "assets": [
                {"name": "notes.txt", "browser_download_url": "https://x/notes.txt", "size": 10},
                {"name": "FloatingLyrics-v1.2.0-windows-x64.exe", "browser_download_url": "https://x/app.exe", "size": 99}
            ]
        }"#;
        let rel = parse_release(json).unwrap();
        assert_eq!(rel.version, "1.2.0");
        assert_eq!(rel.url, "https://x/app.exe");
        assert_eq!(rel.size, 99);
    }

    #[test]
    fn parse_release_rejects_missing_exe() {
        let json = r#"{"tag_name": "v1.2.0", "assets": [{"name": "notes.txt"}]}"#;
        assert!(parse_release(json).is_none());
    }
}
