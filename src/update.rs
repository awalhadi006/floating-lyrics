use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/awalhadi006/floating-lyrics/releases/latest";
const UA: &str = concat!("floating-lyrics/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub enum Event {
    Checked(Result<Option<Release>, String>),
    Downloaded(Result<PathBuf, String>),
}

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

fn update_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("floating-lyrics").join("update")
}

/// Unduh asset rilis ke folder update. Ukuran dicek supaya unduhan terputus
/// tidak pernah dipasang.
pub fn download(rel: &Release) -> Result<PathBuf, String> {
    let name = rel
        .url
        .rsplit('/')
        .next()
        .filter(|n| n.to_ascii_lowercase().ends_with(".exe"))
        .unwrap_or("floating-lyrics-update.exe");
    let dir = update_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("siapkan folder update: {e}"))?;
    let path = dir.join(name);
    let resp = agent()
        .get(&rel.url)
        .call()
        .map_err(|e| format!("unduh gagal: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("unduh HTTP {status}"));
    }
    let bytes = resp
        .into_body()
        .read_to_vec()
        .map_err(|e| format!("baca unduhan: {e}"))?;
    if rel.size > 0 && bytes.len() as u64 != rel.size {
        return Err(format!(
            "unduhan tidak lengkap ({} dari {} byte)",
            bytes.len(),
            rel.size
        ));
    }
    std::fs::write(&path, &bytes).map_err(|e| format!("simpan unduhan: {e}"))?;
    Ok(path)
}

fn old_path(current: &Path) -> PathBuf {
    let stem = current
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("floating-lyrics");
    current.with_file_name(format!("{stem}.old.exe"))
}

/// Tukar exe yang sedang jalan dengan unduhan. Windows mengizinkan rename exe
/// yang berjalan; kalau penyalinan gagal, exe lama dikembalikan.
fn swap(current: &Path, new_exe: &Path) -> Result<(), String> {
    let old = old_path(current);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(current, &old).map_err(|e| format!("pindahkan exe lama: {e}"))?;
    if let Err(e) = std::fs::copy(new_exe, current) {
        let _ = std::fs::rename(&old, current);
        return Err(format!("salin exe baru: {e}"));
    }
    Ok(())
}

/// Pasang unduhan lalu jalankan versi baru. Pemanggil menutup aplikasi setelah
/// ini berhasil.
pub fn apply(new_exe: &Path) -> Result<(), String> {
    let current = std::env::current_exe().map_err(|e| format!("cari exe aktif: {e}"))?;
    swap(&current, new_exe)?;
    std::process::Command::new(&current)
        .spawn()
        .map_err(|e| format!("jalankan versi baru: {e}"))?;
    Ok(())
}

/// Hapus exe lama sisa pembaruan sebelumnya (best effort).
pub fn cleanup_old() {
    if let Ok(current) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&current));
    }
}

pub fn spawn_check(tx: Sender<Event>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let r = check();
        let _ = tx.send(Event::Checked(r));
        ctx.request_repaint();
    });
}

pub fn spawn_download(tx: Sender<Event>, ctx: egui::Context, rel: Release) {
    std::thread::spawn(move || {
        let r = download(&rel);
        let _ = tx.send(Event::Downloaded(r));
        ctx.request_repaint();
    });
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

    #[test]
    fn swap_replaces_exe_and_keeps_old_copy() {
        let dir = temp_dir("swap-ok");
        let cur = dir.join("app.exe");
        let new = dir.join("new.exe");
        std::fs::write(&cur, b"lama").unwrap();
        std::fs::write(&new, b"baru").unwrap();
        swap(&cur, &new).unwrap();
        assert_eq!(std::fs::read(&cur).unwrap(), b"baru");
        assert_eq!(std::fs::read(dir.join("app.old.exe")).unwrap(), b"lama");
    }

    #[test]
    fn swap_restores_old_when_copy_fails() {
        let dir = temp_dir("swap-fail");
        let cur = dir.join("app.exe");
        std::fs::write(&cur, b"lama").unwrap();
        assert!(swap(&cur, &dir.join("hilang.exe")).is_err());
        assert_eq!(std::fs::read(&cur).unwrap(), b"lama");
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("fl-update-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
