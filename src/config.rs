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
            click_through: false,
            karaoke: false,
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
    fn default_roundtrips_through_json() {
        let c = Config::default();
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.font_size, 42.0);
        assert_eq!(back.text_color, "#FFD84A");
        assert_eq!(back.lines_shown, 2);
        assert!(back.apps.contains(&"chrome".to_string()));
    }

    #[test]
    fn missing_file_gives_defaults() {
        let c = Config::load_from(Path::new("no-such-file.json"));
        assert_eq!(c.width, 720.0);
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
