use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use ureq::ResponseExt;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Halaman rilis terbaru diarahkan GitHub ke `/releases/tag/vX.Y.Z`. Sengaja
/// bukan api.github.com: rate limit API per IP (sering kena di jaringan bersama).
const LATEST: &str = "https://github.com/awalhadi006/floating-lyrics/releases/latest";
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
}

fn agent(timeout_secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .user_agent(UA)
        .build()
        .into()
}

/// `Ok(None)` = sudah versi terbaru. Galat jaringan tidak perlu ditampilkan.
pub fn check() -> Result<Option<Release>, String> {
    let resp = agent(15)
        .get(LATEST)
        .call()
        .map_err(|e| format!("cek versi gagal: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("halaman rilis HTTP {status}"));
    }
    let version = parse_tag(&resp.get_uri().to_string()).ok_or("tag versi tidak terbaca")?;
    Ok(newer(&version, VERSION).then(|| Release {
        url: asset_url(&version),
        version,
    }))
}

fn parse_tag(url: &str) -> Option<String> {
    let rest = url.split("/releases/tag/").nth(1)?;
    let tag = rest.split(['/', '?', '#']).next()?;
    let v = tag.trim_start_matches('v');
    (!v.is_empty()).then(|| v.to_string())
}

/// Nama asset mengikuti aturan rilis repo (`AGENTS.md`).
fn asset_url(version: &str) -> String {
    format!(
        "https://github.com/awalhadi006/floating-lyrics/releases/download/v{version}/FloatingLyrics-v{version}-windows-x64.exe"
    )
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

/// Unduh asset rilis ke folder update. Panjang dicek terhadap `Content-Length`
/// supaya unduhan terputus tidak pernah dipasang.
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
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(300)))
        .accept_encoding("identity")
        .user_agent(UA)
        .build()
        .into();
    let resp = agent
        .get(&rel.url)
        .call()
        .map_err(|e| format!("unduh gagal: {e}"))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("unduh HTTP {status}"));
    }
    let want = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    // Batas bawaan `read_to_vec` 10 MB, lebih kecil dari exe rilis.
    let bytes = resp
        .into_body()
        .with_config()
        .limit(100 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("baca unduhan: {e}"))?;
    if want > 0 && bytes.len() as u64 != want {
        return Err(format!(
            "unduhan tidak lengkap ({} dari {want} byte)",
            bytes.len()
        ));
    }
    if !bytes.starts_with(b"MZ") {
        return Err("berkas unduhan bukan exe Windows".into());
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

/// Hapus exe lama sisa pembaruan sebelumnya (best effort). Proses lama masih
/// memegang berkasnya beberapa saat setelah versi baru dijalankan, jadi coba
/// ulang sebentar di latar belakang.
pub fn cleanup_old() {
    if let Ok(current) = std::env::current_exe() {
        let old = old_path(&current);
        std::thread::spawn(move || remove_locked(&old));
    }
}

fn remove_locked(path: &Path) {
    for _ in 0..20 {
        if !path.exists() || std::fs::remove_file(path).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// `min_wait` menahan hasil minimal selama itu supaya animasi cek manual
/// sempat terlihat walau jaringan cepat.
pub fn spawn_check(tx: Sender<Event>, ctx: egui::Context, min_wait: Duration) {
    std::thread::spawn(move || {
        let t = Instant::now();
        let r = check();
        std::thread::sleep(min_wait.saturating_sub(t.elapsed()));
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
    fn parse_tag_reads_version_from_final_url() {
        assert_eq!(
            parse_tag("https://github.com/x/y/releases/tag/v1.1.1").as_deref(),
            Some("1.1.1")
        );
        assert_eq!(
            parse_tag("https://github.com/x/y/releases/tag/v2.0.0?x=1#f").as_deref(),
            Some("2.0.0")
        );
        assert!(parse_tag("https://github.com/x/y/releases").is_none());
    }

    #[test]
    fn asset_url_follows_release_naming() {
        assert_eq!(
            asset_url("1.2.0"),
            "https://github.com/awalhadi006/floating-lyrics/releases/download/v1.2.0/FloatingLyrics-v1.2.0-windows-x64.exe"
        );
    }

    #[cfg(windows)]
    #[test]
    fn remove_locked_waits_until_file_closes() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp_dir("remove-locked");
        let p = dir.join("app.old.exe");
        std::fs::write(&p, b"lama").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&p)
            .unwrap();
        let p2 = p.clone();
        let t = std::thread::spawn(move || remove_locked(&p2));
        std::thread::sleep(Duration::from_millis(400));
        assert!(p.exists());
        drop(held);
        t.join().unwrap();
        assert!(!p.exists());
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
