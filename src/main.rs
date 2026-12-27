#![windows_subsystem = "windows"]

mod config;
mod hit;
mod lyrics;
mod media;
mod romaji;
mod sync;
mod tray;
mod ttml;
mod update;
mod ui_sync;
mod ui_editor;
mod ui_search;
mod ui_menu;
mod ui_overlay;

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use config::Config;
use egui::{Align2, Color32, FontId};
use lyrics::{
    clean_artist, fetch_lyrics, parse_track, parse_track_full, Lookup, Lyrics, Record, TrackKey,
    Word,
};
use media::{Command, SessionInfo, Snapshot};
use sync::PlayClock;
#[allow(unused_imports)]
use ui_sync::{SyncWin, calibrate_offset, lrc_from_stamps, lrc_stamp};
#[allow(unused_imports)]
use ui_editor::{EditorWin, editor_plain_lines, lyrics_to_lrc, track_label};
#[allow(unused_imports)]
use ui_search::{LyricFilter, PreviewState, SearchHit, SearchMsg, SearchWin, apply_search_msg, dedup_hits, hit_can_apply, matches_filter, plain_preview_lines, remote_needs_preview, selected_plain_only};
#[allow(unused_imports)]
use ui_overlay::{SLOTS, WrapCache, active_word_wipe, has_word_timing, join_lines, wrap_breaks};

const HOVER_BG: f32 = 0.96;
const HEADER_H: f32 = 56.0;
/// Tinggi strip Mode Bilah: satu baris lirik + napas atas/bawah.
const BAR_H: f32 = 96.0;
/// Lebar minimum window: cukup untuk header penuh + judul; tinggi bebas.
const MIN_W: f32 = 540.0;
/// Footer dua baris: progres + waktu, lalu satu baris mode/toggle + transport
/// + offset yang sejajar.
const FOOTER_H: f32 = 90.0;

const PANEL_BG: Color32 = Color32::from_rgb(0x18, 0x1a, 0x21);
const PANEL_LINE: Color32 = Color32::from_rgb(0x2a, 0x2d, 0x38);
const FG: Color32 = Color32::from_rgb(0xe8, 0xea, 0xf0);
const DIM: Color32 = Color32::from_rgb(0x8a, 0x90, 0xa0);
const NEXT_FG: Color32 = Color32::from_rgb(0xc3, 0xc7, 0xd2);
const MINT: Color32 = Color32::from_rgb(0x8c, 0xf0, 0xcf);
const MENU_W: f32 = 256.0;
const MENU_BG: Color32 = Color32::from_rgb(0x1e, 0x20, 0x29);
const MENU_LINE: Color32 = Color32::from_rgb(0x2f, 0x33, 0x40);
const MENU_HOVER: Color32 = Color32::from_rgb(0x23, 0x27, 0x33);
const DANGER: Color32 = Color32::from_rgb(0xff, 0x9d, 0x9d);
const ON_MINT: Color32 = Color32::from_rgb(0x0d, 0x0f, 0x14);
const INPUT_BG: Color32 = Color32::from_rgb(0x0f, 0x11, 0x17);
const INPUT_LINE: Color32 = Color32::from_rgb(0x3a, 0x3f, 0x4d);
const ROW_HOVER: Color32 = Color32::from_rgb(0x1f, 0x22, 0x2b);
/// Mint 14% di atas permukaan gelap (sudah dipremultiply).
const MINT_14: Color32 = Color32::from_rgba_premultiplied(19, 33, 29, 36);
const LINE_ANIM: f32 = 0.38;
const CHROME_ANIM: f32 = 0.12;
/// Pilihan warna teks di menu: (nama, hex).
const PALETTE: [(&str, &str); 6] = [
    ("Kuning", "#FFD84A"),
    ("Putih", "#FFFFFF"),
    ("Sian", "#5BE7FF"),
    ("Hijau", "#7DFF8A"),
    ("Pink", "#FF8AC8"),
    ("Oranye", "#FFA24A"),
];

/// Debug sementara: jejak ke %TEMP%\fl-debug.log.
fn dbg_log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::env::temp_dir().join("fl-debug.log"))
    {
        let _ = writeln!(f, "{msg}");
    }
}


fn main() -> eframe::Result {
    let mut cfg = Config::load();
    // Prune cache otomatis > 30 hari di background supaya frame pertama cepat.
    std::thread::spawn(|| {
        lyrics::prune_cache();
    });
    // Tata letak baru (header + 5 baris + footer) butuh ruang; jendela lama
    // 720x150 dari config sebelumnya tidak bisa memuatnya.
    // Ruang untuk header + baris mode + footer.
    if cfg.height < 390.0 && !cfg.bar_mode {
        cfg.height = 420.0;
    }
    if cfg.width < MIN_W {
        cfg.width = 720.0;
    }
    let options = eframe::NativeOptions {
        // Windows wgpu surface di mesin ini tidak mendukung alpha (window jadi hitam pekat),
        // jalur GL bisa. Lihat progress.md.
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("Floating Lyrics")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_active(false)
            .with_drag_and_drop(true)
            .with_inner_size([cfg.width, cfg.height])
            .with_position([cfg.pos.0, cfg.pos.1])
            .with_min_inner_size([MIN_W, 1.0])
            // Dipikirkan saat window dibuat, sebelum explorer sempat membaca
            // ikon lama; WM_SETICON belakangan tidak cukup untuk taskbar.
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon.rgba").to_vec(),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    let start = cfg.clone();
    let r = eframe::run_native(
        "floating-lyrics",
        options,
        Box::new(move |cc| {
            hit::install(cc);
            load_fonts(&cc.egui_ctx, &start.font);
            hit::set_passthrough(start.click_through);
            Ok(Box::new(App::new(start, &cc.egui_ctx)))
        }),
    );
    dbg_log(&format!("run_native selesai: {:?}", r.as_ref().err()));
    r
}

/// Family tambahan: egui tidak punya bobot font, jadi tiap bobot jadi family.
const BOLD: &str = "inter-bold";
const SEMI: &str = "inter-semi";

/// Font lirik yang bisa dipilih. Path kosong = font bawaan (Inter).
const FONTS: &[(&str, &str)] = &[
    ("Inter", ""),
    ("Segoe UI", "C:\\Windows\\Fonts\\segoeui.ttf"),
    ("Segoe UI Semibold", "C:\\Windows\\Fonts\\seguisb.ttf"),
    ("Tahoma", "C:\\Windows\\Fonts\\tahoma.ttf"),
    ("Verdana", "C:\\Windows\\Fonts\\verdana.ttf"),
];

fn load_fonts(ctx: &egui::Context, choice: &str) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("inter", &include_bytes!("../assets/Inter-Regular.ttf")[..]),
        (BOLD, &include_bytes!("../assets/Inter-Bold.ttf")[..]),
        (SEMI, &include_bytes!("../assets/Inter-SemiBold.ttf")[..]),
    ] {
        fonts.font_data.insert(
            name.to_string(),
            Arc::new(egui::FontData::from_static(bytes)),
        );
    }
    let proportional = fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default();
    proportional.insert(0, "inter".to_string());
    let regular = proportional.clone();
    // Font pilihan user menggantikan Inter di family BOLD/SEMI (yang dipakai
    // lirik). Gagal baca file = tetap Inter.
    let chosen = FONTS
        .iter()
        .find(|(name, _)| *name == choice)
        .map(|(_, path)| *path)
        .unwrap_or("");
    let custom = (!chosen.is_empty())
        .then(|| std::fs::read(chosen).ok())
        .flatten();
    for family in [BOLD, SEMI] {
        let mut list = Vec::new();
        if let Some(bytes) = &custom {
            let id = format!("{family}-custom");
            fonts
                .font_data
                .insert(id.clone(), Arc::new(egui::FontData::from_owned(bytes.clone())));
            list.push(id);
        }
        list.push(family.to_string());
        list.extend(regular.iter().cloned());
        fonts
            .families
            .insert(egui::FontFamily::Name(family.into()), list);
    }
    // Font sistem sebagai cadangan untuk glyph yang tidak ada di Inter.
    // Segoe UI Symbol (2,4 MB) tidak dimuat: glyph langka diambil on-demand
    // oleh system-font fallback eframe.
    if let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\segoeui.ttf") {
        let name = "segoeui.ttf";
        fonts
            .font_data
            .insert(name.to_string(), Arc::new(egui::FontData::from_owned(bytes)));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push(name.to_string());
    }
    ctx.set_fonts(fonts);
}


fn text_w(ui: &egui::Ui, text: &str, size: f32, strong: bool) -> f32 {
    let font = if strong {
        FontId::new(size, egui::FontFamily::Name(SEMI.into()))
    } else {
        FontId::proportional(size)
    };
    ui.painter()
        .layout_no_wrap(text.to_string(), font, Color32::WHITE)
        .size()
        .x
}

fn clip_text(ui: &egui::Ui, text: &str, size: f32, strong: bool, max_w: f32) -> String {
    if text_w(ui, text, size, strong) <= max_w {
        return text.to_string();
    }
    let mut s = text.to_string();
    while !s.is_empty() && text_w(ui, &format!("{s}â€¦"), size, strong) > max_w {
        s.pop();
    }
    format!("{}â€¦", s.trim_end())
}

fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Nama pendek sumber pemutar dari app id SMTC. App id tak dikenal dipakai apa
/// adanya (dipotong oleh `clip_text` di menu).
fn app_label(app_id: &str) -> String {
    let id = app_id.to_lowercase();
    let known = [
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vivaldi", "Vivaldi"),
        ("firefox", "Firefox"),
        ("spotify", "Spotify"),
        ("foobar", "foobar2000"),
        ("musicbee", "MusicBee"),
        ("aimp", "AIMP"),
        ("tidal", "TIDAL"),
        ("deezer", "Deezer"),
        ("amazon", "Amazon Music"),
        ("wmplayer", "Windows Media Player"),
        ("zunemusic", "Groove Music"),
        ("applemusic", "Apple Music"),
    ];
    for (needle, name) in known {
        if id.contains(needle) {
            return name.to_string();
        }
    }
    app_id.rsplit(['\\', '/', '.']).next().unwrap_or(app_id).to_string()
}

/// Skala isi panel "lirik tidak ditemukan": penuh di area >= 290 pt,
/// menyusut sampai 0,72 di area sempit.
fn panel_scale(area_h: f32) -> f32 {
    (area_h / 290.0).clamp(0.72, 1.0)
}

/// Jeda ambang footer (pt). Saat menyempit chip langsung ke ikon supaya tidak
/// tumpang tindih; label baru kembali kalau ada ruang lebih 80 pt, sehingga
/// drag bolak-balik di sekitar ambang tidak membuat chip berkedip.
const FOOTER_HYSTERESIS: f32 = 80.0;

/// Pilih tampilan footer (label vs ikon). Responsif saat drag: menyempit
/// langsung ke ikon, membesar mengembalikan label begitu ruangnya cukup.
fn compact_for(prev: Option<bool>, needed: f32, avail: f32) -> bool {
    match prev {
        Some(true) => needed > avail - FOOTER_HYSTERESIS,
        _ => needed > avail,
    }
}

/// Titik-titik jeda hanya untuk lagu yang liriknya sudah termuat; saat lirik
/// belum ada, area tengah menampilkan status, bukan animasi jeda.
fn show_idle_dots(loaded: bool, has_track: bool, cur_idx: Option<usize>, line_ended: bool) -> bool {
    loaded && has_track && (cur_idx.is_none() || line_ended)
}

/// Opacity teks "Lirik tidak ditemukan" saat idle: timbul-hilang halus, periode 2,4 dtk.
fn missing_pulse(t: f32) -> f32 {
    0.35 + 0.65 * (0.5 + 0.5 * (t * std::f32::consts::TAU / 2.4).cos())
}

fn fade(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * a.clamp(0.0, 1.0)) as u8)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}


/// Dialog buka/simpan file Windows (comdlg32), tanpa dependency baru.
fn pick_file(
    owner: windows::Win32::Foundation::HWND,
    filter: &str,
    save: bool,
    default_name: Option<&str>,
) -> Option<std::path::PathBuf> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_OVERWRITEPROMPT,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut buf = vec![0u16; 32 * 1024];
    if let Some(name) = default_name {
        for (i, u) in name.encode_utf16().enumerate() {
            buf[i] = u;
        }
    }
    let mut flags = OFN_EXPLORER | OFN_PATHMUSTEXIST;
    flags |= if save {
        OFN_OVERWRITEPROMPT
    } else {
        OFN_FILEMUSTEXIST
    };
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: flags,
        ..Default::default()
    };
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        }
    };
    if !ok.as_bool() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    (len > 0).then(|| std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

fn pick_lrc(owner: windows::Win32::Foundation::HWND) -> Option<std::path::PathBuf> {
    pick_file(
        owner,
        "Lirik (*.lrc)\0*.lrc\0Semua file\0*.*\0\0",
        false,
        None,
    )
}

const JSON_FILTER: &str = "Backup JSON (*.json)\0*.json\0Semua file\0*.*\0\0";

/// Tanggal UTC `YYYYMMDD` untuk nama berkas backup default.
fn ymd_from_unix(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}")
}

fn today_ymd() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    ymd_from_unix(secs)
}

/// Geometri strip Mode Bilah untuk desktop virtual `(x, y, w, h)` dalam poin:
/// lebar 80% (dijepit 320..1600), tinggi [`BAR_H`], bawah-tengah dengan jarak
/// 56 pt dari tepi bawah (kira-kira di atas taskbar).
fn bar_geometry(vs: (f32, f32, f32, f32)) -> (egui::Pos2, egui::Vec2) {
    let (vx, vy, vw, vh) = vs;
    let w = (vw * 0.8).clamp(320.0, 1600.0).min((vw - 16.0).max(280.0));
    let x = vx + ((vw - w) * 0.5).max(0.0);
    let y = (vy + vh - BAR_H - 56.0).max(vy + 8.0);
    (egui::pos2(x, y), egui::vec2(w, BAR_H))
}

/// Ukuran font bilah disusutkan proporsional supaya teks muat satu baris;
/// tidak pernah di atas `start`, tidak pernah di bawah 11.
fn bar_font_size(start: f32, measured_w: f32, max_w: f32) -> f32 {
    if measured_w <= max_w || measured_w <= 0.0 {
        start
    } else {
        (start * max_w / measured_w).clamp(11.0, start)
    }
}

/// Path `.lrc` pertama dari daftar file yang dijatuhkan (abaikan ekstensi lain).
fn first_lrc_path(paths: &[std::path::PathBuf]) -> Option<&std::path::Path> {
    paths.iter().find(|p| {
        p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lrc"))
    }).map(|p| p.as_path())
}

/// Decode bytes sampul (JPEG/PNG dari SMTC) jadi gambar egui maks 128px.
fn decode_cover(bytes: &[u8]) -> Option<egui::ColorImage> {
    use std::io::Cursor;
    let img = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    // thumbnail() memperbesar gambar kecil; kecilkan hanya bila perlu.
    let img = if img.width() > 128 || img.height() > 128 {
        img.thumbnail(128, 128).to_rgba8()
    } else {
        img.to_rgba8()
    };
    let (w, h) = (img.width() as usize, img.height() as usize);
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [w, h],
        img.as_raw(),
    ))
}

/// Warna dominan dari piksel RGBA: bucket 4-bit terbanyak dirata-rata, lalu
/// channel terbesar dinaikkan ke 170 bila terlalu gelap supaya terbaca di
/// panel gelap. `None` bila semua transparan/kosong.
fn dominant_color(rgba: &[u8], w: usize, h: usize) -> Option<Color32> {
    if w == 0 || h == 0 || rgba.len() < w.saturating_mul(h).saturating_mul(4) {
        return None;
    }
    let mut counts = [0u32; 4096];
    let mut sums = [[0u64; 3]; 4096];
    for px in rgba.chunks_exact(4).take(w * h) {
        let (r, g, b, a) = (px[0], px[1], px[2], px[3]);
        if a < 128 {
            continue;
        }
        let key = ((r >> 4) as usize) * 256 + ((g >> 4) as usize) * 16 + (b >> 4) as usize;
        counts[key] += 1;
        sums[key][0] += r as u64;
        sums[key][1] += g as u64;
        sums[key][2] += b as u64;
    }
    let best = (0..4096).max_by_key(|&k| counts[k])?;
    let n = counts[best];
    if n == 0 {
        return None;
    }
    let mut avg: [u64; 3] = sums[best].map(|s| s / n as u64);
    let maxc = *avg.iter().max().unwrap();
    if maxc > 0 && maxc < 170 {
        for v in &mut avg {
            *v = (*v * 170 / maxc).min(255);
        }
    }
    Some(Color32::from_rgb(
        avg[0] as u8,
        avg[1] as u8,
        avg[2] as u8,
    ))
}

/// File .lrc kadang UTF-16 (BOM) atau UTF-8 (dengan/tanpa BOM).
fn decode_lrc(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Pesan panel. `copy()` mengembalikan judul dan deskripsi persis mockup.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PanelState {
    Loading,
    Missing,
    Failed,
}


impl PanelState {
    fn from_lookup(l: &Lookup) -> Option<Self> {
        match l {
            Lookup::Found(_) => None,
            Lookup::Loading => Some(Self::Loading),
            Lookup::Missing => Some(Self::Missing),
            Lookup::Failed => Some(Self::Failed),
        }
    }

    fn copy(self) -> (&'static str, &'static str) {
        match self {
            Self::Loading => ("Mencari lirikâ€¦", "Menghubungi LRCLIB untuk lagu ini."),
            Self::Missing => (
                "Lirik tidak ditemukan",
                "Lagu ini belum ada di LRCLIB. Coba cari dengan judul lain, atau buka file .lrc sendiri.",
            ),
            Self::Failed => (
                "Tidak bisa menghubungi LRCLIB",
                "Periksa koneksi lalu coba lagi.",
            ),
        }
    }

    fn into_lookup(self) -> Lookup {
        match self {
            Self::Loading => Lookup::Loading,
            Self::Missing => Lookup::Missing,
            Self::Failed => Lookup::Failed,
        }
    }
}




struct App {
    cfg: Config,
    clock: PlayClock,
    snap: Snapshot,
    rx: Receiver<Snapshot>,
    cmd_tx: Sender<Command>,
    lyrics: Arc<ArcSwap<Lookup>>,
    current: Option<TrackKey>,
    hidden: bool,
    /// `hidden` berasal dari "Sembunyikan sampai ganti lagu" (bukan tutup ke tray).
    hide_until_change: bool,
    menu: Option<egui::Pos2>,
    /// Submenu yang sedang terbuka (warna/font/baris).
    menu_sub: Option<MenuSub>,
    /// Menu dihitung per frame; frame pertama dipakai untuk menunggu fokus.
    menu_frames: u32,
    /// Waktu menu terakhir ditutup karena kehilangan fokus (bukan Esc/klik).
    /// Klik pada tombol â‹® tepat setelahnya adalah bagian dari aksi tutup itu
    /// sendiri, jadi diabaikan supaya menu tidak langsung terbuka lagi.
    menu_closed_at: Option<Instant>,
    /// Tinggi isi menu hasil pengukuran frame lalu (window mengikutinya).
    menu_h: f32,
    /// Status mode/font saat terakhir auto-fit tinggi window.
    fit_key: Option<(bool, u8, i32)>,
    /// Tampilan footer terakhir (true = ikon saja), untuk histeresis lebar.
    footer_compact: Option<bool>,
    /// Lebar panel frame lalu, untuk tahu window sedang di-resize.
    last_panel_w: f32,
    /// Chrome wajib tampil sampai waktu ini setelah lebar terakhir berubah.
    resize_until: Option<Instant>,
    /// True kalau lebar window baru saja berubah (lihat `resize_until`).
    resizing: bool,
    /// Judul header yang sedang tampil plus lebarnya, dibekukan selama resize
    /// supaya ellipsis tidak menambah/menghapus huruf tiap piksel drag.
    title_shown: String,
    title_shown_w: f32,
    /// Lebar yang dipakai untuk membungkus lirik, dibekukan selama resize.
    wrap_w: f32,
    /// Keluar diminta dari menu (viewport menu tidak boleh menutup dirinya).
    quit: bool,
    /// WindowLevel dikirim sekali di frame pertama (builder hanya set always-on-top).
    level_applied: bool,
    /// Teks slot lirik yang sedang tampil; `CENTER` = baris aktif.
    shown: [String; SLOTS],
    prev_shown: [String; SLOTS],
    /// Romanisasi resmi dari provider (TTML `x-roman`), sejajar dengan `shown`.
    shown_roman: [Option<String>; SLOTS],
    prev_shown_roman: [Option<String>; SLOTS],
    /// Teks yang benar-benar digambar (sudah diromaniisasi bila perlu).
    /// Dihitung sekali saat baris berganti, bukan tiap frame.
    shown_disp: [String; SLOTS],
    prev_shown_disp: [String; SLOTS],
    /// Nilai `romanize` saat `shown_disp` dibuat; berubah = hitung ulang.
    disp_romanize: bool,
    /// Hasil bungkus teks, dipakai ulang selama teks/ukuran/lebar sama.
    wrap: [WrapCache; SLOTS],
    prev_wrap: [WrapCache; SLOTS],
    line_t0: Instant,
    /// Indeks baris aktif terakhir dan posisi gulir vertikal (px) saat ubah offset.
    active_idx: Option<usize>,
    scroll_y: f32,
    last_scroll_frame: Instant,
    last_offset_at: Option<Instant>,
    /// Kapan terakhir lagu benar-benar diputar (untuk auto-hide saat jeda).
    last_playing: Instant,
    /// Lirik lagu ini dipilih manual (cari/buka file/ambil ulang sumber).
    manual: bool,
    /// Pesan singkat di bawah layar: (teks, waktu mulai, durasi detik).
    toast: Option<(String, Instant, f32)>,
    /// Sesumber pemutar live (dari thread media), untuk menu pilih sumber.
    sessions: Arc<ArcSwap<Vec<SessionInfo>>>,
    /// App id pilihan user; dibaca thread media tiap putaran.
    source: Arc<ArcSwap<Option<String>>>,
    search_win: SearchWin,
    sync_win: SyncWin,
    editor: EditorWin,
    /// Ketukan pertama tombol bersihkan cache di menu (konfirmasi dua ketuk).
    clear_armed: Option<Instant>,
    /// Backup tervalidasi yang menunggu ketukan kedua impor: (waktu, isi).
    import_armed: Option<(Instant, config::Backup)>,
    search_tx: Sender<SearchMsg>,
    search_rx: Receiver<SearchMsg>,
    /// Nomor pencarian terakhir; hasil dengan nomor lama dibuang.
    search_gen: u64,
    /// Set true untuk membatalkan pencarian berjalan; thread memeriksanya
    /// di antara sumber/variasi.
    search_cancel: Arc<AtomicBool>,
    update_tx: Sender<update::Event>,
    update_rx: Receiver<update::Event>,
    update: UpdateState,
    /// Cek pembaruan dipicu klik menu: hasilnya (termasuk "sudah terbaru")
    /// diberi tahu lewat toast.
    update_manual: bool,
    /// Nomor lookup lirik terakhir; fetch lama yang selesai terlambat tidak
    /// boleh menimpa hasil lagu yang sudah berganti.
    lookup_gen: Arc<AtomicU64>,
    /// Pesan galat kecil di panel (file .lrc tidak valid), tampil 4 detik.
    file_msg: Option<(String, Instant)>,
    /// Saklar dev `FL_FORCE_LOOKUP` untuk memaksa state panel saat probe.
    forced: Option<PanelState>,
    /// Jarak kursor ke pojok window saat drag mulai (poin logis). `None` = tidak
    /// sedang menggeser. Dipakai drag manual supaya window boleh melewati tepi
    /// atas layar; sistem move loop bawaan Windows menahannya di y=0.
    drag_anchor: Option<egui::Vec2>,
    /// Game mode terakhir kali terdeteksi fullscreen.
    game_detected: bool,
    /// Waktu pengecekan game mode terakhir.
    last_game_check: Instant,
    /// (rect baris lirik yang dirender, at_ms baris itu), diisi ulang tiap frame.
    lyric_hit: Vec<(egui::Rect, i64)>,
    /// Geometri window sebelum Mode Bilah aktif, untuk dikembalikan saat mati.
    pre_bar_geo: Option<(egui::Pos2, egui::Vec2)>,
    /// Tekstur sampul album (header) + sumber Arc-nya untuk deteksi ganti lagu.
    cover_tex: Option<egui::TextureHandle>,
    cover_src: Option<Arc<Vec<u8>>>,
    /// Warna dominan sampul, dipakai sebagai aksen bila diaktifkan.
    cover_color: Option<Color32>,
}


/// Submenu yang sedang terbuka di dalam menu.
/// Status pembaruan aplikasi.
#[derive(Clone, Debug)]
enum UpdateState {
    Idle,
    Checking,
    Available(update::Release),
    Downloading,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuSub {
    Color,
    Font,
    Rows,
    Preset,
}






impl App {
    fn new(cfg: Config, ctx: &egui::Context) -> Self {
        // Ctrl+=/- hanya untuk ukuran font lirik; zoom GUI bawaan egui akan
        // ikut memperbesar semua teks dan chrome.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let (snap_tx, snap_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (search_tx, search_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        update::cleanup_old();
        update::spawn_check(update_tx.clone(), ctx.clone(), Duration::ZERO);
        let source = Arc::new(ArcSwap::from_pointee(cfg.source_app.clone()));
        let sessions = Arc::new(ArcSwap::from_pointee(Vec::new()));
        // Kunci auto-fit kosong saat startup: frame pertama langsung
        // menyesuaikan tinggi ke mode tersimpan (karaoke = pendek), bukan
        // menimpa mode dengan tinggi sisa sesi sebelumnya.
        let fit_key = None;
        media::spawn(
            snap_tx,
            cmd_rx,
            source.clone(),
            sessions.clone(),
        );
        Self {
            cfg,
            clock: PlayClock::new(),
            snap: Snapshot::none(),
            rx: snap_rx,
            cmd_tx,
            lyrics: Arc::new(ArcSwap::from_pointee(Lookup::Missing)),
            current: None,
            hidden: false,
            hide_until_change: false,
            menu: None,
            menu_sub: None,
            menu_frames: 0,
            menu_closed_at: None,
            menu_h: 480.0,
            fit_key,
            footer_compact: None,
            last_panel_w: 0.0,
            resize_until: None,
            resizing: false,
            title_shown: String::new(),
            title_shown_w: 0.0,
            wrap_w: 0.0,
            quit: false,
            level_applied: false,
            shown: std::array::from_fn(|_| String::new()),
            prev_shown: std::array::from_fn(|_| String::new()),
            shown_roman: std::array::from_fn(|_| None),
            prev_shown_roman: std::array::from_fn(|_| None),
            shown_disp: std::array::from_fn(|_| String::new()),
            prev_shown_disp: std::array::from_fn(|_| String::new()),
            disp_romanize: false,
            wrap: std::array::from_fn(|_| WrapCache::default()),
            prev_wrap: std::array::from_fn(|_| WrapCache::default()),
            line_t0: Instant::now(),
            active_idx: None,
            scroll_y: 0.0,
            last_scroll_frame: Instant::now(),
            last_offset_at: None,
            last_playing: Instant::now(),
            manual: false,
            toast: None,
            sessions,
            source,
            search_win: SearchWin::default(),
            sync_win: SyncWin::default(),
            editor: EditorWin::default(),
            clear_armed: None,
            import_armed: None,
            search_tx,
            search_rx,
            search_gen: 0,
            search_cancel: Arc::new(AtomicBool::new(false)),
            update_tx,
            update_rx,
            update: UpdateState::Checking,
            update_manual: false,
            lookup_gen: Arc::new(AtomicU64::new(0)),
            file_msg: None,
            drag_anchor: None,
            game_detected: false,
            last_game_check: Instant::now(),
            lyric_hit: Vec::new(),
            pre_bar_geo: None,
            cover_tex: None,
            cover_src: None,
            cover_color: None,
            forced: match std::env::var("FL_FORCE_LOOKUP").as_deref() {
                Ok("loading") => Some(PanelState::Loading),
                Ok("missing") => Some(PanelState::Missing),
                Ok("failed") => Some(PanelState::Failed),
                _ => None,
            },
        }
    }

    /// Warna aksen dari sampul bila aktif dan sampul punya warna; selain
    /// itu pemanggil memakai fallback-nya sendiri (mint / warna teks).
    fn cover_accent_color(&self) -> Option<Color32> {
        if self.cfg.cover_accent {
            self.cover_color
        } else {
            None
        }
    }

    /// Decode ulang sampul hanya saat Arc byte-nya berganti (ganti lagu).
    fn sync_cover(&mut self, ctx: &egui::Context, thumb: &Option<Arc<Vec<u8>>>) {
        let same = match (&self.cover_src, thumb) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.cover_src = thumb.clone();
        match thumb.as_deref().and_then(|b| decode_cover(b)) {
            Some(img) => {
                let (w, h) = (img.resolution()[0], img.resolution()[1]);
                let mut rgba = Vec::with_capacity(w * h * 4);
                for p in img.pixels() {
                    rgba.extend_from_slice(&[p.r(), p.g(), p.b(), p.a()]);
                }
                self.cover_color = dominant_color(&rgba, w, h);
                self.cover_tex = Some(ctx.load_texture("cover", img, egui::TextureOptions::default()));
            }
            None => {
                self.cover_tex = None;
                self.cover_color = None;
            }
        }
    }

    fn on_snapshot(&mut self, ctx: &egui::Context, s: Snapshot) {
        self.sync_cover(ctx, &s.thumbnail);
        let key = if s.has_track() {
            let (title, artist, series) = parse_track_full(&s.title, &s.artist);
            Some(TrackKey {
                title,
                artist,
                album: s.album.clone(),
                duration_s: s.duration.map(|d| d.as_secs()),
                series,
            })
        } else {
            None
        };

        // Bandingkan identitas stabil (judul|artis), bukan TrackKey penuh:
        // album/durasi dari SMTC bisa datang belakangan atau berubah sedikit
        // dan kalau ikut dibandingkan, offset lagu ter-reset dan lirik
        // di-fetch ulang di tengah lagu.
        let changed = key.as_ref().map(Self::offset_key)
            != self.current.as_ref().map(Self::offset_key);
        if changed {
            self.current = key.clone();
            self.clock.reset();
            if self.hide_until_change {
                self.hidden = false;
                self.hide_until_change = false;
            }
            self.manual = false;
            self.active_idx = None;
            self.scroll_y = 0.0;
            self.last_offset_at = None;
            // Offset tersimpan per lagu; lagu baru tanpa catatan = 0.
            self.cfg.offset_ms = key
                .as_ref()
                .and_then(|k| self.cfg.track_offsets.get(&Self::offset_key(k)).copied())
                .unwrap_or(0);
            let seq = self.lookup_gen.fetch_add(1, Ordering::Relaxed);
            if let Some(key) = key {
                if let Some(forced) = self.forced {
                    self.lyrics.store(Arc::new(forced.into_lookup()));
                } else {
                    self.lyrics.store(Arc::new(Lookup::Loading));
                    let slot = self.lyrics.clone();
                    let ctx = ctx.clone();
                    let lookup_gen = self.lookup_gen.clone();
                    let want_roman = self.cfg.romanize;
                    std::thread::spawn(move || {
                        let mut got = fetch_lyrics(&key);
                        // Romanisasi aktif tapi sumber lirik (LRC) tidak
                        // menyimpan bacaan resmi: ambil TTML AMLL yang
                        // membawa `x-roman`.
                        if want_roman
                            && let Lookup::Found(l) = &got
                            && !l.lines.iter().any(|ln| ln.roman.is_some())
                            && let Lookup::Found(al) = lyrics::fetch_from_uncached("amll", &key)
                            && al.lines.iter().any(|ln| ln.roman.is_some())
                        {
                            got = Lookup::Found(al);
                        }
                        // Hanya simpan kalau ini masih lookup terbaru; fetch
                        // lagu lama yang selesai terlambat diabaikan.
                        if lookup_gen.load(Ordering::Relaxed) == seq + 1 {
                            slot.store(Arc::new(got));
                            ctx.request_repaint();
                        }
                    });
                }
            } else {
                self.lyrics.store(Arc::new(Lookup::Missing));
            }
        }

        // Saat lagu baru mulai, LastUpdatedTime bisa masih milik lagu lama.
        // Mengekstrapolasi staleness itu membuat lirik melompat jauh ke depan
        // lalu terkoreksi 1-2 detik kemudian. Untuk snapshot pertama lagu baru,
        // pakai posisi apa adanya.
        let stale = if changed {
            Duration::ZERO
        } else {
            s.staleness
        };
        self.clock
            .reanchor(s.position, stale, s.playing, Instant::now());
        if s.playing {
            self.last_playing = Instant::now();
        }
        self.snap = s;
    }

    fn position(&self) -> Duration {
        let raw = self.clock.now(Instant::now()).as_millis() as i64 + self.cfg.offset_ms;
        Duration::from_millis(raw.max(0) as u64)
    }

    /// Kunci offset per lagu; album/durasi diabaikan supaya stabil.
    fn offset_key(k: &TrackKey) -> String {
        format!("{}|{}", k.title.to_lowercase(), k.artist.to_lowercase())
    }

    fn bump_offset(&mut self, delta: i64) {
        self.cfg.offset_ms = (self.cfg.offset_ms + delta).clamp(-30_000, 30_000);
        if let Some(k) = self.current.as_ref() {
            self.cfg
                .track_offsets
                .insert(Self::offset_key(k), self.cfg.offset_ms);
        }
        self.last_offset_at = Some(Instant::now());
        self.toast = Some((
            format!("offset {:+.1} dtk", self.cfg.offset_ms as f32 / 1000.0),
            Instant::now(),
            1.6,
        ));
        self.cfg.save();
    }

    /// Atur offset supaya baris ber-at_ms ini mulai sekarang; clamp Â±30 dtk.
    fn calibrate_to(&mut self, at_ms: i64) {
        let now_ms = self.clock.now(Instant::now()).as_millis() as i64;
        self.cfg.offset_ms = calibrate_offset(now_ms, at_ms);
        if let Some(k) = self.current.as_ref() {
            self.cfg
                .track_offsets
                .insert(Self::offset_key(k), self.cfg.offset_ms);
        }
        self.last_offset_at = Some(Instant::now());
        self.toast = Some((
            format!("offset {:+.1} dtk", self.cfg.offset_ms as f32 / 1000.0),
            Instant::now(),
            1.6,
        ));
        self.cfg.save();
    }

    fn reset_offset(&mut self) {
        self.cfg.offset_ms = 0;
        if let Some(k) = self.current.as_ref() {
            self.cfg.track_offsets.remove(&Self::offset_key(k));
        }
        self.last_offset_at = Some(Instant::now());
        self.toast = Some(("offset direset".into(), Instant::now(), 1.6));
        self.cfg.save();
    }

    fn bump_font(&mut self, delta: f32) {
        self.cfg.font_size = (self.cfg.font_size + delta).clamp(16.0, 96.0);
        self.cfg.save();
    }

    /// Mode per kata butuh timestamp kata; matikan otomatis bila mode tersimpan
    /// masih menyala tetapi lirik aktif hanya line-sync biasa.
    fn sync_word_karaoke(&mut self) {
        if self.cfg.word_karaoke
            && matches!(
                &**self.lyrics.load(),
                Lookup::Found(l) if !l.lines.iter().any(|ln| !ln.words.is_empty())
            )
        {
            self.cfg.word_karaoke = false;
            self.cfg.save();
        }
    }

    fn reload_lyrics(&mut self) {
        if let Some(key) = self.current.clone() {
            let _ = std::fs::remove_file(lyrics::cache_path(&key));
        }
        self.current = None;
        self.lyrics.store(Arc::new(Lookup::Loading));
    }

    /// Ambil ulang lirik lagu aktif dari satu sumber pilihan user.
    fn refetch_from(&mut self, ctx: &egui::Context, name: &str) {
        let Some(key) = self.current.clone() else {
            return;
        };
        self.manual = true;
        self.lyrics.store(Arc::new(Lookup::Loading));
        let seq = self.lookup_gen.fetch_add(1, Ordering::Relaxed);
        let slot = self.lyrics.clone();
        let ctx = ctx.clone();
        let lookup_gen = self.lookup_gen.clone();
        let name = name.to_string();
        std::thread::spawn(move || {
            let got = lyrics::fetch_from(&name, &key);
            if lookup_gen.load(Ordering::Relaxed) == seq + 1 {
                slot.store(Arc::new(got));
                ctx.request_repaint();
            }
        });
    }

    /// Aktifkan/nonaktifkan romanisasi. Saat aktif, tarik TTML AMLL yang
    /// membawa romanisasi resmi (`x-roman`) bila lirik sekarang belum punya.
    fn set_romanize(&mut self, ctx: &egui::Context, on: bool) {
        self.cfg.romanize = on;
        self.cfg.save();
        if on {
            self.fetch_roman_from_amll(ctx);
        }
    }

    /// Lirik biasa (LRC) tidak menyimpan bacaan resmi; AMLL mengirim
    /// `ttm:role="x-roman"` yang jauh lebih akurat daripada kamus kakasi.
    fn fetch_roman_from_amll(&mut self, ctx: &egui::Context) {
        let Some(key) = self.current.clone() else {
            return;
        };
        match &**self.lyrics.load() {
            Lookup::Loading => return,
            Lookup::Found(l) if l.lines.iter().any(|ln| ln.roman.is_some()) => return,
            _ => {}
        }
        let seq = self.lookup_gen.fetch_add(1, Ordering::Relaxed);
        let slot = self.lyrics.clone();
        let ctx = ctx.clone();
        let lookup_gen = self.lookup_gen.clone();
        std::thread::spawn(move || {
            if let Lookup::Found(l) = lyrics::fetch_from_uncached("amll", &key) {
                // Jangan timpa lirik kalau AMLL tidak membawa romanisasi.
                if l.lines.iter().any(|ln| ln.roman.is_some())
                    && lookup_gen.load(Ordering::Relaxed) == seq + 1
                {
                    slot.store(Arc::new(Lookup::Found(l)));
                    ctx.request_repaint();
                }
            }
        });
    }

    /// Bersihkan cache lirik lalu cari ulang lagu aktif.
    fn clear_lyrics_cache(&mut self, ctx: &egui::Context) {
        lyrics::clear_cache();
        self.retry_lookup(ctx);
    }

    /// Tulis cache, lirik manual, dan config ke satu berkas JSON pilihan user.
    fn export_backup_dialog(&mut self) {
        let Some(owner) = hit::hwnd() else {
            return;
        };
        let default = format!("floating-lyrics-backup-{}.json", today_ymd());
        let Some(path) = pick_file(owner, JSON_FILTER, true, Some(&default)) else {
            return;
        };
        let json = config::export_backup(
            &self.cfg,
            lyrics::dir_dump(&lyrics::cache_dir()),
            lyrics::dir_dump(&lyrics::manual_dir()),
        );
        let (msg, dur) = match std::fs::write(&path, json) {
            Ok(()) => ("backup diekspor".to_string(), 2.4),
            Err(_) => ("gagal menulis backup".to_string(), 3.5),
        };
        self.toast = Some((msg, Instant::now(), dur));
    }

    /// Pilih dan validasi backup; konfirmasi ketukan kedua dilakukan di menu.
    fn arm_import_dialog(&mut self) {
        let Some(owner) = hit::hwnd() else {
            return;
        };
        let Some(path) = pick_file(owner, JSON_FILTER, false, None) else {
            return;
        };
        let parsed = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| config::parse_backup(&s));
        match parsed {
            Some(backup) => {
                self.import_armed = Some((Instant::now(), backup));
                self.toast = Some((
                    "backup valid â€” impor menimpa lirik yang sama, file lain tetap; klik \"Impor backup\" lagi".into(),
                    Instant::now(),
                    4.0,
                ));
            }
            None => {
                self.import_armed = None;
                self.toast = Some((
                    "backup tidak valid (JSON rusak atau versi beda)".into(),
                    Instant::now(),
                    3.5,
                ));
            }
        }
    }

    /// Terapkan backup tervalidasi: tulis file lirik lalu ganti config.
    fn apply_import(&mut self, ctx: &egui::Context, backup: config::Backup) {
        let cache = lyrics::dir_restore(&lyrics::cache_dir(), &backup.cache);
        let manual = lyrics::dir_restore(&lyrics::manual_dir(), &backup.manual);
        self.cfg = backup.config;
        self.cfg.save();
        load_fonts(ctx, &self.cfg.font);
        hit::set_passthrough(self.cfg.click_through);
        self.source.store(Arc::new(self.cfg.source_app.clone()));
        self.level_applied = false;
        self.retry_lookup(ctx);
        self.toast = Some((
            format!("backup diimpor Â· {cache} cache, {manual} manual"),
            Instant::now(),
            3.0,
        ));
    }

    /// Ulangi lookup lagu aktif tanpa menghapus cache.
    fn retry_lookup(&mut self, ctx: &egui::Context) {
        let Some(key) = self.current.clone() else {
            return;
        };
        self.lyrics.store(Arc::new(Lookup::Loading));
        let seq = self.lookup_gen.fetch_add(1, Ordering::Relaxed);
        let slot = self.lyrics.clone();
        let ctx = ctx.clone();
        let lookup_gen = self.lookup_gen.clone();
        std::thread::spawn(move || {
            let got = fetch_lyrics(&key);
            if lookup_gen.load(Ordering::Relaxed) == seq + 1 {
                slot.store(Arc::new(got));
                ctx.request_repaint();
            }
        });
    }

    /// Baca file .lrc pilihan user, simpan ke cache lagu aktif, tampilkan.
    fn load_lrc_file(&mut self, path: &std::path::Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|_| "File tidak bisa dibaca.".to_string())?;
        let text = decode_lrc(&bytes);
        let Some(mut lines) = lyrics::parse_checked(&text) else {
            return Err("File .lrc tidak punya timestamp yang bisa dipakai.".into());
        };
        lines.source = "File .lrc".into();
        if let Some(key) = &self.current {
            lyrics::save_manual(key, &text, "File .lrc");
        }
        // Batalkan fetch yang masih berjalan supaya hasilnya tidak menimpa
        // lirik file ini belakangan.
        self.lookup_gen.fetch_add(1, Ordering::Relaxed);
        self.lyrics.store(Arc::new(Lookup::Found(lines)));
        self.manual = true;
        Ok(())
    }

    fn open_lrc_dialog(&mut self) {
        let Some(owner) = hit::hwnd() else {
            return;
        };
        let Some(path) = pick_lrc(owner) else {
            return;
        };
        self.file_msg = match self.load_lrc_file(&path) {
            Ok(()) => None,
            Err(msg) => Some((msg, Instant::now())),
        };
    }

    /// Pilih sesi SMTC mana yang dipakai. `None` = ikuti sesi yang sedang
    /// diputar (perilaku bawaan).
    fn set_source(&mut self, app_id: Option<String>) {
        self.cfg.source_app = app_id.clone();
        self.cfg.save();
        self.source.store(Arc::new(app_id));
    }

    fn set_topmost(&mut self, on: bool) {
        self.cfg.topmost = on;
        // Diterapkan mulai frame berikutnya di `ui()`: perintah window harus
        // dikirim dari viewport lirik, bukan dari viewport menu.
        self.level_applied = false;
        self.cfg.save();
    }

    /// Aktifkan/matikan Mode Bilah: strip satu baris di tepi bawah desktop
    /// virtual. Geometri sebelum aktif disimpan untuk dikembalikan.
    fn set_bar_mode(&mut self, ctx: &egui::Context, on: bool) {
        if self.cfg.bar_mode == on {
            return;
        }
        self.cfg.bar_mode = on;
        self.cfg.save();
        if on {
            self.pre_bar_geo = Some((
                egui::pos2(self.cfg.pos.0, self.cfg.pos.1),
                egui::vec2(self.cfg.width, self.cfg.height),
            ));
            let ppp = ctx.pixels_per_point();
            let (vx, vy, vw, vh) = hit::virtual_screen();
            let vs = (
                vx as f32 / ppp,
                vy as f32 / ppp,
                vw as f32 / ppp,
                vh as f32 / ppp,
            );
            let (pos, size) = bar_geometry(vs);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        } else {
            let (pos, size) = self
                .pre_bar_geo
                .take()
                .unwrap_or((egui::pos2(200.0, 200.0), egui::vec2(720.0, 420.0)));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
        // Tinggi bilah jangan di-auto-fit balik oleh kunci mode/font.
        self.fit_key = None;
    }



}


impl App {

}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Tombol tutup window (Alt+F4): keluar atau sembunyi ke tray sesuai config.
        if !self.quit && ctx.input(|i| i.viewport().close_requested()) {
            if self.cfg.close_to_tray {
                self.hidden = true;
                self.hide_until_change = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else {
                self.quit = true;
            }
        }
        // eframe memasang WS_CAPTION lagi setelah install(); rapikan tiap frame (no-op kalau sudah bersih).
        hit::enforce_borderless();
        if self.cfg.game_mode {
            let now = Instant::now();
            if now - self.last_game_check >= Duration::from_secs(1) {
                self.last_game_check = now;
                self.game_detected = hit::foreground_is_fullscreen();
            }
        }
        // Builder hanya bisa always-on-top; status pin dari config diterapkan di sini.
        if !self.level_applied {
            self.level_applied = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.cfg.topmost {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
        }
        // Saat jendela modal terbuka, pintasan overlay dimatikan supaya ketikan
        // stempel (Spasi/Backspace) tidak memicu aksi lain. Saat di tray,
        // overlay tidak boleh merespons pintasan.
        let modal = self.search_win.open || self.sync_win.open || self.editor.open;
        let active = !modal && !self.hidden;
        if active && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F)) {
            self.open_search();
        }
        // Pintasan menu. Hanya sampai saat window fokus; klik tembus tetap
        // dilepas lewat taskbar / Alt+Tab.
        if active
            && ctx.input_mut(|i| {
                i.modifiers.ctrl && i.modifiers.alt && i.consume_key(egui::Modifiers::CTRL, egui::Key::T)
            })
        {
            self.cfg.click_through = !self.cfg.click_through;
            hit::set_passthrough(self.cfg.click_through);
            self.cfg.save();
        }
        if active && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::K)) {
            self.cfg.karaoke = !self.cfg.karaoke;
            self.cfg.save();
        }
        if active && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::R)) {
            self.set_romanize(&ctx, !self.cfg.romanize);
        }
        // C: masuk/keluar mode bersih tanpa perlu kursor ke header.
        if active && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::C)) {
            self.toggle_clear();
        }
        // B: Mode Bilah (satu-satunya jalan keluar saat strip tanpa chrome).
        if active && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::B)) {
            let on = !self.cfg.bar_mode;
            self.set_bar_mode(&ctx, on);
        }
        // Geser offset lirik lagu ini 0,1 dtk: [ = lebih awal, ] = lebih telat.
        if active
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::OpenBracket))
        {
            self.bump_offset(-100);
        }
        if active
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::CloseBracket))
        {
            self.bump_offset(100);
        }
        // Ukuran font: Ctrl+= perbesar, Ctrl+- perkecil.
        if active {
            let zoom_in = ctx.input(|i| {
                i.modifiers.ctrl
                    && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals))
            });
            let zoom_out = ctx
                .input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Minus));
            if zoom_in {
                self.bump_font(2.0);
            }
            if zoom_out {
                self.bump_font(-2.0);
            }
        }
        // H menampilkan lagi lirik yang disembunyikan dari menu.
        if !modal && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::H)) {
            self.hidden = false;
            self.hide_until_change = false;
        }
        if hit::take_show() {
            self.hidden = false;
            self.hide_until_change = false;
        }
        if hit::take_quit() {
            self.quit = true;
        }
        // File .lrc yang dijatuhkan ke overlay dipakai untuk lagu aktif.
        let hovered_paths: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .hovered_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        let drop_hover = !modal && first_lrc_path(&hovered_paths).is_some();
        if active {
            let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .collect()
            });
            if let Some(path) = first_lrc_path(&dropped).map(|p| p.to_path_buf()) {
                self.toast = Some(if self.current.is_none() {
                    (
                        "Putar lagu dulu, lalu jatuhkan file .lrc.".into(),
                        Instant::now(),
                        3.5,
                    )
                } else {
                    match self.load_lrc_file(&path) {
                        Ok(()) => ("Lirik dari file .lrc dipakai".into(), Instant::now(), 3.0),
                        Err(msg) => (msg, Instant::now(), 3.5),
                    }
                });
            }
        }
        while let Ok(s) = self.rx.try_recv() {
            self.on_snapshot(&ctx, s);
        }
        while let Ok(msg) = self.search_rx.try_recv() {
            let ready = apply_search_msg(&mut self.search_win, self.search_gen, msg);
            if let Some(idx) = ready {
                if let Some(PreviewState::Ready { lrc, .. }) =
                    self.search_win.previews.get(&idx).cloned()
                {
                    if let Some(hit) = self.search_win.results.get(idx).cloned() {
                        self.apply_preview_lrc(&lrc, &hit.source);
                    }
                }
            }
        }
        while let Ok(ev) = self.update_rx.try_recv() {
            match ev {
                update::Event::Checked(res) => {
                    let manual = std::mem::take(&mut self.update_manual);
                    match res {
                        Ok(Some(rel)) => {
                            self.toast = Some((
                                format!("Versi v{} tersedia â€” buka menu", rel.version),
                                Instant::now(),
                                4.0,
                            ));
                            self.update = UpdateState::Available(rel);
                        }
                        Ok(None) => {
                            self.update = UpdateState::Idle;
                            if manual {
                                self.toast = Some((
                                    format!("Sudah versi terbaru (v{})", update::VERSION),
                                    Instant::now(),
                                    4.0,
                                ));
                            }
                        }
                        Err(_) => {
                            self.update = UpdateState::Failed;
                            if manual {
                                self.toast = Some((
                                    "Gagal cek pembaruan".into(),
                                    Instant::now(),
                                    4.0,
                                ));
                            }
                        }
                    }
                }
                update::Event::Downloaded(Ok(path)) => match update::apply(&path) {
                    Ok(()) => self.quit = true,
                    Err(e) => {
                        self.toast = Some((
                            format!("Gagal memasang update: {e}"),
                            Instant::now(),
                            5.0,
                        ));
                        self.update = UpdateState::Failed;
                    }
                },
                update::Event::Downloaded(Err(e)) => {
                    self.toast = Some((
                        format!("Gagal mengunduh update: {e}"),
                        Instant::now(),
                        5.0,
                    ));
                    self.update = UpdateState::Failed;
                }
            }
        }
        self.sync_word_karaoke();
        // Auto-fit tinggi window saat mode/ukuran font berganti: karaoke = 2
        // baris (aktif + next), biasa = 5 baris. User tetap bebas mengubah
        // tinggi manual; fit hanya berjalan saat kunci berubah.
        let fit_key = Some((
            self.cfg.karaoke,
            self.cfg.lines_shown,
            self.cfg.font_size as i32,
        ));
        if self.fit_key != fit_key && self.current.is_some() && !self.cfg.bar_mode {
            self.fit_key = fit_key;
            let rows = if self.cfg.karaoke {
                2.0
            } else {
                // Biasa: aktif + sisi, minimal 5 baris sesuai permintaan.
                (1 + 2 * self.cfg.lines_shown.clamp(1, 3) as u32).max(5) as f32
            };
            let line_h = self.cfg.font_size * 1.32;
            let want = (line_h * rows + 24.0 + HEADER_H + FOOTER_H).round();
            let mon_h = ctx
                .input(|i| i.viewport().monitor_size)
                .map_or(1080.0, |m| m.y);
            // Lebar window tidak diubah; hanya tinggi yang disesuaikan.
            let w = ctx
                .input(|i| i.viewport().inner_rect)
                .map_or(self.cfg.width, |r| r.width());
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                w,
                want.clamp(120.0, mon_h * 0.8),
            )));
        }
        // Mode klik-tembus: window sama sekali tidak bisa diklik (header dan
        // footer ikut tembus) sampai user mengaktifkannya lewat taskbar atau
        // Alt+Tab. Mode biasa: chrome muncul saat kursor di atas window.
        let hovered = hit::cursor_over_window();
        // Saat window di-resize, lebar berubah tiap frame. Jangan sampai chrome
        // sempat fade-out gara-gara status foreground yang berkedip.
        //
        // Perubahan lebar tidak datang tiap frame (event WM_SIZE bergerombol,
        // mouse bisa berhenti sesaat). Kalau "sedang resize" hanya berarti
        // "lebar berubah di frame ini", satu frame diam langsung mematikan
        // chrome: seluruh tombol berkedip dan tiap toggle passthrough memanggil
        // SetWindowPos(FRAMECHANGED) yang mem-flash window. Jadi resize dianggap
        // masih berlangsung 0,4 dtk setelah lebar terakhir berubah.
        let panel_w = ui.max_rect().width();
        if self.last_panel_w > 0.0 && (panel_w - self.last_panel_w).abs() > 0.5 {
            self.resize_until = Some(Instant::now() + Duration::from_millis(400));
        }
        self.last_panel_w = panel_w;
        let resizing = self.resize_until.is_some_and(|t| Instant::now() < t);
        self.resizing = resizing;
        let game_hiding = self.cfg.game_mode && self.game_detected;
        let show_chrome = !game_hiding && !self.hidden
            && (self.menu.is_some()
                || hit::is_foreground()
                || resizing
                || hit::is_sizing()
                || (!self.cfg.click_through && hovered));

        let ppp = ctx.pixels_per_point();
        hit::set_chrome_heights(
            (HEADER_H * ppp) as i32,
            (FOOTER_H * ppp) as i32,
        );
        hit::set_panel_rect(0, 0, 0, 0);
        // Tak ada chrome = overlay tak terlihat, jadi seluruh window tembus klik.
        hit::set_full_passthrough(!show_chrome);
        // Selama window tidak aktif, semua klik dilewatkan termasuk chrome.
        hit::set_passthrough(self.cfg.click_through && !show_chrome);
        hit::update_transparency();

        // Simpan geometri di memori tiap frame; ditulis ke disk saat app ditutup
        // (Drop), supaya quit lewat menu ikut tersimpan.
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
            if !minimized && r.min.x > -10_000.0 && self.menu.is_none() {
                self.cfg.pos = (r.min.x, r.min.y);
                self.cfg.width = r.width();
                self.cfg.height = r.height();
            }
            // Monitor dicabut / resolusi berubah: window bisa berada di luar
            // seluruh desktop virtual. Tarik kembali ke pojok kiri atas.
            if !minimized {
                let (vx, vy, vw, vh) = hit::virtual_screen();
                let outside = r.max.x < vx as f32
                    || r.min.x > (vx + vw) as f32
                    || r.max.y < vy as f32
                    || r.min.y > (vy + vh) as f32;
                if outside {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                        60.0, 60.0,
                    )));
                }
            }
        }

        // Saat user memegang tepi window, chrome tidak boleh beranimasi sama
        // sekali: fade sekecil apa pun di tengah drag terlihat sebagai kedutan.
        // Waktu animasi 0 membuat nilai langsung ikut target.
        let chrome = ctx.animate_value_with_time(
            egui::Id::unique("chrome"),
            if show_chrome { 1.0 } else { 0.0 },
            if hit::is_sizing() { 0.0 } else { CHROME_ANIM },
        );

        self.lyric_hit.clear();
        if !self.hidden && !game_hiding {
            let panel_rect = ui.max_rect();
            let bg_op = self.cfg.bg_opacity.clamp(0.1, 1.0);
            let alpha = (chrome * bg_op * 255.0).max(0.0) as u8;
            let painter = ui.painter();
            painter.rect_filled(
                panel_rect,
                16.0,
                Color32::from_rgba_unmultiplied(
                    PANEL_BG.r(),
                    PANEL_BG.g(),
                    PANEL_BG.b(),
                    alpha,
                ),
            );
            painter.rect_stroke(
                panel_rect,
                16.0,
                egui::Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(
                        PANEL_LINE.r(),
                        PANEL_LINE.g(),
                        PANEL_LINE.b(),
                        (chrome * bg_op.max(0.2) * 255.0) as u8,
                    ),
                ),
                egui::StrokeKind::Inside,
            );

            // Geser window dari area kosong mana pun (lirik, sela, footer),
            // bukan cuma judul. Tombol tetap menang karena didaftarkan setelah
            // ini: egui memilih widget teratas pada layer yang sama.
            let drag = ui.interact(
                panel_rect,
                egui::Id::unique("window-drag"),
                egui::Sense::drag(),
            );
            self.drag_window(&ctx, &drag);

            // Auto-hide saat jeda / tidak ada lagu: fade-out 0,4 dtk setelah
            // 1,5 dtk diam. Chrome tetap bisa muncul saat kursor mendekat.
            let idle_fade = if self.cfg.hide_paused
                && !show_chrome
                && (!self.snap.has_track() || !self.snap.playing)
            {
                let t = self.last_playing.elapsed().as_secs_f32();
                (1.0 - (t - 1.5) / 0.4).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if idle_fade > 0.01 {
                self.lyrics_ui(ui, panel_rect, chrome, idle_fade);
            }
            // Mode Bilah tidak punya header/footer: strip selalu satu baris,
            // kontrol lewat menu klik-kanan / pintasan.
            if !self.cfg.bar_mode {
                ui.scope(|ui| {
                    ui.set_clip_rect(panel_rect);
                    ui.set_opacity(chrome);
                    self.chrome_ui(ui, &ctx, panel_rect);
                });
            }
            self.context_menu(&ctx);
        }
        self.search_window(&ctx);
        self.sync_window(&ctx);
        self.editor_window(&ctx);

        // Toast singkat (offset berubah, lirik manual dipakai, info per-kata).
        if !game_hiding {
            if let Some((msg, t, dur)) = self.toast.clone() {
                let age = t.elapsed().as_secs_f32();
                if age > dur {
                    self.toast = None;
                } else {
                    let fade_out = 0.5_f32.min(dur * 0.4);
                    let a = ((dur - age) / fade_out).clamp(0.0, 1.0);
                    let rect = ui.max_rect();
                    let w = text_w(ui, &msg, 13.0, true) + 28.0;
                    let c = egui::pos2(rect.center().x, rect.bottom() - FOOTER_H - 26.0);
                    let r = egui::Rect::from_center_size(c, egui::vec2(w, 28.0));
                    ui.painter().rect_filled(
                        r,
                        14.0,
                        Color32::from_rgba_unmultiplied(0x1e, 0x20, 0x29, (a * 245.0) as u8),
                    );
                    ui.painter().text(
                        c,
                        Align2::CENTER_CENTER,
                        &msg,
                        FontId::new(13.0, egui::FontFamily::Name(SEMI.into())),
                        Color32::from_rgba_unmultiplied(0x8c, 0xf0, 0xcf, (a * 255.0) as u8),
                    );
                }
                ctx.request_repaint();
            }
        }

        // Pratinjau file .lrc yang sedang digantung di atas overlay.
        if drop_hover && !game_hiding && !self.hidden {
            let rect = ui.max_rect();
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                16.0,
                Color32::from_rgba_unmultiplied(0x18, 0x1a, 0x21, 200),
            );
            painter.rect_stroke(
                rect.shrink(6.0),
                12.0,
                egui::Stroke::new(2.0, MINT),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Lepaskan untuk memakai .lrc ini",
                FontId::new(16.0, egui::FontFamily::Name(SEMI.into())),
                MINT,
            );
        }

        // Hover dipantau dari kursor OS, jadi tetap butuh repaint walau musik
        // diam. 30 fps cukup untuk lirik/karaoke; saat jeda dan chrome
        // tersembunyi turun ke 10 fps supaya overlay diam hemat CPU. Saat
        // window di-resize, minta frame secepat mungkin: kalau konten cuma
        // ikut 30 fps sementara tepi window bergerak mulus, tombol yang
        // menempel tepi terlihat berkedip/tersendat.
        let chrome_animating = chrome > 0.0 && chrome < 1.0;
        let fade_running = self.cfg.hide_paused
            && !self.snap.playing
            && self.last_playing.elapsed() < Duration::from_millis(2_000);
        let wait = if resizing {
            16
        } else if self.snap.playing
            || show_chrome
            || chrome_animating
            || fade_running
            || drop_hover
            || self.toast.is_some()
            || self.menu.is_some()
        {
            33
        } else {
            100
        };
        if self.quit {
            tray::remove();
            self.cfg.save();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            tray::sync(self.hidden);
        }
        ctx.request_repaint_after(Duration::from_millis(wait));
    }
}

impl Drop for App {
    fn drop(&mut self) {
        tray::remove();
        self.cfg.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_default_name_date_is_utc_ymd() {
        assert_eq!(ymd_from_unix(0), "19700101");
        assert_eq!(ymd_from_unix(1_709_164_800), "20240229");
    }

    #[test]
    fn search_filter_matches_row_badge() {
        let rec = |json: &str| -> Record { serde_json::from_str(json).unwrap() };
        let both = rec(
            r#"{"trackName":"A","syncedLyrics":"[00:01.00] a","plainLyrics":"a"}"#,
        );
        let plain = rec(r#"{"trackName":"A","plainLyrics":"a"}"#);
        let karaoke = rec(r#"{"trackName":"A","amllId":"x"}"#);
        let remote = rec(r#"{"trackName":"A","qqMid":"m"}"#);

        assert!(matches_filter(&both, LyricFilter::Synced));
        assert!(!matches_filter(&both, LyricFilter::Plain));
        assert!(!matches_filter(&plain, LyricFilter::Synced));
        assert!(matches_filter(&plain, LyricFilter::Plain));
        assert!(matches_filter(&karaoke, LyricFilter::Synced));
        assert!(!matches_filter(&karaoke, LyricFilter::Plain));
        assert!(!matches_filter(&remote, LyricFilter::Synced));
        assert!(!matches_filter(&remote, LyricFilter::Plain));
        assert!(matches_filter(&remote, LyricFilter::All));

        let yt = rec(r#"{"trackName":"A","ytVideoId":"vid"}"#);
        let kg = rec(r#"{"trackName":"A","kugouHash":"hash"}"#);
        for remote in [&yt, &kg] {
            assert!(!matches_filter(remote, LyricFilter::Synced));
            assert!(!matches_filter(remote, LyricFilter::Plain));
            assert!(matches_filter(remote, LyricFilter::All));
        }
    }

    #[test]
    fn narrow_width_stacks_more_than_two_lines() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ctx| {
            let tokens: Vec<String> = (0..6).map(|i| i.to_string()).collect();
            let breaks = wrap_breaks(&tokens, 10.0, egui::FontId::proportional(14.0), ctx);
            assert!(breaks.len() > 1, "teks sempit harus pecah lebih dari 2 baris");
            assert_eq!(join_lines(&tokens, &breaks).concat(), "012345");
        });
        out.textures_delta.clear();
    }

    #[test]
    fn join_lines_splits_every_break() {
        let tokens: Vec<String> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(join_lines(&tokens, &[1, 3]), vec!["a", "bc", "de"]);
        assert_eq!(join_lines(&tokens, &[]), vec!["abcde"]);
    }

    #[test]
    fn stale_search_done_does_not_overwrite() {
        let mut w = SearchWin::default();
        w.busy = true;
        w.results.push(SearchHit {
            rec: Record::default(),
            source: "lama".into(),
            score: 1.0,
        });
        w.selected = Some(0);
        // Done dengan seq basi: state jendela tidak berubah.
        let _ = apply_search_msg(&mut w, 2, SearchMsg::Done { seq: 1, hits: None });
        assert!(w.busy);
        assert_eq!(w.results.len(), 1);
        // Done dengan seq aktif dan hasil kosong: gagal + bersih.
        let _ = apply_search_msg(&mut w, 2, SearchMsg::Done { seq: 2, hits: None });
        assert!(!w.busy);
        assert!(w.failed);
        assert!(w.results.is_empty());
        assert_eq!(w.selected, None);
    }

    #[test]
    fn cancel_done_clears_busy_and_progress() {
        let mut w = SearchWin::default();
        w.busy = true;
        w.progress = Some(("LRCLIB Â· q".into(), 1, 8, Instant::now()));
        // Thread batal mengirim Done tanpa hasil; busy berhenti, progres hilang.
        let _ = apply_search_msg(&mut w, 7, SearchMsg::Done { seq: 7, hits: None });
        assert!(!w.busy);
        assert!(w.progress.is_none());
        // Progres dengan seq basi tidak menyentuh progres milik pencarian baru.
        w.progress = Some(("baru".into(), 1, 4, Instant::now()));
        let _ = apply_search_msg(&mut w, 8, SearchMsg::Progress {
            seq: 7,
            step: 2,
            total: 4,
            label: "basi".into(),
        });
        assert_eq!(w.progress.as_ref().unwrap().0, "baru");
    }

    #[test]
    fn remote_preview_gates_apply_and_ignores_stale() {
        let mut w = SearchWin::default();
        w.results.push(SearchHit {
            rec: Record {
                netease_id: Some(42),
                ..Record::default()
            },
            source: "NetEase".into(),
            score: 1.0,
        });
        w.selected = Some(0);
        w.previews.insert(0, PreviewState::Loading);
        w.pending_apply = Some(0);

        // Pratinjau dengan seq basi dibuang.
        assert_eq!(
            apply_search_msg(&mut w, 5, SearchMsg::Preview {
                seq: 4,
                index: 0,
                lrc: Some("[00:01.00] basi".into()),
            }),
            None
        );
        assert!(matches!(w.previews.get(&0), Some(PreviewState::Loading)));
        assert_eq!(w.pending_apply, Some(0));

        // Lirik kosong: ditandai tidak tersedia, tombol pakai dinonaktifkan.
        assert_eq!(
            apply_search_msg(&mut w, 5, SearchMsg::Preview {
                seq: 5,
                index: 0,
                lrc: None,
            }),
            None
        );
        assert!(matches!(w.previews.get(&0), Some(PreviewState::Unavailable)));
        assert!(!hit_can_apply(&w, Some(0)));
        assert!(w.pending_apply.is_none());

        // Pratinjau siap saat user sudah menekan Pakai: dikembalikan untuk dipakai.
        w.previews.insert(0, PreviewState::Loading);
        w.pending_apply = Some(0);
        assert_eq!(
            apply_search_msg(&mut w, 5, SearchMsg::Preview {
                seq: 5,
                index: 0,
                lrc: Some("[00:01.00] halo".into()),
            }),
            Some(0)
        );
        assert!(matches!(
            w.previews.get(&0),
            Some(PreviewState::Ready { lines, .. }) if lines.len() == 1
        ));
        assert!(hit_can_apply(&w, Some(0)));
        assert!(w.pending_apply.is_none());
    }

    #[test]
    fn remote_preview_shows_plain_yt_lines_without_timestamps() {
        let mut w = SearchWin::default();
        w.results.push(SearchHit {
            rec: Record { yt_video_id: Some("vid".into()), ..Record::default() },
            source: "YouTube Music".into(),
            score: 1.0,
        });
        w.selected = Some(0);
        w.previews.insert(0, PreviewState::Loading);
        apply_search_msg(&mut w, 1, SearchMsg::Preview {
            seq: 1,
            index: 0,
            lrc: Some("Baris satu\nBaris dua".into()),
        });
        match w.previews.get(&0) {
            Some(PreviewState::Ready { lines, .. }) => {
                assert_eq!(lines, &vec![(String::new(), "Baris satu".into()), (String::new(), "Baris dua".into())]);
            }
            _ => panic!("harus Ready teks polos"),
        }
        assert!(selected_plain_only(&w));

        // Non-YouTube Music tetap menolak teks tanpa timestamp.
        w.results[0].rec = Record { netease_id: Some(1), ..Record::default() };
        w.previews.clear();
        w.previews.insert(0, PreviewState::Loading);
        apply_search_msg(&mut w, 1, SearchMsg::Preview { seq: 1, index: 0, lrc: Some("tanpa waktu".into()) });
        assert!(matches!(w.previews.get(&0), Some(PreviewState::Unavailable)));
    }

    #[test]
    fn selected_plain_only_false_for_timed_yt_preview() {
        let mut w = SearchWin::default();
        w.results.push(SearchHit {
            rec: Record { yt_video_id: Some("vid".into()), ..Record::default() },
            source: "YouTube Music".into(),
            score: 1.0,
        });
        w.selected = Some(0);
        w.previews.insert(0, PreviewState::Ready {
            lrc: "[00:01.00] halo".into(),
            lines: vec![("00:01.00".into(), "halo".into())],
        });
        assert!(!selected_plain_only(&w));
        assert!(hit_can_apply(&w, Some(0)));
    }

    #[test]
    fn compact_hysteresis_has_a_dead_band() {
        // Menyempit: langsung ke ikon begitu tidak muat.
        assert!(compact_for(None, 1000.0, 999.0));
        assert!(!compact_for(None, 1000.0, 1000.0));
        assert!(compact_for(Some(false), 1000.0, 999.0));
        // Membesar: label baru kembali kalau ada ruang lebih 80 pt.
        assert!(compact_for(Some(true), 1000.0, 1079.0));
        assert!(!compact_for(Some(true), 1000.0, 1080.0));
    }

    #[test]
    fn panel_scale_stays_in_range() {
        assert_eq!(panel_scale(400.0), 1.0);
        let mid = panel_scale(242.0);
        assert!(mid < 0.9 && mid > 0.7);
        assert!(panel_scale(120.0) >= 0.72);
    }

    #[test]
    fn decode_cover_reads_png_bytes() {
        use image::ImageEncoder;
        let rgba = [255u8, 0, 0, 255].repeat(4);
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&rgba, 2, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        let img = decode_cover(&png).expect("png harus ter-decode");
        assert_eq!(img.resolution(), [2, 2]);
        assert_eq!(img.pixels(), &[Color32::RED; 4][..]);
        assert!(decode_cover(b"bukan gambar").is_none());
    }

    #[test]
    fn dominant_color_picks_majority_and_brightens_dark() {
        let solid =
            |r: u8, g: u8, b: u8, n: usize| [(r, g, b, 255u8)].repeat(n);
        let flat = |px: &[(u8, u8, u8, u8)]| -> Vec<u8> {
            px.iter().flat_map(|p| [p.0, p.1, p.2, p.3]).collect()
        };
        // Mayoritas biru tua: hasil tetap biru, tapi channel max dinaikkan.
        let px = flat(&solid(20, 20, 80, 16));
        let c = dominant_color(&px, 4, 4).unwrap();
        assert_eq!(c.b(), 170);
        assert_eq!(c.r(), c.g());
        assert!(c.r() < 60);
        // Mayoritas merah menang atas minoritas biru.
        let mut mixed = solid(220, 10, 10, 12);
        mixed.extend(solid(10, 10, 220, 4));
        let c = dominant_color(&flat(&mixed), 4, 4).unwrap();
        assert!(c.r() > 150 && c.b() < 80);
        // Transparan semua / kosong: tidak ada warna.
        assert_eq!(dominant_color(&[0u8; 16], 2, 2), None);
        assert_eq!(dominant_color(&[], 0, 0), None);
    }

    #[test]
    fn bar_geometry_anchors_bottom_center_of_virtual_screen() {
        let (pos, size) = bar_geometry((0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(size, egui::vec2(1536.0, BAR_H));
        assert_eq!(pos, egui::pos2(192.0, 1080.0 - BAR_H - 56.0));
        // Monitor kedua di kiri layar utama ikut dihormati.
        let (pos2, _) = bar_geometry((-1920.0, 0.0, 1920.0, 1080.0));
        assert_eq!(pos2.x, -1728.0);
    }

    #[test]
    fn bar_font_size_shrinks_to_fit_with_floor() {
        assert_eq!(bar_font_size(42.0, 100.0, 420.0), 42.0);
        assert_eq!(bar_font_size(42.0, 840.0, 420.0), 21.0);
        assert_eq!(bar_font_size(42.0, 100_000.0, 420.0), 11.0);
        assert_eq!(bar_font_size(42.0, 0.0, 420.0), 42.0);
    }

    #[test]
    fn first_lrc_path_picks_first_lrc_case_insensitively() {
        let paths = [
            std::path::PathBuf::from("sampul.png"),
            std::path::PathBuf::from("lagu.LRC"),
            std::path::PathBuf::from("lain.lrc"),
        ];
        assert_eq!(first_lrc_path(&paths), Some(paths[1].as_path()));
        assert_eq!(first_lrc_path(&paths[..1]), None);
        assert_eq!(first_lrc_path(&[]), None);
    }

    #[test]
    fn decode_lrc_reads_utf16_le_and_utf8() {
        let text = "[00:01.00] halo";
        let mut le = vec![0xFF, 0xFE];
        for u in text.encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_lrc(&le), text);
        assert_eq!(decode_lrc(text.as_bytes()), text);
    }

    #[test]
    fn idle_dots_only_with_loaded_lyrics() {
        assert!(!show_idle_dots(false, true, None, false));
        assert!(!show_idle_dots(false, true, Some(0), true));
        assert!(show_idle_dots(true, true, None, false));
        assert!(show_idle_dots(true, true, Some(0), true));
        assert!(!show_idle_dots(true, true, Some(0), false));
        assert!(!show_idle_dots(true, false, None, false));
        assert_eq!(missing_pulse(0.0), 1.0);
        assert!(missing_pulse(1.2) < 0.4);
    }

    #[test]
    fn panel_copy_matches_state() {
        assert_eq!(PanelState::Missing.copy().0, "Lirik tidak ditemukan");
        assert_eq!(PanelState::Failed.copy().0, "Tidak bisa menghubungi LRCLIB");
        assert_eq!(
            PanelState::Loading.copy().1,
            "Menghubungi LRCLIB untuk lagu ini."
        );
        assert!(PanelState::from_lookup(&Lookup::Found(lyrics::Lyrics::default())).is_none());
    }

    #[test]
    fn word_timing_requires_words() {
        let mut l = Lyrics::default();
        assert!(!has_word_timing(&Lookup::Found(l.clone())));
        assert!(!has_word_timing(&Lookup::Loading));
        l.lines.push(lyrics::Line {
            at: Duration::ZERO,
            end: None,
            text: "a".into(),
            words: vec![Word {
                at: Duration::ZERO,
                end: None,
                text: "a".into(),
            }],
            roman: None,
        });
        assert!(has_word_timing(&Lookup::Found(l)));
    }

    #[test]
    fn word_wipe_follows_active_word_not_next() {
        let w = |at_ms: u64, end_ms: Option<u64>, text: &str| Word {
            at: Duration::from_millis(at_ms),
            end: end_ms.map(Duration::from_millis),
            text: text.into(),
        };
        let words = [w(1000, Some(2000), "a "), w(2000, Some(4000), "b")];
        assert_eq!(active_word_wipe(&words, Duration::from_millis(500)), None);
        let (i, f) = active_word_wipe(&words, Duration::from_millis(1500)).unwrap();
        assert_eq!(i, 0);
        assert!((f - 0.5).abs() < 0.01);
        let (i, f) = active_word_wipe(&words, Duration::from_millis(3000)).unwrap();
        assert_eq!(i, 1);
        assert!((f - 0.5).abs() < 0.01);
        let (i, f) = active_word_wipe(&words, Duration::from_millis(9000)).unwrap();
        assert_eq!(i, 1);
        assert_eq!(f, 1.0);
    }

    #[test]
    fn lrc_from_stamps_skips_unstamped_lines() {
        let lines = ["satu".to_string(), "dua".to_string(), "tiga".to_string()];
        let stamps = [
            Some(Duration::from_millis(1_230)),
            None,
            Some(Duration::from_secs(65)),
        ];
        assert_eq!(
            lrc_from_stamps(&lines, &stamps),
            "[00:01.23]satu\n[01:05.00]tiga\n"
        );
    }

    #[test]
    fn calibrate_offset_aligns_line_to_now_and_clamps() {
        assert_eq!(calibrate_offset(10_000, 12_500), 2_500);
        assert_eq!(calibrate_offset(10_000, 9_000), -1_000);
        assert_eq!(calibrate_offset(0, 60_000), 30_000);
        assert_eq!(calibrate_offset(60_000, 0), -30_000);
    }

    #[test]
    fn dedup_hits_keeps_highest_score_order() {
        let hit = |title: &str, artist: &str, source: &str, score: f32| SearchHit {
            rec: Record {
                track_name: title.into(),
                artist_name: artist.into(),
                album_name: String::new(),
                duration: 0.0,
                synced_lyrics: None,
                plain_lyrics: None,
                amll_id: None,
                qq_mid: None,
                netease_id: None,
                yt_video_id: None,
                kugou_hash: None,
            },
            source: source.into(),
            score,
        };
        let got = dedup_hits(vec![
            hit("A", "X", "LRCLIB", 0.6),
            hit("B", "Y", "QQ Music", 0.9),
            hit("a", "x", "AMLL", 0.8),
        ]);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].rec.track_name, "B");
        assert_eq!(got[1].source, "AMLL");
        assert_eq!(got[1].score, 0.8);
    }

    #[test]
    fn editor_seed_and_plain_lines() {
        let l = lyrics::parse_lrc("[00:01.00] satu\n[01:02.50] dua\n");
        assert_eq!(lyrics_to_lrc(&l), "[00:01.00]satu\n[01:02.50]dua");
        assert_eq!(
            editor_plain_lines("[00:01.00] satu\n\n[00:02.00]dua\ntiga"),
            vec!["satu".to_string(), "dua".to_string(), "tiga".to_string()]
        );
    }
}
