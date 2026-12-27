use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub font_size: f32,
    pub text_color: String,
    pub opacity: f32,
    /// Opasitas background panel utama saat hover/aktif (0.1..=1.0).
    pub bg_opacity: f32,
    pub offset_ms: i64,
    pub width: f32,
    pub height: f32,
    pub pos: (f32, f32),
    pub lines_shown: u8,
    pub click_through: bool,
    /// Mode karaoke: hanya baris aktif yang tampil, di tengah.
    pub karaoke: bool,
    /// Mode bilah: strip satu baris aktif nempel tepi bawah layar.
    pub bar_mode: bool,
    /// Pakai warna dominan sampul album sebagai aksen (progres + baris aktif).
    pub cover_accent: bool,
    /// Sorotan kata-per-kata (bila lirik mendukung TTML/KPOE).
    pub word_karaoke: bool,
    /// Tampilkan romanisasi baris aktif (romaji/romaja/pinyin).
    pub romanize: bool,
    pub topmost: bool,
    pub apps: Vec<String>,
    /// Sembunyikan lirik otomatis saat lagu dijeda / tidak ada lagu.
    pub hide_paused: bool,
    /// Latar gelap transparan di belakang tiap baris lirik.
    pub backdrop: bool,
    /// Nama font pilihan (lihat `main::FONTS`).
    pub font: String,
    /// Offset per lagu (kunci: "judul|artis" huruf kecil), dalam milidetik.
    pub track_offsets: std::collections::BTreeMap<String, i64>,
    /// App id SMTC pilihan user sebagai sumber lirik; `None` = otomatis.
    pub source_app: Option<String>,
    /// Mode bersih: hanya lirik, tanpa header/footer/latar panel.
    pub clear_mode: bool,
    /// Sembunyikan overlay otomatis saat game layar penuh di foreground.
    pub game_mode: bool,
    /// Tombol tutup / Alt+F4 menyembunyikan ke tray, bukan keluar aplikasi.
    pub close_to_tray: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font_size: 42.0,
            text_color: "#FFD84A".into(),
            opacity: 0.95,
            bg_opacity: 0.95,
            offset_ms: 0,
            width: 720.0,
            height: 150.0,
            pos: (200.0, 200.0),
            lines_shown: 2,
            hide_paused: true,
            backdrop: false,
            font: "Inter".into(),
            track_offsets: Default::default(),
            source_app: None,
            clear_mode: false,
            game_mode: false,
            close_to_tray: false,
            click_through: false,
            karaoke: false,
            bar_mode: false,
            cover_accent: true,
            word_karaoke: false,
            romanize: false,
            topmost: true,
            apps: vec![
                "chrome".into(),
                "msedge".into(),
                "brave".into(),
                "opera".into(),
                "vivaldi".into(),
            ],
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dirs_config().join("config.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn color(&self) -> egui::Color32 {
        parse_hex(&self.text_color).unwrap_or(egui::Color32::from_rgb(0xFF, 0xD8, 0x4A))
    }
}

/// Preset tampilan satu klik: kombinasi setelan yang sudah ada, tanpa
/// field config tersendiri. Preset aktif dideteksi dari isi config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Fokus,
    Kerja,
    Santai,
}

impl Preset {
    pub fn label(self) -> &'static str {
        match self {
            Preset::Fokus => "Fokus",
            Preset::Kerja => "Kerja",
            Preset::Santai => "Santai",
        }
    }

    pub fn apply(self, cfg: &mut Config) {
        match self {
            // Karaoke satu baris + bersih tanpa chrome.
            Preset::Fokus => {
                cfg.karaoke = true;
                cfg.clear_mode = true;
            }
            // Biasa tiga baris, panel redup supaya tidak mengganggu kerja.
            Preset::Kerja => {
                cfg.karaoke = false;
                cfg.clear_mode = false;
                cfg.lines_shown = 3;
                cfg.bg_opacity = 0.6;
            }
            // Biasa dua baris, font besar untuk ikut bernyanyi.
            Preset::Santai => {
                cfg.karaoke = false;
                cfg.clear_mode = false;
                cfg.lines_shown = 2;
                cfg.bg_opacity = 0.95;
                cfg.font_size = 54.0;
            }
        }
    }

    pub fn active(cfg: &Config) -> Option<Preset> {
        if cfg.bar_mode {
            return None;
        }
        if cfg.karaoke && cfg.clear_mode {
            Some(Preset::Fokus)
        } else if !cfg.karaoke && !cfg.clear_mode && cfg.lines_shown == 3 && (cfg.bg_opacity - 0.6).abs() < 0.01 {
            Some(Preset::Kerja)
        } else if !cfg.karaoke
            && !cfg.clear_mode
            && cfg.lines_shown == 2
            && (cfg.bg_opacity - 0.95).abs() < 0.01
            && (cfg.font_size - 54.0).abs() < 0.01
        {
            Some(Preset::Santai)
        } else {
            None
        }
    }
}

pub type FileMap = std::collections::BTreeMap<String, String>;

/// Isi berkas backup versi 1 (lihat `docs/superpowers/plans/2026-12-22-task4-backup-prune.md`).
#[derive(Debug, Serialize, Deserialize)]
pub struct Backup {
    pub version: u32,
    pub config: Config,
    pub cache: FileMap,
    pub manual: FileMap,
}

pub fn export_backup(cfg: &Config, cache: FileMap, manual: FileMap) -> String {
    serde_json::to_string_pretty(&Backup {
        version: 1,
        config: cfg.clone(),
        cache,
        manual,
    })
    .unwrap_or_default()
}

/// Parse dan validasi backup; `None` = bentuk/versi/nama file tidak valid.
pub fn parse_backup(json: &str) -> Option<Backup> {
    let b: Backup = serde_json::from_str(json).ok()?;
    if b.version != 1 {
        return None;
    }
    if !b
        .cache
        .keys()
        .chain(b.manual.keys())
        .all(|k| safe_backup_name(k))
    {
        return None;
    }
    Some(b)
}

/// Kunci backup harus nama file `.lrc`/`.src` polos (cegah path traversal saat restore).
fn safe_backup_name(name: &str) -> bool {
    name.len() > 4
        && (name.ends_with(".lrc") || name.ends_with(".src"))
        && Path::new(name).file_name().and_then(|s| s.to_str()) == Some(name)
}

pub fn parse_hex(hex: &str) -> Option<egui::Color32> {
    let h = hex.trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(egui::Color32::from_rgb(
        (v >> 16) as u8,
        (v >> 8) as u8,
        v as u8,
    ))
}

fn dirs_config() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("floating-lyrics")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_apply_their_settings_and_are_detected() {
        let mut c = Config::default();
        assert_eq!(Preset::active(&c), None);

        Preset::Fokus.apply(&mut c);
        assert!(c.karaoke && c.clear_mode);
        assert_eq!(Preset::active(&c), Some(Preset::Fokus));

        Preset::Kerja.apply(&mut c);
        assert!(!c.karaoke && !c.clear_mode);
        assert_eq!(c.lines_shown, 3);
        assert_eq!(c.bg_opacity, 0.6);
        assert_eq!(Preset::active(&c), Some(Preset::Kerja));

        Preset::Santai.apply(&mut c);
        assert!(!c.karaoke && !c.clear_mode);
        assert_eq!(c.font_size, 54.0);
        assert_eq!(Preset::active(&c), Some(Preset::Santai));

        // Manual tweak removes the match; bar mode never counts as a preset.
        c.font_size = 42.0;
        assert_eq!(Preset::active(&c), None);
        Preset::Fokus.apply(&mut c);
        c.bar_mode = true;
        assert_eq!(Preset::active(&c), None);
    }

    #[test]
    fn default_roundtrips_through_json() {
        let c = Config::default();
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.font_size, 42.0);
        assert_eq!(back.text_color, "#FFD84A");
        assert_eq!(back.lines_shown, 2);
        assert!(!back.close_to_tray);
        assert!(back.apps.contains(&"chrome".to_string()));
    }

    #[test]
    fn legacy_config_without_game_mode_defaults_false() {
        let c: Config = serde_json::from_str("{}").unwrap();
        assert!(!c.game_mode);
    }

    #[test]
    fn game_mode_roundtrips_through_json() {
        let mut c = Config::default();
        c.game_mode = true;
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert!(back.game_mode);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let c = Config::load_from(Path::new("no-such-file.json"));
        assert_eq!(c.width, 720.0);
    }

    #[test]
    fn backup_roundtrips_config_and_files() {
        let mut cfg = Config::default();
        cfg.font_size = 55.0;
        cfg.track_offsets.insert("judul|artis".into(), 500);
        let cache = FileMap::from([
            ("0123456789abcdef.lrc".into(), "[00:01.00] a".into()),
            ("fedcba9876543210.lrc".into(), "[00:02.00] b".into()),
        ]);
        let manual = FileMap::from([("1111222233334444.lrc".into(), "[00:03.00] c".into())]);
        let json = export_backup(&cfg, cache.clone(), manual.clone());
        let b = parse_backup(&json).unwrap();
        assert_eq!(b.config, cfg);
        assert_eq!(b.cache, cache);
        assert_eq!(b.manual, manual);
    }

    #[test]
    fn invalid_backup_leaves_config_unchanged() {
        let current = Config::default();
        let mut cfg = current.clone();
        for bad in [
            "bukan json",
            r#"{"version":1,"config":{}}"#,
            r#"{"version":2,"config":{},"cache":{},"manual":{}}"#,
            r#"{"version":1,"config":{},"cache":{"../evil.lrc":"x"},"manual":{}}"#,
            r#"{"version":1,"config":{},"cache":{"../evil.src":"x"},"manual":{}}"#,
        ] {
            if let Some(b) = parse_backup(bad) {
                cfg = b.config;
            }
            assert_eq!(cfg, current);
        }
    }

    #[test]
    fn parses_hex_color() {
        assert_eq!(
            parse_hex("#FFD84A"),
            Some(egui::Color32::from_rgb(0xFF, 0xD8, 0x4A))
        );
        assert_eq!(parse_hex("nope"), None);
    }
}
