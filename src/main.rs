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

const HOVER_BG: f32 = 0.96;
const HEADER_H: f32 = 56.0;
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

/// Pecah teks jadi token yang bisa dibungkus: kata (spasi ikut di belakang)
/// untuk teks Latin, atau per karakter untuk CJK tanpa spasi.
fn split_tokens(text: &str) -> Vec<String> {
    if text.split_whitespace().count() <= 1 {
        text.chars().map(|c| c.to_string()).collect()
    } else {
        text.split_inclusive(' ').map(|s| s.to_string()).collect()
    }
}

fn measure_w(ctx: &egui::Context, text: &str, font: FontId) -> f32 {
    ctx.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x)
}

/// Greedy wrap: kembalikan indeks awal tiap baris baru (tanpa batas jumlah
/// baris) supaya teks tetap utuh saat window sempit.
fn wrap_breaks(tokens: &[String], max_w: f32, font: FontId, ctx: &egui::Context) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut cur = String::new();
    for (i, tok) in tokens.iter().enumerate() {
        let test = format!("{cur}{tok}");
        if !cur.is_empty() && measure_w(ctx, &test, font.clone()) > max_w {
            breaks.push(i);
            cur.clear();
        }
        cur.push_str(tok);
    }
    breaks
}

/// Gabung token jadi baris sesuai titik potong `breaks`.
fn join_lines(tokens: &[String], breaks: &[usize]) -> Vec<String> {
    let mut lines = Vec::with_capacity(breaks.len() + 1);
    let mut start = 0;
    for &b in breaks {
        lines.push(tokens[start..b].concat());
        start = b;
    }
    lines.push(tokens[start..].concat());
    lines
}

/// Bungkus daftar kata (karaoke) jadi beberapa kelompok baris.
fn wrap_word_groups(
    ctx: &egui::Context,
    words: &[Word],
    size: f32,
    max_w: f32,
) -> Vec<Vec<Word>> {
    let font = FontId::new(size, egui::FontFamily::Name(BOLD.into()));
    let tokens: Vec<String> = words.iter().map(|w| w.text.clone()).collect();
    let breaks = wrap_breaks(&tokens, max_w, font, ctx);
    let mut groups = Vec::with_capacity(breaks.len() + 1);
    let mut start = 0;
    for &b in &breaks {
        groups.push(words[start..b].to_vec());
        start = b;
    }
    groups.push(words[start..].to_vec());
    groups
}

/// Kata yang sedang dinyanyikan pada `pos`: indeks + fraksi [0,1] bagian kata
/// yang sudah terisi. `None` = belum ada kata yang mulai.
fn active_word_wipe(words: &[Word], pos: Duration) -> Option<(usize, f32)> {
    let k = words.partition_point(|w| w.at <= pos);
    if k == 0 {
        return None;
    }
    let i = k - 1;
    let w = &words[i];
    let end = w
        .end
        .filter(|e| *e > w.at)
        .or_else(|| words.get(i + 1).map(|n| n.at))
        .unwrap_or(w.at + Duration::from_millis(500));
    let span = end.saturating_sub(w.at).as_secs_f32().max(0.05);
    let f = if pos >= end {
        1.0
    } else {
        (pos.saturating_sub(w.at).as_secs_f32() / span).clamp(0.0, 1.0)
    };
    Some((i, f))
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
    if cfg.height < 390.0 {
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

#[derive(Clone, Copy, PartialEq)]
enum Icon {
    Pin,
    Search,
    Dots,
    Close,
    /// Kursor/panah, penanda "klik tembus".
    Cursor,
    /// I-beam: sorotan per kata (belum aktif).
    PerWord,
    /// Tiga baris teks: mode biasa.
    Lines,
    /// Mikrofon: mode karaoke.
    Karaoke,
    /// Huruf A: romanisasi.
    Romaji,
    /// Tombol pemutar: sebelumnya, mundur, putar, jeda, maju, berikutnya.
    Prev,
    Rewind,
    Play,
    Pause,
    Forward,
    Next,
    /// Ikon window & logo musik.
    MusicNote,
    Minimize,
    Maximize,
    Restore,
}

/// Ikon digambar sebagai garis (bukan glyph) supaya bentuknya sama di semua
/// font dan tetap tajam saat jendela diskalakan.
fn paint_icon(painter: &egui::Painter, rect: egui::Rect, icon: Icon, color: Color32) {
    let k = 18.0 / 24.0;
    let origin = rect.center() - egui::vec2(12.0 * k, 12.0 * k);
    let p = |x: f32, y: f32| origin + egui::vec2(x * k, y * k);
    let stroke = egui::Stroke::new(1.8 * k, color);
    match icon {
        Icon::Pin => {
            painter.add(egui::Shape::closed_line(
                vec![
                    p(9.0, 3.0),
                    p(15.0, 3.0),
                    p(14.0, 9.0),
                    p(17.0, 12.0),
                    p(17.0, 14.0),
                    p(7.0, 14.0),
                    p(7.0, 12.0),
                    p(10.0, 9.0),
                ],
                stroke,
            ));
            painter.line_segment([p(12.0, 14.0), p(12.0, 22.0)], stroke);
        }
        Icon::Search => {
            painter.circle_stroke(p(11.0, 11.0), 6.0 * k, stroke);
            painter.line_segment([p(15.2, 15.2), p(20.0, 20.0)], stroke);
        }
        Icon::Dots => {
            for y in [5.0, 12.0, 19.0] {
                painter.circle_filled(p(12.0, y), 1.7 * k, color);
            }
        }
        Icon::Close => {
            painter.line_segment([p(6.0, 6.0), p(18.0, 18.0)], stroke);
            painter.line_segment([p(18.0, 6.0), p(6.0, 18.0)], stroke);
        }
        Icon::Cursor => {
            painter.add(egui::Shape::closed_line(
                vec![p(5.0, 3.0), p(19.0, 10.0), p(13.0, 12.0), p(11.0, 18.0)],
                stroke,
            ));
        }
        Icon::PerWord => {
            painter.line_segment([p(9.0, 5.0), p(15.0, 5.0)], stroke);
            painter.line_segment([p(12.0, 5.0), p(12.0, 19.0)], stroke);
            painter.line_segment([p(9.0, 19.0), p(15.0, 19.0)], stroke);
        }
        Icon::Lines => {
            for (y, x0, x1) in [(6.0, 5.0, 19.0), (12.0, 5.0, 19.0), (18.0, 5.0, 14.0)] {
                painter.line_segment([p(x0, y), p(x1, y)], stroke);
            }
        }
        Icon::Karaoke => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(9.0, 3.0), p(15.0, 13.0)),
                3.0 * k,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(6.0, 10.0), p(6.0, 13.0)], stroke);
            painter.line_segment([p(18.0, 10.0), p(18.0, 13.0)], stroke);
            painter.line_segment([p(6.0, 13.0), p(8.0, 17.0)], stroke);
            painter.line_segment([p(18.0, 13.0), p(16.0, 17.0)], stroke);
            painter.line_segment([p(8.0, 17.0), p(16.0, 17.0)], stroke);
            painter.line_segment([p(12.0, 17.0), p(12.0, 21.0)], stroke);
            painter.line_segment([p(9.0, 21.0), p(15.0, 21.0)], stroke);
        }
        Icon::Romaji => {
            painter.line_segment([p(6.5, 19.0), p(12.0, 5.0)], stroke);
            painter.line_segment([p(12.0, 5.0), p(17.5, 19.0)], stroke);
            painter.line_segment([p(9.0, 14.0), p(15.0, 14.0)], stroke);
        }
        Icon::Prev => {
            painter.add(egui::Shape::closed_line(
                vec![p(15.0, 5.0), p(6.0, 12.0), p(15.0, 19.0)],
                stroke,
            ));
            painter.line_segment([p(18.0, 5.0), p(18.0, 19.0)], stroke);
        }
        Icon::Next => {
            painter.add(egui::Shape::closed_line(
                vec![p(9.0, 5.0), p(18.0, 12.0), p(9.0, 19.0)],
                stroke,
            ));
            painter.line_segment([p(6.0, 5.0), p(6.0, 19.0)], stroke);
        }
        Icon::Play => {
            painter.add(egui::Shape::closed_line(
                vec![p(8.0, 5.0), p(19.0, 12.0), p(8.0, 19.0)],
                stroke,
            ));
        }
        Icon::Pause => {
            painter.line_segment([p(9.0, 5.0), p(9.0, 19.0)], stroke);
            painter.line_segment([p(15.0, 5.0), p(15.0, 19.0)], stroke);
        }
        Icon::Rewind => {
            for (tip_x, base_x) in [(13.0, 4.0), (21.0, 12.0)] {
                painter.add(egui::Shape::closed_line(
                    vec![
                        p(base_x, 12.0),
                        p(tip_x, 5.0),
                        p(tip_x, 19.0),
                    ],
                    stroke,
                ));
            }
        }
        Icon::Forward => {
            for (tip_x, base_x) in [(11.0, 20.0), (3.0, 12.0)] {
                painter.add(egui::Shape::closed_line(
                    vec![
                        p(base_x, 12.0),
                        p(tip_x, 5.0),
                        p(tip_x, 19.0),
                    ],
                    stroke,
                ));
            }
        }
        Icon::MusicNote => {
            painter.line_segment([p(9.0, 18.0), p(9.0, 5.0)], stroke);
            painter.line_segment([p(9.0, 5.0), p(20.0, 3.0)], stroke);
            painter.line_segment([p(20.0, 3.0), p(20.0, 16.0)], stroke);
            painter.circle_stroke(p(6.0, 18.0), 3.0 * k, stroke);
            painter.circle_stroke(p(17.0, 16.0), 3.0 * k, stroke);
        }
        Icon::Minimize => {
            painter.line_segment([p(6.0, 12.0), p(18.0, 12.0)], stroke);
        }
        Icon::Maximize => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(6.0, 6.0), p(18.0, 18.0)),
                1.5 * k,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Icon::Restore => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(5.5, 8.5), p(15.5, 18.5)),
                1.0 * k,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(8.5, 8.5), p(8.5, 5.5)], stroke);
            painter.line_segment([p(8.5, 5.5), p(18.5, 5.5)], stroke);
            painter.line_segment([p(18.5, 5.5), p(18.5, 15.5)], stroke);
            painter.line_segment([p(18.5, 15.5), p(15.5, 15.5)], stroke);
        }
    }
}

/// Tombol offset 36 pt ala mockup: latar #232733, teks 12,5.
fn offset_btn(ui: &mut egui::Ui, rect: egui::Rect, label: &str, tip: &str) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(("offset-btn", label)), egui::Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, if resp.hovered() { MENU_HOVER } else { MENU_BG });
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(12.5, egui::FontFamily::Name(SEMI.into())),
        FG,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

/// Tombol kontrol pemutar media (Prev, Rewind, Play/Pause, Forward, Next).
fn transport_btn(ui: &mut egui::Ui, rect: egui::Rect, id: &str, icon: Icon, tip: &str) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(("tr-btn", id)), egui::Sense::click());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        8.0,
        if resp.hovered() {
            Color32::from_rgb(0x2c, 0x31, 0x3e)
        } else {
            MENU_HOVER
        },
    );
    paint_icon(
        painter,
        egui::Rect::from_center_size(rect.center(), egui::vec2(16.0, 16.0)),
        icon,
        if resp.hovered() { MINT } else { FG },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

/// Toggle chip 36 pt ala mockup: latar #232733, aktif mint 14% + teks mint.
#[allow(clippy::too_many_arguments)]
fn toggle_chip(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: &str,
    label: &str,
    icon: Option<Icon>,
    active: bool,
    tip: &str,
    t: f32,
    icon_alpha: f32,
) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(id), egui::Sense::click());
    let bg = if active {
        MINT_14
    } else if resp.hovered() {
        Color32::from_rgb(0x2c, 0x31, 0x3e)
    } else {
        MENU_HOVER
    };
    let fg = if active { MINT } else { NEXT_FG };
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, 8.0, PANEL_BG);
    }
    painter.rect_filled(rect, 8.0, bg);
    let tw = text_w(ui, label, 12.5, true);
    let iw = if icon.is_some() && !label.is_empty() { 22.0 } else { 0.0 };
    let mut x = rect.center().x - (tw + iw) * 0.5;
    if let Some(icon) = icon {
        // t = 0: ikon di kiri label. t = 1: ikon sendiri di tengah chip.
        let ix0 = if label.is_empty() { rect.center().x } else { x + 8.0 };
        let ix = lerp(ix0, rect.center().x, t);
        paint_icon(
            painter,
            egui::Rect::from_center_size(egui::pos2(ix, rect.center().y), egui::vec2(16.0, 16.0)),
            icon,
            fade(fg, icon_alpha),
        );
        x += iw * (1.0 - t);
    }
    if !label.is_empty() && t < 0.99 {
        let font = if active {
            FontId::new(12.5, egui::FontFamily::Name(BOLD.into()))
        } else {
            FontId::new(12.5, egui::FontFamily::Name(SEMI.into()))
        };
        painter.text(
            egui::pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            fade(fg, 1.0 - t),
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

/// Satu baris menu ala mockup: label kiri, petunjuk kanan, hover #232733.
fn menu_row(ui: &mut egui::Ui, label: &str, hint: Option<(&str, Color32)>, danger: bool) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 27.0), egui::Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter().rect_filled(rect, 8.0, MENU_HOVER);
    }
    let color = if danger { DANGER } else { FG };
    let painter = ui.painter();
    painter.text(
        rect.left_center() + egui::vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        color,
    );
    if let Some((hint, hint_color)) = hint {
        painter.text(
            rect.right_center() - egui::vec2(12.0, 0.0),
            Align2::RIGHT_CENTER,
            hint,
            FontId::proportional(12.0),
            hint_color,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Baris status proses (cek/unduh update) dengan spinner berputar di kanan.
fn menu_busy(ui: &mut egui::Ui, label: &str) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 27.0), egui::Sense::hover());
    let p = ui.painter();
    p.text(
        rect.left_center() + egui::vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        FG,
    );
    let c = rect.right_center() - egui::vec2(16.0, 0.0);
    let r = 5.5;
    p.circle_stroke(c, r, egui::Stroke::new(1.5, MENU_LINE));
    let a = ui.input(|i| i.time) as f32 * 5.0;
    let pts: Vec<egui::Pos2> = (0..=12)
        .map(|i| {
            let t = a + i as f32 / 12.0 * std::f32::consts::PI * 1.4;
            c + egui::vec2(t.cos(), t.sin()) * r
        })
        .collect();
    p.add(egui::Shape::line(pts, egui::Stroke::new(1.8, MINT)));
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

/// Baris info tanpa hover/klik, untuk label versi di kaki menu.
fn menu_info(ui: &mut egui::Ui, text: &str) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 22.0), egui::Sense::hover());
    ui.painter().text(
        rect.left_center() + egui::vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(12.0),
        DIM,
    );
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

/// Ikon kaca pembesar dengan tanda silang di dalamnya, diskalakan bebas.
fn paint_search_off(painter: &egui::Painter, center: egui::Pos2, size: f32, color: Color32) {
    let stroke = egui::Stroke::new(size * 0.075, color);
    let c = center - egui::vec2(size * 0.05, size * 0.05);
    let r = size * 0.32;
    painter.circle_stroke(c, r, stroke);
    let d = r * std::f32::consts::FRAC_1_SQRT_2;
    painter.line_segment(
        [
            c + egui::vec2(d * 1.25, d * 1.25),
            c + egui::vec2(d * 1.95, d * 1.95),
        ],
        stroke,
    );
    let x = r * 0.45;
    painter.line_segment([c + egui::vec2(-x, -x), c + egui::vec2(x, x)], stroke);
    painter.line_segment([c + egui::vec2(x, -x), c + egui::vec2(-x, x)], stroke);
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

/// Lirik ber-timestamp kata (TTML/KPOE) sehingga sorotan per kata bisa jalan.
fn has_word_timing(lookup: &Lookup) -> bool {
    matches!(lookup, Lookup::Found(l) if l.lines.iter().any(|ln| !ln.words.is_empty()))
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

/// Hasil pencarian manual dari satu sumber, dengan skor kecocokan.
#[derive(Clone)]
struct SearchHit {
    rec: Record,
    source: String,
    score: f32,
}

/// Status pratinjau lirik untuk hasil remote (NetEase/QQ/AMLL) yang liriknya
/// belum ikut di data pencarian.
#[derive(Clone)]
enum PreviewState {
    Loading,
    Ready {
        lrc: String,
        lines: Vec<(String, String)>,
    },
    Unavailable,
}

/// Hasil remote yang liriknya perlu diambil terpisah untuk pratinjau/pemakaian.
fn remote_needs_preview(rec: &Record) -> bool {
    rec.synced().is_none()
        && (rec.amll_id.is_some()
            || rec.qq_mid.is_some()
            || rec.netease_id.is_some()
            || rec.yt_video_id.is_some()
            || rec.kugou_hash.is_some())
}

/// Baris pratinjau teks polos (tanpa timestamp).
fn plain_preview_lines(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| (String::new(), l.to_string()))
        .collect()
}

/// Pesan dari thread pencarian: progres per sumber/variasi, hasil akhir, dan
/// pratinjau lirik hasil remote.
enum SearchMsg {
    Progress { seq: u64, step: usize, total: usize, label: String },
    Done { seq: u64, hits: Option<Vec<SearchHit>> },
    Preview { seq: u64, index: usize, lrc: Option<String> },
}

/// Terapkan pesan dari thread pencarian ke state jendela. Pesan dengan `seq`
/// yang sudah basi dibuang: hasil lama tidak boleh menimpa lagu aktif.
/// Mengembalikan indeks hasil remote yang siap langsung dipakai (bila user
/// menekan "Pakai" saat pratinjaunya masih dimuat).
fn apply_search_msg(w: &mut SearchWin, cur_gen: u64, msg: SearchMsg) -> Option<usize> {
    match msg {
        SearchMsg::Progress { seq, step, total, label } if seq == cur_gen => {
            // Waktu mulai dipertahankan dari langkah pertama supaya hitungan
            // berjalan tidak reset tiap langkah.
            let start = w.progress.as_ref().map(|p| p.3).unwrap_or_else(Instant::now);
            w.progress = Some((label, step, total, start));
        }
        SearchMsg::Done { seq, hits } if seq == cur_gen => {
            w.busy = false;
            w.progress = None;
            w.previews.clear();
            w.pending_apply = None;
            match hits {
                Some(list) => {
                    w.failed = false;
                    w.selected = (!list.is_empty()).then_some(0);
                    w.results = list;
                }
                None => {
                    w.failed = true;
                    w.selected = None;
                    w.results.clear();
                }
            }
        }
        SearchMsg::Preview { seq, index, lrc } if seq == cur_gen => {
            if !w
                .results
                .get(index)
                .is_some_and(|h| remote_needs_preview(&h.rec))
            {
                return None;
            }
            let state = match lrc {
                Some(lrc) => {
                    let mut lines = lyrics::preview_lines(&lrc);
                    if lines.is_empty()
                        && w.results
                            .get(index)
                            .is_some_and(|h| h.rec.yt_video_id.is_some())
                    {
                        lines = plain_preview_lines(&lrc);
                    }
                    if lines.is_empty() {
                        PreviewState::Unavailable
                    } else {
                        PreviewState::Ready { lrc, lines }
                    }
                }
                None => PreviewState::Unavailable,
            };
            let ready = matches!(state, PreviewState::Ready { .. });
            w.previews.insert(index, state);
            if w.pending_apply == Some(index) {
                w.pending_apply = None;
                return ready.then_some(index);
            }
        }
        _ => {} // seq basi -> buang
    }
    None
}

/// Hasil bisa dipakai: punya lirik lokal, atau remote yang pratinjaunya ada.
fn hit_can_apply(w: &SearchWin, index: Option<usize>) -> bool {
    let Some(i) = index else { return false };
    let Some(h) = w.results.get(i) else { return false };
    (h.rec.usable() || h.rec.plain().is_some())
        && !matches!(w.previews.get(&i), Some(PreviewState::Unavailable))
}

/// Hasil terpilih hanya teks polos (tombol jadi "Sinkronkan").
fn selected_plain_only(w: &SearchWin) -> bool {
    let Some(i) = w.selected else { return false };
    let Some(h) = w.results.get(i) else { return false };
    if h.rec.plain_only() {
        return true;
    }
    matches!(
        w.previews.get(&i),
        Some(PreviewState::Ready { lrc, .. }) if lyrics::parse_checked(lrc).is_none()
    )
}

/// Urutkan skor menurun lalu buang duplikat judul+artis (case-insensitive).
fn dedup_hits(mut hits: Vec<SearchHit>) -> Vec<SearchHit> {
    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.rec.track_name.cmp(&b.rec.track_name))
    });
    let mut seen = std::collections::HashSet::new();
    hits.retain(|h| {
        seen.insert((
            h.rec.track_name.trim().to_lowercase(),
            h.rec.artist_name.trim().to_lowercase(),
        ))
    });
    hits
}

/// Satu hasil pencarian: judul + artis Â· album Â· sumber Â· skor, durasi, badge jenis lirik.
fn search_row(ui: &mut egui::Ui, hit: &SearchHit, selected: bool) -> egui::Response {
    let rec = &hit.rec;
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 58.0), egui::Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 10.0, MENU_HOVER);
        painter.rect_stroke(
            rect,
            10.0,
            egui::Stroke::new(1.0, MINT),
            egui::StrokeKind::Inside,
        );
    } else if resp.hovered() {
        painter.rect_filled(rect, 10.0, ROW_HOVER);
    }

    let karaoke = rec.amll_id.is_some();
    let remote = rec.qq_mid.is_some()
        || rec.netease_id.is_some()
        || rec.yt_video_id.is_some()
        || rec.kugou_hash.is_some();
    let synced = rec.synced().is_some();
    let badge_text = if karaoke {
        "Karaoke"
    } else if synced {
        "Tersinkron"
    } else if remote {
        "Lirik online"
    } else {
        "Teks biasa"
    };
    let synced = synced || karaoke;
    let bw = text_w(ui, badge_text, 11.5, false) + 16.0;
    let badge = egui::Rect::from_min_size(
        egui::pos2(rect.right() - 12.0 - bw, rect.center().y - 11.0),
        egui::vec2(bw, 22.0),
    );
    painter.rect_filled(badge, 6.0, if synced { MINT_14 } else { PANEL_LINE });
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        badge_text,
        FontId::proportional(11.5),
        if synced { MINT } else { NEXT_FG },
    );

    let dur_x = badge.left() - 10.0;
    if rec.duration > 0.0 {
        painter.text(
            egui::pos2(dur_x, rect.center().y),
            Align2::RIGHT_CENTER,
            mmss(rec.duration),
            FontId::proportional(12.0),
            DIM,
        );
    }

    let text_right = dur_x - text_w(ui, "00:00", 12.0, false) - 12.0;
    let max_w = (text_right - rect.left() - 12.0).max(40.0);
    painter.text(
        egui::pos2(rect.left() + 12.0, rect.center().y - 10.0),
        Align2::LEFT_CENTER,
        clip_text(ui, &rec.track_name, 14.0, true, max_w),
        FontId::new(14.0, egui::FontFamily::Name(SEMI.into())),
        FG,
    );
    let mut sub_parts = vec![hit.source.clone(), format!("skor {:.2}", hit.score)];
    if !rec.artist_name.is_empty() {
        sub_parts.push(rec.artist_name.clone());
    }
    if !rec.album_name.is_empty() {
        sub_parts.push(rec.album_name.clone());
    }
    let sub = sub_parts.join(" Â· ");
    painter.text(
        egui::pos2(rect.left() + 12.0, rect.center().y + 11.0),
        Align2::LEFT_CENTER,
        clip_text(ui, &sub, 12.0, false, max_w),
        FontId::proportional(12.0),
        DIM,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn pill(
    ui: &mut egui::Ui,
    id: &str,
    rect: egui::Rect,
    label: &str,
    bg: Color32,
    fg: Color32,
    enabled: bool,
) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(id), egui::Sense::click());
    let hovered = enabled && resp.hovered();
    let fill = if !enabled {
        Color32::from_rgb(0x21, 0x24, 0x2c)
    } else if hovered {
        Color32::from_rgb(0x2c, 0x31, 0x3e)
    } else {
        bg
    };
    ui.painter().rect_filled(rect, 10.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(13.5, egui::FontFamily::Name(SEMI.into())),
        if enabled { fg } else { DIM },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && enabled
}

fn chip(ui: &mut egui::Ui, rect: egui::Rect, label: &str, active: bool) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(("chip", label)), egui::Sense::click());
    let bg = if active {
        MINT_14
    } else if resp.hovered() {
        Color32::from_rgb(0x2c, 0x31, 0x3e)
    } else {
        MENU_HOVER
    };
    ui.painter().rect_filled(rect, 16.0, bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if active { MINT } else { NEXT_FG },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Kolom cari dengan label melayang: label tampil sebagai hint di dalam
/// kotak, lalu mengecil ke pojok kiri atas saat kolom fokus atau terisi.
fn search_field(
    ui: &mut egui::Ui,
    id: &str,
    rect: egui::Rect,
    text: &mut String,
    label: &str,
    request_focus: bool,
) -> egui::Response {
    ui.painter().rect_filled(rect, 10.0, INPUT_BG);
    let edit_id = ui.make_persistent_id(id);
    let focused_before = ui.memory(|m| m.has_focus(edit_id));
    let t = ui.ctx().animate_bool_with_time(
        ui.scope_id().with(id),
        focused_before || !text.is_empty(),
        0.15,
    );
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 14.0, rect.top() + 4.0),
        egui::pos2(rect.right() - 10.0, rect.bottom() - 4.0),
    );
    let edit = ui.put(
        text_rect,
        egui::TextEdit::singleline(text)
            .id(edit_id)
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(14.0))
            .text_color(FG)
            .align(Align2::LEFT_CENTER)
            .margin(egui::Margin::ZERO),
    );
    if request_focus {
        edit.request_focus();
    }
    let focused = edit.has_focus();
    let painter = ui.painter();
    painter.rect_stroke(
        rect,
        10.0,
        egui::Stroke::new(1.0, if focused { MINT } else { INPUT_LINE }),
        egui::StrokeKind::Inside,
    );
    let size = lerp(14.0, 11.0, t);
    let anchor = egui::pos2(
        rect.left() + lerp(14.0, 12.0, t),
        lerp(rect.center().y, rect.top(), t),
    );
    let color = if focused {
        MINT
    } else if !text.is_empty() {
        NEXT_FG
    } else {
        DIM
    };
    let w = text_w(ui, label, size, false);
    if t > 0.5 {
        let l = anchor.x - 4.0;
        let r = anchor.x + w + 4.0;
        // Putuskan garis atas di belakang label, seperti label outlined Material.
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(l, rect.top() - 1.5),
                egui::pos2(r, rect.top()),
            ),
            0.0,
            PANEL_BG,
        );
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(l, rect.top()),
                egui::pos2(r, rect.top() + 1.5),
            ),
            0.0,
            INPUT_BG,
        );
    }
    painter.text(
        anchor,
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(size),
        color,
    );
    edit
}

fn menu_sep(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 6.0), egui::Sense::hover());
    ui.painter().hline(
        (rect.left() + 6.0)..=(rect.right() - 6.0),
        rect.center().y,
        egui::Stroke::new(1.0, MENU_LINE),
    );
}

/// Jumlah slot lirik: 3 sebelum & 3 sesudah baris aktif.
const SLOTS: usize = 7;
const CENTER: usize = SLOTS / 2;

/// Skala font per jarak dari baris aktif.
fn slot_scale(dist: usize) -> f32 {
    match dist {
        0 => 1.0,
        1 => 0.68,
        2 => 0.56,
        _ => 0.46,
    }
}

/// Hasil bungkus satu slot lirik. Dihitung ulang hanya saat teks, ukuran, atau
/// lebar berubah supaya tiap frame tidak mengukur teks yang sama berulang.
struct WrapCache {
    text: String,
    size_bits: u32,
    max_w_bits: u32,
    lines: Vec<String>,
}

impl Default for WrapCache {
    fn default() -> Self {
        Self {
            text: String::new(),
            size_bits: 0,
            max_w_bits: 0,
            lines: Vec::new(),
        }
    }
}

impl WrapCache {
    fn update(
        &mut self,
        ctx: &egui::Context,
        text: &str,
        size: f32,
        bold: bool,
        max_w: f32,
    ) {
        let stale = self.text != text
            || self.size_bits != size.to_bits()
            || self.max_w_bits != max_w.to_bits();
        if stale {
            let lines = wrap_text_lines(ctx, text, size, bold, max_w);
            self.lines.clear();
            self.lines.extend(lines);
            self.text.clear();
            self.text.push_str(text);
            self.size_bits = size.to_bits();
            self.max_w_bits = max_w.to_bits();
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LyricFilter {
    All,
    Synced,
    Plain,
}

/// Filter mengikuti badge baris: synced mencakup karaoke, teks biasa hanya
/// hasil tanpa timestamp (bukan hasil synced yang kebetulan punya plain).
fn matches_filter(rec: &Record, filter: LyricFilter) -> bool {
    match filter {
        LyricFilter::All => true,
        LyricFilter::Synced => rec.synced().is_some() || rec.amll_id.is_some(),
        LyricFilter::Plain => rec.plain_only(),
    }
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
}

struct SearchWin {
    open: bool,
    title: String,
    artist: String,
    results: Vec<SearchHit>,
    /// Indeks di `results`, bukan indeks baris yang terlihat.
    selected: Option<usize>,
    filter: LyricFilter,
    busy: bool,
    failed: bool,
    focus: bool,
    /// Progres terakhir: (label, step, total, waktu mulai pencarian).
    progress: Option<(String, usize, usize, Instant)>,
    /// Posisi awal hanya dikirim sekali; setelah itu user bebas menggeser.
    placed: bool,
    /// Pratinjau lirik hasil remote per indeks `results`.
    previews: std::collections::HashMap<usize, PreviewState>,
    /// Indeks hasil remote yang menunggu pratinjau selesai lalu langsung dipakai.
    pending_apply: Option<usize>,
}

impl Default for SearchWin {
    fn default() -> Self {
        Self {
            open: false,
            title: String::new(),
            artist: String::new(),
            results: Vec::new(),
            selected: None,
            filter: LyricFilter::All,
            busy: false,
            failed: false,
            focus: false,
            progress: None,
            placed: false,
            previews: std::collections::HashMap::new(),
            pending_apply: None,
        }
    }
}

/// Jendela "Sinkronkan Lirik": stempel baris teks biasa mengikuti lagu.
struct SyncWin {
    open: bool,
    lines: Vec<String>,
    stamps: Vec<Option<Duration>>,
    /// Indeks baris yang menunggu stempel berikutnya.
    next: usize,
    placed: bool,
    track: Option<TrackKey>,
    title: String,
}

impl Default for SyncWin {
    fn default() -> Self {
        Self {
            open: false,
            lines: Vec::new(),
            stamps: Vec::new(),
            next: 0,
            placed: false,
            track: None,
            title: String::new(),
        }
    }
}

/// Jendela "Edit Lirik": sunting LRC/teks lalu simpan sebagai lirik manual.
struct EditorWin {
    open: bool,
    text: String,
    /// Isi awal saat editor dibuka; pembanding untuk status belum disimpan.
    baseline: String,
    track: Option<TrackKey>,
    title: String,
    placed: bool,
    dirty: bool,
    /// Kapan terakhir teks berubah; draft ditulis setelah jeda 800 ms.
    draft_at: Option<Instant>,
    /// Ketukan pertama Esc/âœ• saat ada perubahan belum disimpan.
    close_armed_at: Option<Instant>,
    error: Option<String>,
    /// Teks biasa (tanpa timestamp) siap dikirim ke Tap Sinkron.
    offer_sync: bool,
    focus: bool,
}

impl Default for EditorWin {
    fn default() -> Self {
        Self {
            open: false,
            text: String::new(),
            baseline: String::new(),
            track: None,
            title: String::new(),
            placed: false,
            dirty: false,
            draft_at: None,
            close_armed_at: None,
            error: None,
            offer_sync: false,
            focus: false,
        }
    }
}

fn lrc_stamp(at: Duration) -> String {
    let ms = at.as_millis();
    format!(
        "[{:02}:{:02}.{:02}]",
        ms / 60_000,
        ms % 60_000 / 1000,
        ms % 1000 / 10
    )
}

/// Bentuk LRC `[mm:ss.xx]teks` dari baris + stempel. Baris yang belum
/// distempel dilewati supaya pengguna boleh berhenti di tengah lagu.
fn lrc_from_stamps(lines: &[String], stamps: &[Option<Duration>]) -> String {
    let mut out = String::new();
    for (line, stamp) in lines.iter().zip(stamps) {
        let Some(at) = stamp else { continue };
        out.push_str(&lrc_stamp(*at));
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Offset yang membuat baris `at_ms` mulai pada posisi mentah `now_ms`.
fn calibrate_offset(now_ms: i64, at_ms: i64) -> i64 {
    (at_ms - now_ms).clamp(-30_000, 30_000)
}

/// Isi awal editor: lirik aktif dikembalikan ke bentuk LRC.
fn lyrics_to_lrc(l: &Lyrics) -> String {
    l.lines
        .iter()
        .map(|ln| format!("{}{}", lrc_stamp(ln.at), ln.text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Baris teks biasa untuk Tap Sinkron; timestamp LRC yang tertinggal dibuang.
fn editor_plain_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            if lyrics::parse_time(&stripped[..end]).is_none() {
                break;
            }
            rest = stripped[end + 1..].trim_start();
        }
        let rest = rest.trim();
        if !rest.is_empty() {
            out.push(rest.to_string());
        }
    }
    out
}

fn track_label(k: &TrackKey) -> String {
    if k.artist.is_empty() {
        k.title.clone()
    } else {
        format!("{} â€” {}", k.title, k.artist)
    }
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
            forced: match std::env::var("FL_FORCE_LOOKUP").as_deref() {
                Ok("loading") => Some(PanelState::Loading),
                Ok("missing") => Some(PanelState::Missing),
                Ok("failed") => Some(PanelState::Failed),
                _ => None,
            },
        }
    }

    fn on_snapshot(&mut self, ctx: &egui::Context, s: Snapshot) {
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

    /// Buka jendela Cari Lagu (tombol cari / Ctrl+F / menu).
    fn open_search(&mut self) {
        // Selalu isi dengan lagu yang sedang diputar, bukan sisa pencarian lama.
        let (title, artist) = self
            .current
            .as_ref()
            .map(|k| (k.title.clone(), k.artist.clone()))
            .unwrap_or_default();
        // Hasil pencarian yang masih berjalan dari pembukaan sebelumnya basi.
        self.search_gen = self.search_gen.wrapping_add(1);
        let w = &mut self.search_win;
        w.open = true;
        w.focus = true;
        w.title = title;
        w.artist = artist;
        w.results.clear();
        w.selected = None;
        w.busy = false;
        w.failed = false;
        w.progress = None;
        w.previews.clear();
        w.pending_apply = None;
        let has_query = !w.title.is_empty() || !w.artist.is_empty();
        // Jendela tidak kosong saat dibuka: langsung cari lagu yang diputar.
        if has_query {
            self.start_search();
        }
    }

    fn start_search(&mut self) {
        let title = self.search_win.title.trim().to_string();
        let artist = self.search_win.artist.trim().to_string();
        if title.is_empty() && artist.is_empty() {
            return;
        }
        self.search_win.busy = true;
        self.search_win.failed = false;
        self.search_win.progress = None;
        self.search_win.previews.clear();
        self.search_win.pending_apply = None;
        self.search_gen = self.search_gen.wrapping_add(1);
        let seq = self.search_gen;
        let tx = self.search_tx.clone();
        let cancel = self.search_cancel.clone();
        self.search_cancel.store(false, Ordering::Relaxed);
        let duration = self.current.as_ref().and_then(|k| k.duration_s);
        let queries = lyrics::parse_fields(&title, &artist);
        std::thread::spawn(move || {
            let (q_title, q_artist) = (title, artist);
            let sources: [(&str, fn(&str) -> Option<Vec<Record>>); 6] = [
                ("LRCLIB", lyrics::search_records),
                ("AMLL", lyrics::search_amll),
                ("NetEase", lyrics::search_netease),
                ("QQ Music", lyrics::search_qq),
                ("YouTube Music", lyrics::search_youtube_music),
                ("KuGou", lyrics::search_kugou),
            ];
            // Langkah = sumber Ã— variasi kueri (+1 LRCMux), dicari berurutan
            // supaya bisa melapor progres dan berhenti di antara langkah.
            let total = sources.len() * queries.len().max(1) + 1;
            let mut step = 0;
            let mut got_any = false;
            let mut hits = Vec::new();
            // LRCMux butuh judul + artis terpisah, bukan teks bebas.
            if !q_title.is_empty() && !q_artist.is_empty() && !cancel.load(Ordering::Relaxed) {
                step += 1;
                let _ = tx.send(SearchMsg::Progress {
                    seq,
                    step,
                    total,
                    label: format!("LRCMux Â· {q_title} {q_artist}"),
                });
                if let Some(recs) = lyrics::search_lrcmux(&q_title, &q_artist) {
                    got_any = true;
                    hits.extend(recs.into_iter().map(|rec| SearchHit {
                        score: lyrics::score(&rec, &q_title, &q_artist, None, duration),
                        source: "LRCMux".to_string(),
                        rec,
                    }));
                }
            }
            for (label, search) in sources.iter().copied() {
                for q in &queries {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = tx.send(SearchMsg::Done { seq, hits: None });
                        return;
                    }
                    step += 1;
                    let _ = tx.send(SearchMsg::Progress {
                        seq,
                        step,
                        total,
                        label: format!("{label} Â· {q}"),
                    });
                    if let Some(recs) = search(q) {
                        got_any = true;
                        hits.extend(recs.into_iter().map(|rec| {
                            let score =
                                lyrics::score(&rec, &q_title, &q_artist, None, duration);
                            SearchHit {
                                rec,
                                source: label.to_string(),
                                score,
                            }
                        }));
                    }
                }
            }
            let mut list = dedup_hits(hits);
            list.truncate(50);
            let _ = tx.send(SearchMsg::Done { seq, hits: got_any.then_some(list) });
        });
    }

    /// Ambil pratinjau lirik untuk hasil remote (NetEase/QQ/AMLL) di latar.
    fn request_preview(&mut self, index: usize) {
        let Some(hit) = self.search_win.results.get(index).cloned() else {
            return;
        };
        if !remote_needs_preview(&hit.rec) || self.search_win.previews.contains_key(&index) {
            return;
        }
        self.search_win.previews.insert(index, PreviewState::Loading);
        let seq = self.search_gen;
        let tx = self.search_tx.clone();
        std::thread::spawn(move || {
            let lrc = lyrics::fetch_remote_lrc(&hit.rec);
            let _ = tx.send(SearchMsg::Preview { seq, index, lrc });
        });
    }

    /// Simpan lirik remote yang sudah diambil sebagai lirik manual lalu tampilkan.
    fn apply_remote_lrc(&mut self, lrc: &str, source: &str) {
        let Some(mut parsed) = lyrics::parse_checked(lrc) else {
            return;
        };
        if let Some(key) = &self.current {
            lyrics::save_manual(key, lrc, source);
        }
        parsed.source = source.to_string();
        self.manual = true;
        self.lyrics.store(Arc::new(Lookup::Found(parsed)));
        self.search_win.open = false;
        self.search_win.results.clear();
        self.search_win.pending_apply = None;
    }

    /// Pakai pratinjau remote: LRC bertimestamp disimpan sebagai manual, teks
    /// polos dibuka di jendela sinkron.
    fn apply_preview_lrc(&mut self, lrc: &str, source: &str) {
        if lyrics::parse_checked(lrc).is_some() {
            self.apply_remote_lrc(lrc, source);
        } else {
            self.open_sync(lrc);
        }
    }

    /// Pakai hasil pilihan: simpan ke cache lagu ini lalu tampilkan.
    fn apply_search_pick(&mut self, _ctx: &egui::Context) {
        let Some(index) = self.search_win.selected else {
            return;
        };
        let Some(hit) = self.search_win.results.get(index).cloned() else {
            return;
        };
        let source = hit.source;
        let rec = hit.rec;
        // Hasil remote belum punya lirik di data pencarian: pakai pratinjau yang
        // sudah diambil, atau tunggu di latar tanpa menutup jendela.
        if remote_needs_preview(&rec) {
            match self.search_win.previews.get(&index) {
                Some(PreviewState::Ready { lrc, .. }) => {
                    let lrc = lrc.clone();
                    self.apply_preview_lrc(&lrc, &source);
                }
                Some(PreviewState::Unavailable) => {
                    self.search_win.pending_apply = None;
                    self.toast = Some((
                        format!("Lirik {source} tidak tersedia untuk lagu ini"),
                        Instant::now(),
                        3.0,
                    ));
                }
                _ => {
                    self.search_win.pending_apply = Some(index);
                    self.request_preview(index);
                }
            }
            return;
        }
        // Hasil teks biasa tidak bisa ditampilkan langsung; buka jendela
        // sinkronisasi supaya user bisa menstempel baris sambil lagu berjalan.
        if rec.synced().is_none() {
            if let Some(plain) = rec.plain() {
                self.open_sync(plain);
            }
            return;
        }
        let Some(lrc) = rec.synced().map(str::to_string) else {
            return;
        };
        self.manual = true;
        self.search_win.open = false;
        self.search_win.results.clear();
        if let Some(key) = &self.current {
            lyrics::save_manual(key, &lrc, &source);
        }
        let mut parsed = lyrics::parse_lrc(&lrc);
        parsed.source = source;
        self.lyrics.store(Arc::new(Lookup::Found(parsed)));
    }

    /// Buka jendela sinkron untuk lirik teks biasa.
    fn open_sync(&mut self, plain: &str) {
        let lines: Vec<String> = plain
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        if lines.is_empty() {
            return;
        }
        self.search_win.open = false;
        self.search_win.results.clear();
        let title = self
            .current
            .as_ref()
            .map(|k| match k.artist.as_str() {
                "" => k.title.clone(),
                a => format!("{} â€” {}", k.title, a),
            })
            .unwrap_or_else(|| "Tanpa lagu aktif".into());
        self.sync_win = SyncWin {
            open: true,
            stamps: vec![None; lines.len()],
            lines,
            next: 0,
            placed: false,
            track: self.current.clone(),
            title,
        };
    }

    /// Simpan stempel sebagai LRC ke cache lagu lalu tampilkan.
    fn save_sync(&mut self) {
        let lrc = lrc_from_stamps(&self.sync_win.lines, &self.sync_win.stamps);
        if lrc.trim().is_empty() {
            return;
        }
        let key = self.sync_win.track.clone().or_else(|| self.current.clone());
        if let Some(key) = key {
            lyrics::save_manual(&key, &lrc, "Sinkron manual");
            if self
                .current
                .as_ref()
                .is_some_and(|k| Self::offset_key(k) == Self::offset_key(&key))
            {
                let mut parsed = lyrics::parse_lrc(&lrc);
                parsed.source = "Sinkron manual".into();
                self.lyrics
                    .store(Arc::new(Lookup::Found(parsed)));
                self.manual = true;
            }
            self.toast = Some(("lirik tersinkron".into(), Instant::now(), 1.8));
        }
        self.sync_win.open = false;
        self.sync_win.placed = false;
        self.search_win.open = false;
        self.search_win.results.clear();
    }

    /// Jendela "Sinkronkan Lirik": stempel manual baris teks biasa.
    fn sync_window(&mut self, ctx: &egui::Context) {
        if !self.sync_win.open {
            return;
        }
        let game_hiding = self.cfg.game_mode && self.game_detected;
        let mut builder = egui::ViewportBuilder::default()
            .with_title("Sinkronkan Lirik")
            .with_inner_size([720.0, 560.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_active(true)
            .with_visible(!game_hiding)
            .with_resizable(false);
        let mut newly_placed = false;
        if !self.sync_win.placed {
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                builder = builder.with_position([
                    ((m.x - 720.0) * 0.5).max(0.0),
                    ((m.y - 560.0) * 0.5).max(0.0),
                ]);
            }
            self.sync_win.placed = true;
            newly_placed = true;
        }

        let mut save = false;
        let mut cancel = false;
        let total = self.sync_win.lines.len();

        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("sync-window"),
            builder,
            |ui, _class| {
                ui.ctx().set_visuals(egui::Visuals::dark());
                if newly_placed && !game_hiding {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                // Input viewport ini, bukan root: jendela sync punya fokus sendiri.
                let keys = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::Space),
                        i.key_pressed(egui::Key::Backspace),
                        i.key_pressed(egui::Key::Enter),
                        i.key_pressed(egui::Key::Escape),
                    )
                });
                if keys.1 && self.sync_win.next > 0 {
                    self.sync_win.next -= 1;
                    self.sync_win.stamps[self.sync_win.next] = None;
                }
                if keys.0 && self.sync_win.next < total {
                    self.sync_win.stamps[self.sync_win.next] = Some(self.position());
                    self.sync_win.next += 1;
                }
                if keys.2 && self.sync_win.stamps.iter().any(Option::is_some) {
                    save = true;
                }
                if keys.3 {
                    cancel = true;
                }

                let rect = ui.max_rect();
                let painter = ui.painter();
                painter.rect_filled(rect, 16.0, PANEL_BG);
                painter.rect_stroke(
                    rect,
                    16.0,
                    egui::Stroke::new(1.0, PANEL_LINE),
                    egui::StrokeKind::Inside,
                );

                // Header
                let head = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 72.0));
                let drag = ui.interact(
                    head,
                    ui.scope_id().with("sync-head"),
                    egui::Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                painter.text(
                    head.left_top() + egui::vec2(16.0, 18.0),
                    Align2::LEFT_CENTER,
                    "Sinkronkan Lirik",
                    FontId::new(15.0, egui::FontFamily::Name(BOLD.into())),
                    FG,
                );
                painter.text(
                    head.left_top() + egui::vec2(16.0, 42.0),
                    Align2::LEFT_CENTER,
                    clip_text(ui, &self.sync_win.title, 12.0, false, rect.width() - 140.0),
                    FontId::proportional(12.0),
                    DIM,
                );
                let close_rect = egui::Rect::from_min_size(
                    egui::pos2(head.right() - 48.0, head.top() + 14.0),
                    egui::vec2(36.0, 36.0),
                );
                let cresp = ui.interact(
                    close_rect,
                    ui.scope_id().with("sync-close"),
                    egui::Sense::click(),
                );
                if cresp.hovered() {
                    ui.painter().rect_filled(close_rect, 8.0, MENU_HOVER);
                }
                paint_icon(ui.painter(), close_rect, Icon::Close, NEXT_FG);
                if cresp.clicked() {
                    cancel = true;
                }
                painter.hline(
                    head.x_range(),
                    head.bottom() - 0.5,
                    egui::Stroke::new(1.0, PANEL_LINE),
                );

                // Status bar + hint
                let status = format!(
                    "{} dari {} baris Â· posisi {:02}:{:02}.{:02}",
                    self.sync_win.stamps.iter().filter(|s| s.is_some()).count(),
                    total,
                    self.position().as_secs() / 60,
                    self.position().as_secs() % 60,
                    self.position().subsec_millis() / 10
                );
                painter.text(
                    egui::pos2(rect.left() + 16.0, head.bottom() + 22.0),
                    Align2::LEFT_CENTER,
                    status,
                    FontId::proportional(12.0),
                    DIM,
                );
                painter.text(
                    egui::pos2(rect.right() - 16.0, head.bottom() + 22.0),
                    Align2::RIGHT_CENTER,
                    "Spasi stempel Â· Backspace undo Â· Enter simpan Â· Esc batal",
                    FontId::proportional(12.0),
                    DIM,
                );

                let foot = egui::Rect::from_min_size(
                    egui::pos2(rect.left(), rect.bottom() - 64.0),
                    egui::vec2(rect.width(), 64.0),
                );
                painter.hline(
                    foot.x_range(),
                    foot.top() + 0.5,
                    egui::Stroke::new(1.0, PANEL_LINE),
                );
                let list = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 12.0, head.bottom() + 40.0),
                    egui::pos2(rect.right() - 12.0, foot.top() - 4.0),
                );
                let mut pick: Option<usize> = None;
                ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("sync-list")
                        .show(ui, |ui| {
                            for i in 0..total {
                                let stamp = self.sync_win.stamps[i];
                                let is_next = i == self.sync_win.next;
                                let (row, resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 32.0),
                                    egui::Sense::click(),
                                );
                                if is_next {
                                    ui.painter().rect_filled(row, 8.0, MINT_14);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(row, 8.0, ROW_HOVER);
                                }
                                let color = if stamp.is_some() {
                                    FG
                                } else if is_next {
                                    MINT
                                } else {
                                    DIM
                                };
                                let time = stamp
                                    .map(|d| {
                                        format!(
                                            "{:02}:{:02}.{:02}",
                                            d.as_secs() / 60,
                                            d.as_secs() % 60,
                                            d.subsec_millis() / 10
                                        )
                                    })
                                    .unwrap_or_else(|| "  --:--.--".into());
                                ui.painter().text(
                                    egui::pos2(row.left() + 12.0, row.center().y),
                                    Align2::LEFT_CENTER,
                                    time,
                                    FontId::proportional(12.0),
                                    if stamp.is_some() { MINT } else { DIM },
                                );
                                ui.painter().text(
                                    egui::pos2(row.left() + 92.0, row.center().y),
                                    Align2::LEFT_CENTER,
                                    clip_text(ui, &self.sync_win.lines[i], 13.5, is_next, row.width() - 110.0),
                                    FontId::new(
                                        13.5,
                                        egui::FontFamily::Name(if is_next { BOLD } else { SEMI }.into()),
                                    ),
                                    color,
                                );
                                if is_next {
                                    resp.scroll_to_me(Some(egui::Align::Center));
                                }
                                if resp.clicked() {
                                    pick = Some(i);
                                }
                            }
                        });
                });
                if let Some(i) = pick {
                    self.sync_win.next = i;
                }

                let batal = egui::Rect::from_min_size(
                    egui::pos2(foot.right() - 16.0 - 88.0, foot.center().y - 20.0),
                    egui::vec2(88.0, 40.0),
                );
                let simpan = egui::Rect::from_min_size(
                    egui::pos2(batal.left() - 10.0 - 150.0, foot.center().y - 20.0),
                    egui::vec2(150.0, 40.0),
                );
                let can_save = self.sync_win.stamps.iter().any(Option::is_some);
                if pill(ui, "sync-batal", batal, "Batal", MENU_HOVER, FG, true) {
                    cancel = true;
                }
                if pill(ui, "sync-simpan", simpan, "Simpan lirik", MINT, ON_MINT, can_save) {
                    save = true;
                }
                let undo = egui::Rect::from_min_size(
                    egui::pos2(simpan.left() - 10.0 - 88.0, foot.center().y - 20.0),
                    egui::vec2(88.0, 40.0),
                );
                if pill(ui, "sync-undo", undo, "Undo", MENU_HOVER, FG, self.sync_win.next > 0) {
                    self.sync_win.next -= 1;
                    self.sync_win.stamps[self.sync_win.next] = None;
                }
                if ui.input(|i| i.viewport().close_requested()) {
                    cancel = true;
                }
            },
        );

        if save {
            self.save_sync();
        } else if cancel {
            self.sync_win.open = false;
            self.sync_win.placed = false;
        }
        // Posisi berjalan terus: minta repaint supaya angka jam ikut bergerak.
        ctx.request_repaint_after(Duration::from_millis(80));
    }

    /// Buka editor lirik untuk lagu aktif; draft tersimpan diprioritaskan.
    fn open_editor(&mut self) {
        let track = self.current.clone();
        let seed = track
            .as_ref()
            .and_then(lyrics::load_draft)
            .unwrap_or_else(|| match &**self.lyrics.load() {
                Lookup::Found(l) => lyrics_to_lrc(l),
                _ => String::new(),
            });
        let title = track
            .as_ref()
            .map(track_label)
            .unwrap_or_else(|| "Tanpa lagu aktif".into());
        self.editor = EditorWin {
            open: true,
            text: seed.clone(),
            baseline: seed,
            track,
            title,
            placed: false,
            dirty: false,
            draft_at: None,
            close_armed_at: None,
            error: None,
            offer_sync: false,
            focus: true,
        };
    }

    fn save_editor(&mut self, ctx: &egui::Context) {
        let text = self.editor.text.trim().to_string();
        if text.is_empty() {
            self.editor.error = Some("Lirik masih kosong.".into());
            return;
        }
        let Some(key) = self.editor.track.clone() else {
            self.editor.error = Some("Tidak ada lagu aktif.".into());
            return;
        };
        match lyrics::parse_checked(&text) {
            Some(mut parsed) => {
                parsed.source = "Editor manual".into();
                lyrics::save_manual(&key, &text, "Editor manual");
                if self
                    .current
                    .as_ref()
                    .is_some_and(|k| Self::offset_key(k) == Self::offset_key(&key))
                {
                    self.lyrics.store(Arc::new(Lookup::Found(parsed)));
                    self.manual = true;
                }
                lyrics::clear_draft(&key);
                self.editor.open = false;
                self.editor.placed = false;
                self.editor.dirty = false;
                self.editor.error = None;
                self.editor.offer_sync = false;
                self.toast = Some(("lirik manual disimpan".into(), Instant::now(), 1.8));
                ctx.request_repaint();
            }
            None => {
                if editor_plain_lines(&text).is_empty() {
                    self.editor.error = Some("Teks tidak berisi baris yang bisa dipakai.".into());
                    self.editor.offer_sync = false;
                } else {
                    self.editor.error = Some("Teks belum punya timestamp LRC.".into());
                    self.editor.offer_sync = true;
                }
            }
        }
    }

    fn send_editor_to_sync(&mut self) {
        let plain = editor_plain_lines(&self.editor.text).join("\n");
        if plain.is_empty() {
            return;
        }
        if let Some(k) = &self.editor.track {
            lyrics::clear_draft(k);
        }
        self.editor.open = false;
        self.editor.placed = false;
        self.editor.dirty = false;
        self.editor.offer_sync = false;
        self.editor.error = None;
        self.open_sync(&plain);
    }

    fn close_editor_cancel(&mut self) {
        if let Some(k) = &self.editor.track {
            lyrics::clear_draft(k);
        }
        self.editor.open = false;
        self.editor.placed = false;
        self.editor.dirty = false;
        self.editor.offer_sync = false;
        self.editor.error = None;
        self.editor.close_armed_at = None;
    }

    /// Hapus lirik manual lagu ini lalu kembali ke hasil otomatis.
    fn remove_manual_lyrics(&mut self, ctx: &egui::Context) {
        let key = self.editor.track.clone().or_else(|| self.current.clone());
        if let Some(k) = &self.editor.track {
            lyrics::clear_draft(k);
        }
        self.editor.open = false;
        self.editor.placed = false;
        self.editor.dirty = false;
        self.editor.offer_sync = false;
        self.editor.error = None;
        if let Some(key) = key {
            lyrics::clear_manual(&key);
            self.manual = false;
            self.toast = Some(("lirik manual dihapus".into(), Instant::now(), 1.8));
            self.retry_lookup(ctx);
        }
    }

    /// Hapus lirik manual lagu aktif lalu kembali ke hasil otomatis.
    fn restore_auto_lyrics(&mut self, ctx: &egui::Context) {
        let Some(key) = self.current.clone() else {
            return;
        };
        lyrics::clear_manual(&key);
        self.manual = false;
        self.toast = Some(("kembali ke lirik otomatis".into(), Instant::now(), 1.8));
        self.retry_lookup(ctx);
    }

    /// Jendela "Edit Lirik": sunting LRC/teks lalu simpan sebagai lirik manual.
    fn editor_window(&mut self, ctx: &egui::Context) {
        if !self.editor.open {
            return;
        }
        let game_hiding = self.cfg.game_mode && self.game_detected;
        let mut builder = egui::ViewportBuilder::default()
            .with_title("Edit Lirik")
            .with_inner_size([760.0, 620.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_active(true)
            .with_visible(!game_hiding)
            .with_resizable(false);
        if !self.editor.placed {
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                builder = builder.with_position([
                    ((m.x - 760.0) * 0.5).max(0.0),
                    ((m.y - 620.0) * 0.5).max(0.0),
                ]);
            }
            self.editor.placed = true;
        }

        let mut save = false;
        let mut cancel = false;
        let mut remove_manual = false;
        let mut send_sync = false;

        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("editor-window"),
            builder,
            |ui, _class| {
                ui.ctx().set_visuals(egui::Visuals::dark());
                let save_key =
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter));
                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let close_requested = ui.input(|i| i.viewport().close_requested());
                if save_key {
                    save = true;
                }

                let rect = ui.max_rect();
                let painter = ui.painter();
                painter.rect_filled(rect, 16.0, PANEL_BG);
                painter.rect_stroke(
                    rect,
                    16.0,
                    egui::Stroke::new(1.0, PANEL_LINE),
                    egui::StrokeKind::Inside,
                );

                // Header
                let head = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 72.0));
                let drag = ui.interact(
                    head,
                    ui.scope_id().with("ed-head"),
                    egui::Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                painter.text(
                    head.left_top() + egui::vec2(16.0, 18.0),
                    Align2::LEFT_CENTER,
                    "Edit Lirik",
                    FontId::new(15.0, egui::FontFamily::Name(BOLD.into())),
                    FG,
                );
                painter.text(
                    head.left_top() + egui::vec2(16.0, 42.0),
                    Align2::LEFT_CENTER,
                    clip_text(ui, &self.editor.title, 12.0, false, rect.width() - 140.0),
                    FontId::proportional(12.0),
                    DIM,
                );
                let close_rect = egui::Rect::from_min_size(
                    egui::pos2(head.right() - 48.0, head.top() + 14.0),
                    egui::vec2(36.0, 36.0),
                );
                let cresp = ui.interact(
                    close_rect,
                    ui.scope_id().with("ed-close"),
                    egui::Sense::click(),
                );
                if cresp.hovered() {
                    ui.painter().rect_filled(close_rect, 8.0, MENU_HOVER);
                }
                paint_icon(ui.painter(), close_rect, Icon::Close, NEXT_FG);
                let mut close_req = esc || close_requested || cresp.clicked();
                painter.hline(
                    head.x_range(),
                    head.bottom() - 0.5,
                    egui::Stroke::new(1.0, PANEL_LINE),
                );

                // Status bar
                let manual_hint = if self
                    .editor
                    .track
                    .as_ref()
                    .is_some_and(lyrics::manual_exists)
                {
                    "lirik manual tersimpan"
                } else {
                    "belum ada lirik manual"
                };
                painter.text(
                    egui::pos2(rect.left() + 16.0, head.bottom() + 22.0),
                    Align2::LEFT_CENTER,
                    manual_hint,
                    FontId::proportional(12.0),
                    DIM,
                );
                painter.text(
                    egui::pos2(rect.right() - 16.0, head.bottom() + 22.0),
                    Align2::RIGHT_CENTER,
                    "Ctrl+Enter simpan Â· Esc tutup Â· draft otomatis",
                    FontId::proportional(12.0),
                    DIM,
                );

                let foot = egui::Rect::from_min_size(
                    egui::pos2(rect.left(), rect.bottom() - 64.0),
                    egui::vec2(rect.width(), 64.0),
                );
                painter.hline(
                    foot.x_range(),
                    foot.top() + 0.5,
                    egui::Stroke::new(1.0, PANEL_LINE),
                );

                // Kotak teks
                let text_rect = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 12.0, head.bottom() + 40.0),
                    egui::pos2(rect.right() - 12.0, foot.top() - 30.0),
                );
                ui.painter().rect_filled(text_rect, 10.0, INPUT_BG);
                ui.painter().rect_stroke(
                    text_rect,
                    10.0,
                    egui::Stroke::new(1.0, INPUT_LINE),
                    egui::StrokeKind::Inside,
                );
                let mut changed = false;
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(text_rect.shrink(6.0)),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("editor-scroll")
                            .show(ui, |ui| {
                                let resp = ui.add(
                                    egui::TextEdit::multiline(&mut self.editor.text)
                                        .id(egui::Id::unique("editor-text"))
                                        .frame(egui::Frame::NONE)
                                        .font(FontId::monospace(13.5))
                                        .text_color(FG)
                                        .hint_text(
                                            egui::RichText::new(
                                                "Tempel lirik LRC ([mm:ss.xx] baris) atau teks biasaâ€¦",
                                            )
                                            .size(13.5)
                                            .color(DIM),
                                        )
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(4)
                                        .margin(egui::Margin::same(6))
                                        .lock_focus(true),
                                );
                                changed = resp.changed();
                            });
                    },
                );
                if self.editor.focus {
                    self.editor.focus = false;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    ui.memory_mut(|m| m.request_focus(egui::Id::unique("editor-text")));
                }
                if changed {
                    let dirty = self.editor.text != self.editor.baseline;
                    self.editor.dirty = dirty;
                    self.editor.close_armed_at = None;
                    self.editor.error = None;
                    self.editor.offer_sync = false;
                    if dirty {
                        self.editor.draft_at = Some(Instant::now());
                    } else {
                        self.editor.draft_at = None;
                        if let Some(k) = &self.editor.track {
                            lyrics::clear_draft(k);
                        }
                    }
                }
                // Draft otomatis setelah jeda 800 ms.
                if self.editor.dirty {
                    if let (Some(k), Some(t)) =
                        (self.editor.track.clone(), self.editor.draft_at)
                        && t.elapsed() >= Duration::from_millis(800)
                    {
                        lyrics::save_draft(&k, &self.editor.text);
                        self.editor.draft_at = None;
                    }
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                }

                // Pesan di atas footer.
                let (msg, msg_color) = if let Some(err) = &self.editor.error {
                    (err.clone(), DANGER)
                } else if self.editor.offer_sync {
                    (
                        "Teks biasa: kirim ke Tap Sinkron untuk memberi stempel.".into(),
                        DIM,
                    )
                } else {
                    (String::new(), DIM)
                };
                if !msg.is_empty() {
                    ui.painter().text(
                        egui::pos2(rect.left() + 16.0, foot.top() - 15.0),
                        Align2::LEFT_CENTER,
                        clip_text(ui, &msg, 12.0, false, rect.width() - 32.0),
                        FontId::proportional(12.0),
                        msg_color,
                    );
                }

                // Footer
                let has_track = self.editor.track.is_some();
                let has_manual = self
                    .editor
                    .track
                    .as_ref()
                    .is_some_and(lyrics::manual_exists);
                let batal = egui::Rect::from_min_size(
                    egui::pos2(foot.right() - 16.0 - 88.0, foot.center().y - 20.0),
                    egui::vec2(88.0, 40.0),
                );
                let simpan = egui::Rect::from_min_size(
                    egui::pos2(batal.left() - 10.0 - 150.0, foot.center().y - 20.0),
                    egui::vec2(150.0, 40.0),
                );
                if pill(ui, "ed-batal", batal, "Batal", MENU_HOVER, FG, true) {
                    close_req = true;
                }
                if pill(ui, "ed-simpan", simpan, "Simpan", MINT, ON_MINT, has_track) {
                    save = true;
                }
                let mut left = foot.left() + 16.0;
                if self.editor.offer_sync {
                    let r = egui::Rect::from_min_size(
                        egui::pos2(left, foot.center().y - 20.0),
                        egui::vec2(176.0, 40.0),
                    );
                    if pill(ui, "ed-sync", r, "Kirim ke Tap Sinkron", MENU_HOVER, FG, true) {
                        send_sync = true;
                    }
                    left = r.right() + 10.0;
                }
                if has_manual {
                    let r = egui::Rect::from_min_size(
                        egui::pos2(left, foot.center().y - 20.0),
                        egui::vec2(124.0, 40.0),
                    );
                    if pill(ui, "ed-hapus", r, "Hapus manual", MENU_HOVER, DANGER, true) {
                        remove_manual = true;
                    }
                }

                if close_req {
                    if self.editor.dirty {
                        let armed = self
                            .editor
                            .close_armed_at
                            .is_some_and(|t| t.elapsed() <= Duration::from_secs(3));
                        if armed {
                            cancel = true;
                        } else {
                            self.editor.close_armed_at = Some(Instant::now());
                            self.editor.error = Some(
                                "Ada perubahan belum disimpan. Tekan Esc atau âœ• lagi untuk menutup."
                                    .into(),
                            );
                            if close_requested {
                                ui.ctx()
                                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                            }
                        }
                    } else {
                        cancel = true;
                    }
                }
            },
        );

        if save {
            self.save_editor(ctx);
        } else if send_sync {
            self.send_editor_to_sync();
        } else if remove_manual {
            self.remove_manual_lyrics(ctx);
        } else if cancel {
            self.close_editor_cancel();
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    /// Jendela "Cari Lagu" (viewport kedua, 880x608 pt).
    fn search_window(&mut self, ctx: &egui::Context) {
        if !self.search_win.open {
            return;
        }
        let game_hiding = self.cfg.game_mode && self.game_detected;
        let mut close = false;
        let mut do_search = false;
        let mut apply = false;
        let mut revert_auto = false;
        let mut want_preview = None;

        let mut builder = egui::ViewportBuilder::default()
            .with_title("Cari Lagu")
            .with_inner_size([880.0, 608.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_active(true)
            .with_visible(!game_hiding)
            .with_resizable(false);
        let mut newly_placed = false;
        if !self.search_win.placed {
            // Jendela ini lebih besar dari overlay, jadi taruh di tengah monitor.
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                builder = builder.with_position([
                    ((m.x - 880.0) * 0.5).max(0.0),
                    ((m.y - 608.0) * 0.5).max(0.0),
                ]);
            }
            self.search_win.placed = true;
            newly_placed = true;
        }

        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("search-window"),
            builder,
            |ui, _class| {
                ui.ctx().set_visuals(egui::Visuals::dark());
                if newly_placed && !game_hiding {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                let rect = ui.max_rect();
                let w = rect.width();
                let painter = ui.painter();
                painter.rect_filled(rect, 16.0, PANEL_BG);
                painter.rect_stroke(
                    rect,
                    16.0,
                    egui::Stroke::new(1.0, PANEL_LINE),
                    egui::StrokeKind::Inside,
                );

                // --- header 48 ---
                let head =
                    egui::Rect::from_min_size(rect.min, egui::vec2(w, 48.0));
                let drag = ui.interact(
                    head,
                    ui.scope_id().with("sw-head"),
                    egui::Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                painter.text(
                    head.left_center() + egui::vec2(16.0, 0.0),
                    Align2::LEFT_CENTER,
                    "Cari Lagu",
                    FontId::new(13.0, egui::FontFamily::Name(SEMI.into())),
                    FG,
                );
                let close_rect = egui::Rect::from_min_size(
                    egui::pos2(head.right() - 48.0, head.top() + 4.0),
                    egui::vec2(40.0, 40.0),
                );
                let cresp = ui.interact(
                    close_rect,
                    ui.scope_id().with("sw-close"),
                    egui::Sense::click(),
                );
                if cresp.hovered() {
                    ui.painter().rect_filled(close_rect, 8.0, MENU_HOVER);
                }
                paint_icon(ui.painter(), close_rect, Icon::Close, NEXT_FG);
                if cresp.clicked() {
                    close = true;
                }
                painter.hline(
                    head.x_range(),
                    head.bottom() - 0.5,
                    egui::Stroke::new(1.0, PANEL_LINE),
                );

                // --- baris pencarian 112: dua kolom sama lebar + tombol ---
                let srow = egui::Rect::from_min_size(
                    egui::pos2(rect.left(), head.bottom()),
                    egui::vec2(w, 112.0),
                );
                let inner = srow.shrink2(egui::vec2(16.0, 12.0));
                let btn_w = 84.0;
                let field_w = inner.width() - btn_w - 10.0;
                let title_rect = egui::Rect::from_min_size(inner.min, egui::vec2(field_w, 40.0));
                let artist_rect = egui::Rect::from_min_size(
                    egui::pos2(inner.left(), title_rect.bottom() + 8.0),
                    egui::vec2(field_w, 40.0),
                );
                let focus_field = self.search_win.focus;
                self.search_win.focus = false;
                let edit_title = search_field(
                    ui,
                    "sw-lagu",
                    title_rect,
                    &mut self.search_win.title,
                    "Nama lagu",
                    focus_field,
                );
                let edit_artist = search_field(
                    ui,
                    "sw-artis",
                    artist_rect,
                    &mut self.search_win.artist,
                    "Nama artis",
                    false,
                );
                // Saat kotak teks tidak fokus, panah/Enter mengendalikan daftar.
                let typing = edit_title.has_focus() || edit_artist.has_focus();
                // Enter menyerahkan fokus TextEdit, jadi `has_focus()` sudah
                // false di frame yang sama. Pakai `lost_focus()`.
                let enter = (edit_title.has_focus() || edit_title.lost_focus())
                    || (edit_artist.has_focus() || edit_artist.lost_focus());
                if enter && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    do_search = true;
                }
                let btn_rect = egui::Rect::from_min_size(
                    egui::pos2(title_rect.right() + 10.0, title_rect.top()),
                    egui::vec2(btn_w, 40.0),
                );
                if self.search_win.busy {
                    // Saat mencari, tombol Cari menjadi Stop: batalkan pencarian.
                    if pill(ui, "sw-stop", btn_rect, "Stop", MENU_HOVER, FG, true) {
                        self.search_cancel.store(true, Ordering::Relaxed);
                    }
                } else if pill(ui, "sw-cari", btn_rect, "Cari", MINT, ON_MINT, true) {
                    do_search = true;
                }

                // --- chip filter 44 ---
                let crow = egui::Rect::from_min_size(
                    egui::pos2(rect.left(), srow.bottom()),
                    egui::vec2(w, 44.0),
                );
                let mut cx = crow.left() + 16.0;
                for (label, filter) in [
                    ("Semua", LyricFilter::All),
                    ("Tersinkron", LyricFilter::Synced),
                    ("Teks biasa", LyricFilter::Plain),
                ] {
                    let cw = text_w(ui, label, 12.5, false) + 28.0;
                    let cr = egui::Rect::from_min_size(
                        egui::pos2(cx, crow.center().y - 16.0),
                        egui::vec2(cw, 32.0),
                    );
                    if chip(ui, cr, label, self.search_win.filter == filter) {
                        self.search_win.filter = filter;
                    }
                    cx += cw + 8.0;
                }
                let count = self.search_win.results.len();
                let status = if self.search_win.busy {
                    match &self.search_win.progress {
                        Some((label, step, total, start)) => {
                            format!("Mencariâ€¦ {label} Â· {step}/{total} Â· {:.0}s", start.elapsed().as_secs_f32())
                        }
                        None => "Mencariâ€¦".to_string(),
                    }
                } else if self.search_win.failed {
                    "Gagal menghubungi sumber lirik".to_string()
                } else {
                    format!("{count} hasil · LRCLIB + AMLL + NetEase + QQ Music + LRCMux + YouTube Music + KuGou")
                };
                ui.painter().text(
                    egui::pos2(crow.right() - 16.0, crow.center().y),
                    Align2::RIGHT_CENTER,
                    status,
                    FontId::proportional(12.0),
                    DIM,
                );

                // --- daftar hasil + pratinjau ---
                let foot = egui::Rect::from_min_size(
                    egui::pos2(rect.left(), rect.bottom() - 64.0),
                    egui::vec2(w, 64.0),
                );
                let mid = egui::Rect::from_min_max(
                    egui::pos2(rect.left(), crow.bottom()),
                    egui::pos2(rect.right(), foot.top()),
                );
                let diver_x = mid.left() + 460.0;
                ui.painter().vline(
                    diver_x,
                    mid.y_range(),
                    egui::Stroke::new(1.0, PANEL_LINE),
                );

                let visible: Vec<usize> = self
                    .search_win
                    .results
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| matches_filter(&r.rec, self.search_win.filter))
                    .map(|(i, _)| i)
                    .collect();

                // Pilihan harus selalu terlihat pada filter aktif.
                if let Some(sel) = self.search_win.selected {
                    if !visible.contains(&sel) {
                        self.search_win.selected = visible.first().copied();
                        self.search_win.pending_apply = None;
                    }
                }

                // Navigasi keyboard daftar hasil saat kotak teks tidak fokus.
                let mut scroll_to = None;
                if !typing && !visible.is_empty() {
                    let down = ui.input(|i| i.key_pressed(egui::Key::ArrowDown));
                    let up = ui.input(|i| i.key_pressed(egui::Key::ArrowUp));
                    if down || up {
                        let cur = self
                            .search_win
                            .selected
                            .and_then(|s| visible.iter().position(|&v| v == s));
                        let next = match (cur, down) {
                            (Some(p), true) => (p + 1) % visible.len(),
                            (Some(p), false) => (p + visible.len() - 1) % visible.len(),
                            (None, _) => 0,
                        };
                        self.search_win.selected = Some(visible[next]);
                        self.search_win.pending_apply = None;
                        // Daftar ikut menggulir supaya pilihan tetap terlihat.
                        scroll_to = Some(visible[next]);
                    }
                    let can_apply = hit_can_apply(&self.search_win, self.search_win.selected);
                    if !do_search && can_apply && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        apply = true;
                    }
                }

                let list = egui::Rect::from_min_max(
                    egui::pos2(mid.left() + 16.0, mid.top() + 2.0),
                    egui::pos2(diver_x - 8.0, mid.bottom()),
                );
                let mut picked = None;
                ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 2.0);
                    if visible.is_empty() {
                        let msg = if self.search_win.busy {
                            "Mencari di LRCLIB, AMLL, NetEase, QQ Music, YouTube Music, KuGou…"
                        } else if self.search_win.failed {
                            "Tidak bisa menghubungi sumber lirik. Coba lagi."
                        } else if self.search_win.results.is_empty() {
                            "Ketik judul atau artis lalu tekan Cari."
                        } else {
                            "Tidak ada hasil untuk filter ini."
                        };
                        ui.add_space(24.0);
                        ui.label(egui::RichText::new(msg).size(13.0).color(DIM));
                        return;
                    }
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for &i in &visible {
                            let selected = self.search_win.selected == Some(i);
                            let resp = search_row(ui, &self.search_win.results[i], selected);
                            if scroll_to == Some(i) {
                                resp.scroll_to_me(Some(egui::Align::Center));
                            }
                            if resp.clicked() {
                                picked = Some(i);
                            }
                        }
                    });
                });
                if let Some(i) = picked {
                    if self.search_win.selected != Some(i) {
                        self.search_win.pending_apply = None;
                    }
                    self.search_win.selected = Some(i);
                }
                if let Some(i) = self.search_win.selected {
                    if let Some(hit) = self.search_win.results.get(i) {
                        if remote_needs_preview(&hit.rec)
                            && !self.search_win.previews.contains_key(&i)
                        {
                            want_preview = Some(i);
                        }
                    }
                }

                // pratinjau lirik
                let prev = egui::Rect::from_min_max(
                    egui::pos2(diver_x + 20.0, mid.top() + 4.0),
                    egui::pos2(mid.right() - 20.0, mid.bottom()),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(prev), |ui| {
                    ui.label(egui::RichText::new("Pratinjau lirik").size(12.0).color(DIM));
                    ui.add_space(8.0);
                    let selected = self.search_win.selected;
                    let hit = selected.and_then(|i| self.search_win.results.get(i));
                    let mut notice = None;
                    let lines: Vec<(String, String)> = match hit {
                        None => Vec::new(),
                        Some(h) if remote_needs_preview(&h.rec) => {
                            match selected.and_then(|i| self.search_win.previews.get(&i)) {
                                Some(PreviewState::Ready { lines, .. }) => lines.clone(),
                                Some(PreviewState::Unavailable) => {
                                    notice = Some(format!(
                                        "Lirik {} kosong atau tidak tersedia untuk lagu ini. Coba hasil lain.",
                                        h.source
                                    ));
                                    Vec::new()
                                }
                                _ => {
                                    notice = Some(format!("Mengambil lirik {}â€¦", h.source));
                                    Vec::new()
                                }
                            }
                        }
                        Some(h) => h.rec.preview(),
                    };

                    egui::ScrollArea::vertical()
                        .id_salt("sw-preview")
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0.0, 7.0);
                            if let Some(msg) = notice {
                                ui.label(egui::RichText::new(msg).size(13.0).color(DIM));
                            } else if lines.is_empty() {
                                ui.label(
                                    egui::RichText::new("Pilih hasil untuk melihat liriknya.")
                                        .size(13.0)
                                        .color(DIM),
                                );
                            } else {
                                for (t, text) in lines {
                                    ui.horizontal(|ui| {
                                        let (tr, _) = ui.allocate_exact_size(
                                            egui::vec2(64.0, 18.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().text(
                                            tr.left_center(),
                                            Align2::LEFT_CENTER,
                                            t,
                                            FontId::proportional(13.0),
                                            DIM,
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(text).size(13.0).color(FG),
                                            )
                                            .wrap(),
                                        );
                                    });
                                }
                            }
                        });
                });

                // --- footer 64 ---
                ui.painter().hline(
                    foot.x_range(),
                    foot.top() + 0.5,
                    egui::Stroke::new(1.0, PANEL_LINE),
                );
                let detected = self
                    .current
                    .as_ref()
                    .map(|k| format!("Terdeteksi dari SMTC: {} â€” {}", k.title, k.artist))
                    .unwrap_or_else(|| "Belum ada lagu terdeteksi".to_string());
                let plain_only = selected_plain_only(&self.search_win);
                let can_apply = hit_can_apply(&self.search_win, self.search_win.selected);
                let batal = egui::Rect::from_min_size(
                    egui::pos2(foot.right() - 16.0 - 150.0 - 8.0 - 88.0, foot.center().y - 20.0),
                    egui::vec2(88.0, 40.0),
                );
                let pakai = egui::Rect::from_min_size(
                    egui::pos2(foot.right() - 16.0 - 150.0, foot.center().y - 20.0),
                    egui::vec2(150.0, 40.0),
                );
                let has_manual = self
                    .current
                    .as_ref()
                    .is_some_and(lyrics::manual_exists);
                let auto_btn = has_manual.then(|| {
                    egui::Rect::from_min_size(
                        egui::pos2(batal.left() - 10.0 - 172.0, foot.center().y - 20.0),
                        egui::vec2(172.0, 40.0),
                    )
                });
                let left_limit = auto_btn.map_or(batal.left(), |r| r.left());
                let left_w = (left_limit - foot.left() - 32.0).max(60.0);
                ui.painter().text(
                    egui::pos2(foot.left() + 16.0, foot.center().y),
                    Align2::LEFT_CENTER,
                    clip_text(ui, &detected, 12.0, false, left_w),
                    FontId::proportional(12.0),
                    DIM,
                );
                if let Some(r) = auto_btn {
                    if pill(ui, "sw-auto", r, "Kembali ke otomatis", MENU_HOVER, FG, true) {
                        revert_auto = true;
                    }
                }
                if pill(ui, "sw-batal", batal, "Batal", MENU_HOVER, FG, true) {
                    close = true;
                }
                let pending = self.search_win.pending_apply.is_some()
                    && self.search_win.pending_apply == self.search_win.selected;
                let apply_label = if pending {
                    "Mengambil lirikâ€¦"
                } else if plain_only {
                    "Sinkronkan"
                } else {
                    "Pakai lirik ini"
                };
                if pill(ui, "sw-pakai", pakai, apply_label, MINT, ON_MINT, can_apply) {
                    apply = true;
                }

                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
                if ui.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
            },
        );

        if let Some(i) = want_preview {
            self.request_preview(i);
        }
        if do_search {
            self.start_search();
        }
        if apply {
            self.apply_search_pick(ctx);
        }
        if revert_auto {
            self.restore_auto_lyrics(ctx);
        }
        if close || revert_auto {
            self.search_win.open = false;
            self.search_win.results.clear();
            self.search_win.placed = false;
            self.search_win.pending_apply = None;
        }
    }

    /// Tombol 34x34 ala mockup: ikon digambar manual karena font yang dimuat
    /// tidak punya glyph panah/titik yang bisa diandalkan.
    fn chrome_button(
        ui: &mut egui::Ui,
        icon: Icon,
        bg: Option<Color32>,
        fg: Color32,
        tip: &str,
    ) -> (bool, egui::Rect) {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::click());
        let fill = bg.or(resp.hovered().then_some(MENU_HOVER));
        if let Some(fill) = fill {
            ui.painter().rect_filled(rect, 8.0, fill);
        }
        paint_icon(ui.painter(), rect, icon, fg);
        (resp.on_hover_text(tip).clicked(), rect)
    }

    /// Geser window sendiri, bukan lewat `ViewportCommand::StartDrag`: move loop
    /// bawaan Windows menahan window di y=0, padahal overlay harus bisa naik
    /// melewati tepi atas layar.
    fn drag_window(&mut self, ctx: &egui::Context, resp: &egui::Response) {
        if !ctx.input(|i| i.pointer.primary_down())
            || ctx.input(|i| i.viewport().maximized.unwrap_or(false))
        {
            self.drag_anchor = None;
            return;
        }
        if resp.drag_started() {
            self.drag_anchor = hit::cursor_pos().zip(ctx.input(|i| i.viewport().outer_rect)).map(
                |((cx, cy), rect)| {
                    let ppp = ctx.pixels_per_point();
                    egui::vec2(cx / ppp - rect.min.x, cy / ppp - rect.min.y)
                },
            );
        }
        if resp.dragged() {
            if let (Some(anchor), Some((cx, cy))) = (self.drag_anchor, hit::cursor_pos()) {
                let ppp = ctx.pixels_per_point();
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                    cx / ppp - anchor.x,
                    cy / ppp - anchor.y,
                )));
            }
        }
        if resp.drag_stopped() {
            self.drag_anchor = None;
        }
    }

    fn header_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: egui::Rect) {
        // Mockup rev2: satu baris 56 px â€” ikon, judul Â· artis, status, lalu
        // pin / cari / menu / sembunyikan ke kanan. Tanpa transport, tanpa
        // tutup (keluar ada di menu floating).
        let painter = ui.painter().clone();
        let border = egui::Color32::from_rgb(0x26, 0x29, 0x33);
        // Header transparan mengikuti latar panel utama; hanya garis bawah.
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - 1.0),
                egui::pos2(rect.right(), rect.bottom()),
            ),
            0.0,
            border,
        );

        let left = rect.left() + 16.0;
        let right = rect.right() - 8.0;
        let cy = rect.center().y;
        let icon_sz = 18.0;

        // Ikon not musik (mint).
        let icon_r = egui::Rect::from_center_size(
            egui::pos2(left + icon_sz * 0.5, cy),
            egui::vec2(icon_sz, icon_sz),
        );
        paint_icon(&painter, icon_r, Icon::MusicNote, MINT);

        // Tombol kanan: pin, cari, menu, minimize, maximize, close (36 x 36,
        // radius 10, gap 4), diposisi dari kanan ke kiri.
        let btn_sz = 36.0;
        let btn_block = 6.0 * btn_sz + 5.0 * 4.0;
        let btn_start = right - btn_block;
        let mut bx = btn_start;
        let pinned = self.cfg.topmost;

        let pin_rect =
            egui::Rect::from_min_size(egui::pos2(bx, cy - btn_sz * 0.5), egui::vec2(btn_sz, btn_sz));
        let pin_resp = ui.interact(
            pin_rect,
            ui.scope_id().with("header-pin"),
            egui::Sense::click(),
        );
        let pin_bg = if pinned {
            MINT_14
        } else if pin_resp.hovered() {
            MENU_HOVER
        } else {
            Color32::TRANSPARENT
        };
        if pin_bg != Color32::TRANSPARENT {
            painter.rect_filled(pin_rect, 10.0, pin_bg);
        }
        paint_icon(
            &painter,
            egui::Rect::from_center_size(pin_rect.center(), egui::vec2(18.0, 18.0)),
            Icon::Pin,
            if pinned { MINT } else { NEXT_FG },
        );
        if pin_resp.on_hover_text("Selalu di atas").clicked() {
            self.set_topmost(!pinned);
        }
        bx += btn_sz + 4.0;

        let search_rect =
            egui::Rect::from_min_size(egui::pos2(bx, cy - btn_sz * 0.5), egui::vec2(btn_sz, btn_sz));
        let search_resp = ui.interact(
            search_rect,
            ui.scope_id().with("header-search"),
            egui::Sense::click(),
        );
        if search_resp.hovered() {
            painter.rect_filled(search_rect, 10.0, MENU_HOVER);
        }
        paint_icon(
            &painter,
            egui::Rect::from_center_size(search_rect.center(), egui::vec2(18.0, 18.0)),
            Icon::Search,
            NEXT_FG,
        );
        if search_resp.on_hover_text("Cari lagu (Ctrl+F)").clicked() {
            self.open_search();
        }
        bx += btn_sz + 4.0;

        let menu_rect_local =
            egui::Rect::from_min_size(egui::pos2(bx, cy - btn_sz * 0.5), egui::vec2(btn_sz, btn_sz));
        let menu_resp = ui.interact(
            menu_rect_local,
            ui.scope_id().with("header-menu"),
            egui::Sense::click(),
        );
        let menu_active = self.menu.is_some();
        if menu_active {
            painter.rect_filled(menu_rect_local, 10.0, MINT_14);
        } else if menu_resp.hovered() {
            painter.rect_filled(menu_rect_local, 10.0, MENU_HOVER);
        }
        paint_icon(
            &painter,
            egui::Rect::from_center_size(menu_rect_local.center(), egui::vec2(18.0, 18.0)),
            Icon::Dots,
            if menu_active { MINT } else { NEXT_FG },
        );
        if matches!(self.update, UpdateState::Available(_)) {
            painter.circle_filled(
                menu_rect_local.right_top() + egui::vec2(-7.0, 7.0),
                3.0,
                MINT,
            );
        }
        let menu_resp = menu_resp.on_hover_text("Menu");
        bx += btn_sz + 4.0;

        let min_rect =
            egui::Rect::from_min_size(egui::pos2(bx, cy - btn_sz * 0.5), egui::vec2(btn_sz, btn_sz));
        let min_resp = ui.interact(
            min_rect,
            ui.scope_id().with("header-min"),
            egui::Sense::click(),
        );
        if min_resp.hovered() {
            painter.rect_filled(min_rect, 10.0, MENU_HOVER);
        }
        paint_icon(
            &painter,
            egui::Rect::from_center_size(min_rect.center(), egui::vec2(18.0, 18.0)),
            Icon::Minimize,
            NEXT_FG,
        );
        if min_resp.on_hover_text("Minimize").clicked() {
            self.drag_anchor = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        bx += btn_sz + 4.0;

        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let max_rect =
            egui::Rect::from_min_size(egui::pos2(bx, cy - btn_sz * 0.5), egui::vec2(btn_sz, btn_sz));
        let max_resp = ui.interact(
            max_rect,
            ui.scope_id().with("header-max"),
            egui::Sense::click(),
        );
        if max_resp.hovered() {
            painter.rect_filled(max_rect, 10.0, MENU_HOVER);
        }
        paint_icon(
            &painter,
            egui::Rect::from_center_size(max_rect.center(), egui::vec2(18.0, 18.0)),
            if maximized { Icon::Restore } else { Icon::Maximize },
            NEXT_FG,
        );
        if max_resp
            .on_hover_text(if maximized { "Restore" } else { "Maximize" })
            .clicked()
        {
            self.drag_anchor = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
        bx += btn_sz + 4.0;

        let close_rect =
            egui::Rect::from_min_size(egui::pos2(bx, cy - btn_sz * 0.5), egui::vec2(btn_sz, btn_sz));
        let close_resp = ui.interact(
            close_rect,
            ui.scope_id().with("header-close"),
            egui::Sense::click(),
        );
        if close_resp.hovered() {
            painter.rect_filled(close_rect, 10.0, Color32::from_rgba_unmultiplied(0xff, 0x55, 0x55, 45));
        }
        paint_icon(
            &painter,
            egui::Rect::from_center_size(close_rect.center(), egui::vec2(18.0, 18.0)),
            Icon::Close,
            if close_resp.hovered() { DANGER } else { NEXT_FG },
        );
        if close_resp.on_hover_text("Tutup").clicked() {
            if self.cfg.close_to_tray {
                self.drag_anchor = None;
                self.hidden = true;
                self.hide_until_change = false;
            } else {
                self.quit = true;
            }
        }

        // Judul Â· artis (disusut dengan ellipsis), lalu sumber lirik di kanan.
        let title_x0 = left + icon_sz + 8.0;
        let loaded = self.lyrics.load();
        let status = match &**loaded {
            Lookup::Found(l) => {
                let word = l.lines.iter().any(|ln| !ln.words.is_empty());
                let kind = if word { "Karaoke" } else { "Tersinkron" };
                if l.source.is_empty() {
                    kind.to_string()
                } else {
                    format!("{kind} Â· {}", l.source)
                }
            }
            Lookup::Loading => "Mencari lirikâ€¦".to_string(),
            _ => "Tanpa lirik".to_string(),
        };
        let status_font = FontId::proportional(11.5);
        let status_w = painter
            .layout_no_wrap(status.clone(), status_font.clone(), DIM)
            .size()
            .x;
        let status_x = (btn_start - 8.0 - status_w).max(title_x0 + 40.0);
        let title_max_w = (status_x - 8.0 - title_x0).max(40.0);
        let (clean_t, artist) = parse_track(&self.snap.title, &self.snap.artist);
        let title_plain = if clean_t.is_empty() {
            "menunggu media".to_string()
        } else {
            clean_t
        };
        let artist_part = if artist.is_empty() {
            String::new()
        } else {
            format!(" Â· {artist}")
        };
        let artist_w = text_w(ui, &artist_part, 13.0, false);
        let title_avail = (title_max_w - artist_w).max(40.0);
        // Menghitung ulang potongan judul tiap piksel drag membuat huruf
        // terakhir (dan posisi artis) bergeser-geser di pojok kiri atas.
        // Selama resize dipakai teks yang sudah ada; baru dipotong ulang kalau
        // sudah tidak muat atau resize selesai.
        let shown_title =
            if self.resizing && self.title_shown_w <= title_avail + 6.0 && !self.title_shown.is_empty()
            {
                self.title_shown.clone()
            } else {
                clip_text(ui, &title_plain, 13.0, true, title_avail)
            };
        let title_font = FontId::new(13.0, egui::FontFamily::Name(SEMI.into()));
        let title_w = text_w(ui, &shown_title, 13.0, true);
        self.title_shown = shown_title.clone();
        self.title_shown_w = title_w;
        let title_rect = egui::Rect::from_min_size(
            egui::pos2(title_x0, cy - 18.0),
            egui::vec2(title_w + artist_w, 36.0),
        );
        let title_resp = ui.allocate_exact_size(
            egui::vec2(title_w + artist_w, 36.0),
            egui::Sense::click_and_drag(),
        );
        self.drag_window(ctx, &title_resp.1);
        let at = egui::pos2(title_x0, cy);
        painter.text(at, Align2::LEFT_CENTER, &shown_title, title_font.clone(), FG);
        if !artist.is_empty() {
            painter.text(
                at + egui::vec2(title_w, 0.0),
                Align2::LEFT_CENTER,
                &artist_part,
                FontId::proportional(13.0),
                DIM,
            );
        }
        painter.text(
            egui::pos2(status_x, cy),
            Align2::LEFT_CENTER,
            status,
            status_font,
            DIM,
        );

        if menu_resp.clicked() {
            if self.menu.is_some() {
                self.menu = None;
                self.menu_closed_at = Some(Instant::now());
            } else if matches!(
                self.menu_closed_at,
                Some(t) if t.elapsed() < Duration::from_millis(250)
            ) {
                // Klik ini adalah bagian dari aksi tutup (loss-of-focus menutup
                // dulu di frame sebelumnya), bukan ingin membuka lagi.
                self.menu_closed_at = None;
            } else {
                self.menu_closed_at = None;
                let origin = ctx
                    .input(|i| i.viewport().outer_rect)
                    .map_or(egui::Pos2::ZERO, |r| r.min);
                // Menu di-anchor ke posisi kursor (sebelah kanannya), bukan di
                // bawah tombol; kalau mepet tepi kanan layar, dibalik ke kiri
                // oleh `context_menu`.
                let p = ctx
                    .input(|i| i.pointer.interact_pos())
                    .map(|p| origin + p.to_vec2());
                self.menu = Some(p.unwrap_or(origin));
                self.menu_sub = None;
                self.menu_frames = 0;
            }
        }
    }

    fn footer_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: egui::Rect) {
        // Mockup rev2: garis atas, bar progres + waktu, lalu baris kedua
        // dengan mode/toggle di kiri dan offset di kanan.
        let painter = ui.painter().clone();
        let border = egui::Color32::from_rgb(0x26, 0x29, 0x33);
        // Footer transparan mengikuti latar panel utama; hanya garis atas.
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.top()),
                egui::pos2(rect.right(), rect.top() + 1.0),
            ),
            0.0,
            border,
        );
        let pad_x = 16.0;
        let row1_y = rect.top() + 14.0;

        // Baris pertama: waktu | progres | waktu (satu baris).
        let small = FontId::proportional(12.0);
        let pos = self.position();
        let elapsed = App::mmss(pos);
        let total = self.snap.duration.map(App::mmss).unwrap_or_else(|| "--:--".into());
        painter.text(
            egui::pos2(rect.left() + pad_x, row1_y),
            Align2::LEFT_CENTER,
            elapsed,
            small.clone(),
            DIM,
        );
        painter.text(
            egui::pos2(rect.right() - pad_x, row1_y),
            Align2::RIGHT_CENTER,
            total,
            small,
            DIM,
        );
        let track = egui::Rect::from_min_size(
            egui::pos2(rect.left() + pad_x + 40.0, row1_y - 2.0),
            egui::vec2(rect.width() - 2.0 * pad_x - 80.0, 4.0),
        );
        painter.rect_filled(track, 2.0, PANEL_LINE);
        let frac = match self.snap.duration {
            Some(d) if d.as_secs_f32() > 0.5 => (pos.as_secs_f32() / d.as_secs_f32()).min(1.0),
            _ => 0.0,
        };
        painter.rect_filled(
            egui::Rect::from_min_size(track.min, egui::vec2(track.width() * frac, 4.0)),
            2.0,
            MINT,
        );

        // Baris kedua: mode/toggle di kiri, offset di kanan.
        let row2_y = row1_y + 18.0;
        let icons = self.cfg.clear_mode;
        let cx = rect.left() + pad_x;

        // Jendela sempit: chip mode kehilangan teks dan hanya tampil ikon,
        // supaya grup kiri, transport, dan offset tidak saling tumpang tindih.
        let labels = ["Biasa", "Karaoke"];
        let ro_label = "Romanisasi";
        let ct_label = "Klik tembus";
        let pk_label = "Per kata";
        let chip_w = |label: &str| 12.0 + 16.0 + 6.0 + text_w(ui, label, 12.5, true) + 12.0;
        let ro_full_w = chip_w(ro_label);
        let ct_full_w = chip_w(ct_label);
        let pk_full_w = chip_w(pk_label);
        let offset_label = format!("Offset {:.1} dtk", self.cfg.offset_ms as f32 / 1000.0);
        let label_w = text_w(ui, &offset_label, 12.0, false);
        let tb_gap = 4.0;
        // Lebar tombol transport penuh; dipakai juga saat menghitung kebutuhan
        // ruang supaya chip label tidak pernah menabrak grup offset.
        const TB_W_FULL: f32 = 34.0;
        const TB_W_COMPACT: f32 = 28.0;
        let transport_min = 5.0 * TB_W_FULL + 4.0 * tb_gap;
        let seg_label_w = labels
            .iter()
            .map(|l| text_w(ui, l, 12.5, true) + 28.0)
            .sum::<f32>()
            + 8.0;
        let right_full_w = 2.0 * 52.0 + 2.0 * 6.0 + label_w;
        let needed_full = seg_label_w
            + 8.0
            + ro_full_w
            + 8.0
            + ct_full_w
            + 8.0
            + pk_full_w
            + 8.0
            + transport_min
            + 8.0
            + right_full_w;
        let compact = compact_for(
            self.footer_compact,
            needed_full,
            rect.width() - 2.0 * pad_x,
        );
        self.footer_compact = Some(compact);
        // Transisi halus: chip menyusut sambil label memudar, bukan melompat
        // dalam satu frame. Tanpa ini seluruh baris tombol "berkedip" saat
        // mode label<->ikon berganti.
        let t = ctx.animate_bool_with_time(egui::Id::unique("footer-compact"), compact, 0.18);
        let mut x = cx;

        // Segmented Biasa / Karaoke.
        let widths: Vec<f32> = if icons {
            vec![38.0; 2]
        } else {
            labels
                .iter()
                .map(|l| lerp(text_w(ui, l, 12.5, true) + 28.0, 38.0, t))
                .collect()
        };
        let seg_h = 34.0;
        let btn_h = 28.0;
        let seg_total = widths.iter().sum::<f32>() + 2.0 + 6.0;
        let seg = egui::Rect::from_min_size(
            egui::pos2(x, row2_y + (36.0 - seg_h) * 0.5),
            egui::vec2(seg_total, seg_h),
        );
        painter.rect_filled(seg, 10.0, INPUT_BG);
        painter.rect_stroke(
            seg,
            10.0,
            egui::Stroke::new(1.0, PANEL_LINE),
            egui::StrokeKind::Inside,
        );
        let mut bx = seg.left() + 3.0;
        for (i, label) in labels.iter().enumerate() {
            let active = self.cfg.karaoke == (i == 1);
            let r = egui::Rect::from_min_size(
                egui::pos2(bx, seg.top() + 3.0),
                egui::vec2(widths[i], btn_h),
            );
            let resp = ui.interact(
                r,
                ui.scope_id().with(("mode-seg", i)),
                egui::Sense::click(),
            );
            if active {
                painter.rect_filled(r, 7.0, PANEL_BG);
                painter.rect_filled(r, 7.0, MINT_14);
            } else if resp.hovered() {
                painter.rect_filled(r, 7.0, MENU_HOVER);
            }
            let fg = if active { MINT } else { NEXT_FG };
            let icon = if i == 0 { Icon::Lines } else { Icon::Karaoke };
            if icons {
                paint_icon(
                    &painter,
                    egui::Rect::from_center_size(r.center(), egui::vec2(17.0, 17.0)),
                    icon,
                    fg,
                );
            } else {
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    if active {
                        FontId::new(12.5, egui::FontFamily::Name(BOLD.into()))
                    } else {
                        FontId::new(12.5, egui::FontFamily::Name(SEMI.into()))
                    },
                    fade(fg, 1.0 - t),
                );
                if t > 0.01 {
                    paint_icon(
                        &painter,
                        egui::Rect::from_center_size(r.center(), egui::vec2(17.0, 17.0)),
                        icon,
                        fade(fg, t),
                    );
                }
            }
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if i == 0 {
                    "Mode biasa: beberapa baris lirik"
                } else {
                    "Mode karaoke: satu baris aktif di tengah"
                })
                .clicked()
            {
                self.cfg.karaoke = i == 1;
                self.cfg.save();
            }
            bx += widths[i] + 2.0;
        }
        x = bx + 8.0;

        // Toggle Romanisasi.
        let ro_w = lerp(ro_full_w, 40.0, t);
        let ro = egui::Rect::from_min_size(egui::pos2(x, row2_y), egui::vec2(ro_w, 36.0));
        if toggle_chip(
            ui,
            ro,
            "mode-romaji",
            ro_label,
            Some(Icon::Romaji),
            self.cfg.romanize,
            "Romanisasi: lirik Jepang/Korea/Tionghoa ditulis dengan huruf Latin",
            t,
            if icons { t } else { 1.0 },
        ) {
            self.set_romanize(ctx, !self.cfg.romanize);
        }
        x += ro_w + 8.0;

        // Toggle Klik tembus.
        let ct_w = lerp(ct_full_w, 40.0, t);
        let ct = egui::Rect::from_min_size(egui::pos2(x, row2_y), egui::vec2(ct_w, 36.0));
        if toggle_chip(
            ui,
            ct,
            "mode-ct",
            ct_label,
            Some(Icon::Cursor),
            self.cfg.click_through,
            "Klik tembus: klik di body lirik diteruskan ke aplikasi di bawahnya",
            t,
            if icons { t } else { 1.0 },
        ) {
            self.cfg.click_through = !self.cfg.click_through;
            hit::set_passthrough(self.cfg.click_through);
            self.cfg.save();
        }
        x += ct_w + 8.0;

        // Toggle "Per kata": aktifkan/matikan sorotan karaoke per kata.
        let pk_w = lerp(pk_full_w, 40.0, t);
        let pk = egui::Rect::from_min_size(egui::pos2(x, row2_y), egui::vec2(pk_w, 36.0));
        if toggle_chip(
            ui,
            pk,
            "mode-pk",
            pk_label,
            Some(Icon::PerWord),
            self.cfg.word_karaoke,
            "Sorotan karaoke per kata (hanya aktif bila lirik mendukung)",
            t,
            if icons { t } else { 1.0 },
        ) {
            if self.cfg.word_karaoke {
                self.cfg.word_karaoke = false;
                self.cfg.save();
            } else {
                if has_word_timing(&self.lyrics.load()) {
                    self.cfg.word_karaoke = true;
                    self.cfg.save();
                } else {
                    self.cfg.word_karaoke = false;
                    self.toast = Some((
                        "Lirik tidak mendukung karaoke per kata".into(),
                        Instant::now(),
                        3.5,
                    ));
                }
            }
        }

        // Baris kontrol: sejajarkan transport + offset di baris yang sama
        // dengan grup mode/toggle di kiri (dulu baris terpisah â†’ tidak lurus).
        let ob_w = lerp(52.0, 40.0, t);
        let ob_h = 36.0;
        // Label offset dipendekkan saat sempit; nilainya tetap terbaca.
        let short_label = format!("{:.1} dtk", self.cfg.offset_ms as f32 / 1000.0);
        let label_w = lerp(
            text_w(ui, &offset_label, 12.0, false),
            text_w(ui, &short_label, 12.0, false),
            t,
        );
        let right_total = 2.0 * ob_w + 2.0 * 6.0 + label_w;
        let right_x = (rect.right() - pad_x - right_total).max(cx);

        let left_right = x + pk_w;
        let play_icon = if self.snap.playing {
            Icon::Pause
        } else {
            Icon::Play
        };
        let play_tip = if self.snap.playing {
            "Jeda"
        } else {
            "Putar"
        };
        let cmds = [
            ("prev", Icon::Prev, Command::Prev, "Lagu sebelumnya"),
            ("rewind", Icon::Rewind, Command::Back10, "Mundur"),
            ("toggle", play_icon, Command::Toggle, play_tip),
            ("forward", Icon::Forward, Command::Forward10, "Maju"),
            ("next", Icon::Next, Command::Next, "Lagu berikutnya"),
        ];
        // Lebar tombol ikut transisi mode supaya tidak melompat 6 px
        // sekaligus, tapi tetap tidak dihitung dari lebar window.
        let tb_w = lerp(TB_W_FULL, TB_W_COMPACT, t);
        let mut tx = left_right + 8.0;
        for (id, icon, cmd, tip) in cmds {
            let r = egui::Rect::from_min_size(egui::pos2(tx, row2_y), egui::vec2(tb_w, ob_h));
            if transport_btn(ui, r, id, icon, tip) {
                let _ = self.cmd_tx.send(cmd);
            }
            tx += tb_w + tb_gap;
        }

        let minus = egui::Rect::from_min_size(egui::pos2(right_x, row2_y), egui::vec2(ob_w, ob_h));
        let label_center = egui::pos2(
            right_x + ob_w + 6.0 + label_w * 0.5,
            row2_y + ob_h * 0.5,
        );
        let plus = egui::Rect::from_min_size(
            egui::pos2(right_x + ob_w + 6.0 + label_w + 6.0, row2_y),
            egui::vec2(ob_w, ob_h),
        );
        if offset_btn(ui, minus, "âˆ’0,5", "Geser lirik 0,5 detik lebih awal") {
            self.bump_offset(-500);
        }
        painter.text(
            label_center,
            Align2::CENTER_CENTER,
            &offset_label,
            FontId::new(12.0, egui::FontFamily::Name(SEMI.into())),
            fade(DIM, 1.0 - t),
        );
        if t > 0.01 {
            painter.text(
                label_center,
                Align2::CENTER_CENTER,
                &short_label,
                FontId::new(12.0, egui::FontFamily::Name(SEMI.into())),
                fade(DIM, t),
            );
        }
        if offset_btn(ui, plus, "+0,5", "Geser lirik 0,5 detik lebih telat") {
            self.bump_offset(500);
        }
    }

    fn mmss(d: Duration) -> String {
        let s = d.as_secs();
        format!("{:02}:{:02}", s / 60, s % 60)
    }

    fn chrome_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: egui::Rect) {
        let header = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), HEADER_H));
        let footer = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.bottom() - FOOTER_H),
            egui::vec2(rect.width(), FOOTER_H),
        );
        self.header_ui(ui, ctx, header);
        self.footer_ui(ui, ctx, footer);
    }

    fn toggle_clear(&mut self) {
        self.cfg.clear_mode = !self.cfg.clear_mode;
        self.cfg.save();
    }

    fn draw_text(
        &self,
        ui: &egui::Ui,
        center: egui::Pos2,
        size: f32,
        text: &str,
        color: Color32,
        bold: bool,
    ) {
        self.draw_text_anchor(ui, center, Align2::CENTER_CENTER, size, text, color, bold);
    }

    fn draw_text_anchor(
        &self,
        ui: &egui::Ui,
        pos: egui::Pos2,
        anchor: Align2,
        size: f32,
        text: &str,
        color: Color32,
        bold: bool,
    ) {
        self.draw_text_clipped(ui, pos, anchor, size, text, color, bold, ui.clip_rect(), true);
    }

    /// Teks dengan bayangan tebal, dipotong ke `clip` (untuk wipe karaoke).
    /// `shadow = false` dipakai untuk lapisan aksen karaoke: bayangannya sudah
    /// digambar oleh baris penuh, dan mengulanginya di dalam clip membuat glow
    /// terpotong lurus di tepi wipe.
    #[allow(clippy::too_many_arguments)]
    fn draw_text_clipped(
        &self,
        ui: &egui::Ui,
        pos: egui::Pos2,
        anchor: Align2,
        size: f32,
        text: &str,
        color: Color32,
        bold: bool,
        clip: egui::Rect,
        shadow: bool,
    ) {
        let painter = ui.painter().with_clip_rect(clip);
        let font = if bold {
            FontId::new(size, egui::FontFamily::Name(BOLD.into()))
        } else {
            FontId::new(size, egui::FontFamily::Name(SEMI.into()))
        };
        // Bayangan/outline: salinan gelap dalam cincin, makin jauh makin pudar.
        // Jumlah sampel mengikuti keliling cincin supaya tidak bergerigi di
        // radius luar (8 sampel dulu meninggalkan celah saat radius > ~4 px).
        if shadow {
            let base = (size * 0.05).max(1.6);
            for (radius, alpha) in [(base, 0.32_f32), (base * 1.8, 0.18), (base * 2.6, 0.09)] {
                let tint =
                    Color32::from_rgba_unmultiplied(0, 0, 0, (color.a() as f32 * alpha) as u8);
                let steps = ((std::f32::consts::TAU * radius / 1.5).ceil() as usize).max(8);
                for k in 0..steps {
                    let a = std::f32::consts::TAU * k as f32 / steps as f32;
                    painter.text(
                        pos + egui::vec2(a.cos(), a.sin()) * radius,
                        anchor,
                        text,
                        font.clone(),
                        tint,
                    );
                }
            }
        }
        painter.text(pos, anchor, text, font, color);
    }

    /// Karaoke kata-per-kata: baris penuh digambar redup (kata belum dinyanyi),
    /// lalu awalan yang sudah lewat `pos` digambar warna aksen di atasnya,
    /// rata kiri sejajar glyph baris penuh. Hanya untuk baris aktif TTML/KPOE.
    fn draw_word_karaoke(
        &self,
        ui: &egui::Ui,
        center: egui::Pos2,
        size: f32,
        words: &[Word],
        pos: Duration,
        accent: Color32,
        max_w: f32,
    ) {
        let unsung = Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            (accent.a() as f32 * 0.42) as u8,
        );
        let groups = wrap_word_groups(ui.ctx(), words, size, max_w);
        let line_h = size * 1.32;
        let total_h = line_h * groups.len() as f32;
        let font = FontId::new(size, egui::FontFamily::Name(BOLD.into()));
        let mut y = center.y - total_h * 0.5;
        for group in &groups {
            let line_center = egui::pos2(center.x, y + line_h * 0.5);
            let full_text: String = group.iter().map(|w| w.text.as_str()).collect();
            let a = accent.a() as f32 / 255.0 * 0.85;
            self.draw_backdrop(ui, line_center, size, &full_text, true, a);
            self.draw_text(ui, line_center, size, &full_text, unsung, true);
            let full_w = measure_w(ui.ctx(), &full_text, font.clone());

            // Kata yang sudah selesai = lebar penuh; kata yang sedang berjalan
            // diisi bertahap sesuai progres waktunya (wipe halus).
            if let Some((i, f)) = active_word_wipe(group, pos) {
                let base: String = group[..i].iter().map(|w| w.text.as_str()).collect();
                let drawn = format!("{base}{}", group[i].text);
                let base_w = measure_w(ui.ctx(), &base, font.clone());
                let word_w = measure_w(ui.ctx(), &drawn, font.clone()) - base_w;
                let sung_w = base_w + f * word_w.max(0.0);
                if sung_w > 0.5 {
                    let left = center.x - full_w * 0.5;
                    let clip =
                        egui::Rect::from_min_size(egui::pos2(left, y), egui::vec2(sung_w, line_h));
                    self.draw_text_clipped(
                        ui,
                        egui::pos2(left, line_center.y),
                        Align2::LEFT_CENTER,
                        size,
                        &drawn,
                        accent,
                        true,
                        clip,
                        false,
                    );
                }
            }
            y += line_h;
        }
    }

    /// Latar gelap transparan di belakang satu baris teks (tanpa blur; egui
    /// tidak punya blur). Alpha mengikuti `alpha` panggilan.
    fn draw_backdrop(
        &self,
        ui: &egui::Ui,
        center: egui::Pos2,
        size: f32,
        text: &str,
        bold: bool,
        alpha: f32,
    ) {
        if !self.cfg.backdrop || text.trim().is_empty() {
            return;
        }
        let font = if bold {
            FontId::new(size, egui::FontFamily::Name(BOLD.into()))
        } else {
            FontId::new(size, egui::FontFamily::Name(SEMI.into()))
        };
        let w = measure_w(ui.ctx(), text, font);
        let h = size * 1.32;
        let rect = egui::Rect::from_center_size(center, egui::vec2(w + size * 0.6, h));
        ui.painter().rect_filled(
            rect,
            size * 0.24,
            Color32::from_rgba_unmultiplied(
                8,
                10,
                14,
                (alpha.clamp(0.0, 1.0) * 190.0) as u8,
            ),
        );
    }

    /// Gambar baris teks yang sudah dibungkus di tengah, tanpa gelembung.
    /// Tiga titik yang memantul naik-turun bergantian saat jeda/instrumental.
    /// Pakai `line_t0.elapsed()` (bukan `Instant::now()`), dan minta repaint
    /// terus selama titik tampil supaya animasinya jalan.
    fn draw_dots(&self, ui: &egui::Ui, center: egui::Pos2, size: f32, color: Color32) {
        let t = self.line_t0.elapsed().as_secs_f32();
        let step = size * 0.45;
        for i in 0..3usize {
            let x = center.x + (i as f32 - 1.0) * step;
            // Semua titik searah (naik bersama, turun bersama) tapi diberi
            // jeda fase kecil berurutan kiri â†’ tengah â†’ kanan agar bergelombang.
            let y = center.y - (t * 4.0 - i as f32 * 0.9).sin() * size * 0.16;
            self.draw_text_wrapped(
                ui,
                egui::pos2(x, y),
                size,
                &[".".to_string()],
                color,
                true,
            );
        }
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }

    fn draw_text_wrapped(
        &self,
        ui: &egui::Ui,
        center: egui::Pos2,
        size: f32,
        lines: &[String],
        color: Color32,
        bold: bool,
    ) {
        let line_h = size * 1.32;
        let total_h = line_h * lines.len() as f32;
        let mut y = center.y - total_h * 0.5;
        let a = color.a() as f32 / 255.0 * 0.85;
        for line in lines {
            let line_center = egui::pos2(center.x, y + line_h * 0.5);
            self.draw_backdrop(ui, line_center, size, line, bold, a);
            self.draw_text(ui, line_center, size, line, color, bold);
            y += line_h;
        }
    }
}

/// Bungkus teks jadi maksimal 2 baris agar muat `max_w` tanpa mengecilkan
/// font. Kalau 2 baris pun belum muat, pemanggil yang mengecilkan ukurannya.
fn wrap_text_lines(
    ctx: &egui::Context,
    text: &str,
    size: f32,
    bold: bool,
    max_w: f32,
) -> Vec<String> {
    let font = if bold {
        FontId::new(size, egui::FontFamily::Name(BOLD.into()))
    } else {
        FontId::new(size, egui::FontFamily::Name(SEMI.into()))
    };
    let tokens = split_tokens(text);
    let breaks = wrap_breaks(&tokens, max_w, font, ctx);
    join_lines(&tokens, &breaks)
}

impl App {
    fn lyrics_ui(&mut self, ui: &mut egui::Ui, rect: egui::Rect, chrome: f32, fade: f32) {
        if rect.height() < 10.0 {
            return;
        }
        let op = (self.cfg.opacity * fade).clamp(0.0, 1.0);
        let accent = self.cfg.color();
        let tint = |c: Color32, f: f32| {
            Color32::from_rgba_unmultiplied(
                c.r(),
                c.g(),
                c.b(),
                (255.0 * op * f.clamp(0.0, 1.0)) as u8,
            )
        };

        let guard = self.lyrics.load();
        let panel = PanelState::from_lookup(&guard);
        let loaded: Option<&Lyrics> = match &**guard {
            Lookup::Found(l) => Some(l),
            _ => None,
        };

        let pos = self.position();
        let cur_idx = loaded.and_then(|l| l.index_at(pos));
        // Tidak ada baris aktif (intro instrumental, jeda, outro, atau lagu
        // tanpa lirik): tampilkan animasi titik-titik yang bergerak di tengah,
        // bukan teks lirik sebelumnya. Baris terakhir juga dianggap selesai
        // setelah perkiraan durasinya supaya outro menampilkan titik.
        let line_ended = match (loaded, cur_idx) {
            (Some(l), Some(i)) => l.line_end(i).is_some_and(|end| pos > end),
            _ => false,
        };
        let show_dots = show_idle_dots(
            loaded.is_some(),
            self.snap.has_track(),
            cur_idx,
            line_ended,
        );
        let mut active_words: Option<&[Word]> = None;
        let mut want: [String; SLOTS] = std::array::from_fn(|_| String::new());
        let mut want_roman: [Option<String>; SLOTS] = std::array::from_fn(|_| None);
        let mut line_at: [Option<i64>; SLOTS] = [None; SLOTS];
        match (loaded, cur_idx) {
            (Some(l), Some(i)) if !line_ended => {
                active_words = l.lines.get(i).map(|ln| ln.words.as_slice());
                // Ada jeda setelah baris ini? Jangan pratinjau baris berikutnya
                // di bawahnya; tunggu sampai barisnya benar-benar mulai supaya
                // tidak tampil berdampingan dengan titik-titik.
                let gap_after = l.lines.get(i + 1).is_some_and(|next| {
                    l.line_end(i).is_some_and(|end| end < next.at)
                });
                for (slot, text) in want.iter_mut().enumerate() {
                    if slot > CENTER && gap_after {
                        continue;
                    }
                    let j = i as isize + slot as isize - CENTER as isize;
                    if j >= 0 {
                        if let Some(line) = l.lines.get(j as usize) {
                            *text = line.text.clone();
                            want_roman[slot] = line.roman.clone();
                            line_at[slot] = Some(line.at.as_millis() as i64);
                        }
                    }
                }
            }
            _ => {
                want[CENTER] = if show_dots {
                    "...".to_string()
                } else if self.snap.has_track() {
                    if panel == Some(PanelState::Missing) {
                        PanelState::Missing.copy().0.to_string()
                    } else {
                        let artist = clean_artist(&self.snap.artist)
                            .map(|a| format!(" â€” {a}"))
                            .unwrap_or_default();
                        format!(
                            "{}{}",
                            self.current
                                .as_ref()
                                .map(|k| k.title.clone())
                                .unwrap_or_default(),
                            artist
                        )
                    }
                } else {
                    "waiting for mediaâ€¦".to_string()
                };
            }
        }

        let offset_scrolling = self
            .last_offset_at
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
        if self.shown != want
            || self.shown_roman != want_roman
            || self.disp_romanize != self.cfg.romanize
        {
            let disp: [String; SLOTS] = std::array::from_fn(|k| {
                if self.cfg.romanize {
                    // Romanisasi resmi provider bila ada; kamus kakasi hanya
                    // cadangan karena sering salah baca kanji.
                    match &want_roman[k] {
                        Some(r) => r.clone(),
                        None => romaji::line(&want[k]).into_owned(),
                    }
                } else {
                    want[k].clone()
                }
            });
            self.prev_shown = std::mem::replace(&mut self.shown, want);
            self.prev_shown_roman =
                std::mem::replace(&mut self.shown_roman, want_roman);
            self.prev_shown_disp = std::mem::replace(&mut self.shown_disp, disp);
            self.disp_romanize = self.cfg.romanize;
            if offset_scrolling {
                if let (Some(old), Some(new)) = (self.active_idx, cur_idx) {
                    if old != new {
                        let step = (new as isize - old as isize).clamp(-4, 4) as f32;
                        let line_h = self.cfg.font_size * 1.32 + 8.0;
                        self.scroll_y = (self.scroll_y + step * line_h)
                            .clamp(-line_h * 4.5, line_h * 4.5);
                    }
                }
                // Saat ubah offset, langsung pindah tanpa fade in/fade out.
                self.line_t0 = Instant::now() - Duration::from_secs(1);
            } else {
                self.line_t0 = Instant::now();
            }
        }
        self.active_idx = cur_idx;

        let dt = self.last_scroll_frame.elapsed().as_secs_f32().min(0.1);
        self.last_scroll_frame = Instant::now();
        if self.scroll_y.abs() > 0.3 {
            self.scroll_y *= (-18.0 * dt).exp();
            ui.ctx().request_repaint();
        } else {
            self.scroll_y = 0.0;
        }
        let p = (self.line_t0.elapsed().as_secs_f32() / LINE_ANIM).min(1.0);
        // Smoothstep: pelan di awal & akhir, bukan berhenti mendadak.
        let e = p * p * (3.0 - 2.0 * p);
        let animating = p < 1.0 && self.prev_shown.iter().any(|s| !s.is_empty());
        let missing_idle = panel == Some(PanelState::Missing) && self.snap.has_track();
        let pulse = if missing_idle {
            missing_pulse(self.line_t0.elapsed().as_secs_f32())
        } else {
            1.0
        };

        // Hierarki ukuran berdasarkan jarak dari baris aktif.
        let karaoke = self.cfg.karaoke;
        // Karaoke: hanya baris sekarang dan baris berikutnya.
        let slots: Vec<usize> = if karaoke {
            vec![CENTER, CENTER + 1]
        } else {
            let side = self.cfg.lines_shown.clamp(1, 3) as usize;
            (CENTER - side..=CENTER + side).collect()
        };
        // Teks yang digambar, sudah diromaniisasi bila opsinya aktif.
        //
        // Lebar untuk pembungkusan dibekukan selama window di-drag: mengubah
        // 1 px saja bisa memindahkan satu kata ke baris lain, jumlah baris
        // berubah, dan seluruh blok lirik melompat naik-turun (kedut).
        let live_w = rect.width();
        if !self.resizing || self.wrap_w <= 0.0 {
            self.wrap_w = live_w;
        }
        let max_w = (self.wrap_w - 32.0).max(40.0);
        let mut sizes = [0.0f32; SLOTS];
        for &k in &slots {
            // Ukuran font diatur hanya via menu (config), tidak mengecil saat
            // window diperlebar/dikecilin. Teks yang terlalu panjang dibungkus
            // jadi beberapa baris sebagai gantinya.
            sizes[k] = self.cfg.font_size * slot_scale(k.abs_diff(CENTER));
            if !self.shown[k].is_empty() {
                self.wrap[k].update(
                    ui.ctx(),
                    &self.shown_disp[k],
                    sizes[k],
                    k == CENTER,
                    max_w,
                );
            }
            if animating && !self.prev_shown[k].is_empty() {
                self.prev_wrap[k].update(
                    ui.ctx(),
                    &self.prev_shown_disp[k],
                    sizes[k],
                    k == CENTER,
                    max_w,
                );
            }
        }

        let gap = 8.0;
        // Ukuran font tidak pernah mengecil karena window; tinggi baris murni
        // mengikuti font. Window terlalu pendek = teks terpotong, bukan mengecil.
        let heights: [f32; SLOTS] = std::array::from_fn(|k| {
            sizes[k] * 1.32 * self.wrap[k].lines.len().max(1) as f32
        });
        let total: f32 = heights.iter().sum::<f32>() + gap * (slots.len() as f32 - 1.0);
        // Posisi lirik tidak bergantung pada chrome: header/footer selalu
        // dicadangkan, supaya teks tidak bergeser turun saat latar panel
        // memudar (chrome = 0) dan tidak mepet garis footer saat aktif.
        let area_top = rect.top() + HEADER_H;
        let area_bottom = rect.bottom() - FOOTER_H;
        let mut y = (area_top + area_bottom) * 0.5 - total * 0.5 + self.scroll_y;
        let lyrics_clip = egui::Rect::from_min_max(
            egui::pos2(rect.left(), rect.top() + HEADER_H * chrome),
            egui::pos2(rect.right(), rect.bottom() - FOOTER_H * chrome),
        );

        ui.scope(|ui| {
        ui.set_clip_rect(lyrics_clip);
        for &k in &slots {
            let cy = y + heights[k] * 0.5;
            // Kontras teks tetap AA: hierarki dari ukuran/warna, bukan opacity.
            let base = if k == CENTER {
                accent
            } else if k.abs_diff(CENTER) == 1 {
                NEXT_FG
            } else {
                DIM
            };
            // Crossfade per slot: teks lama naik sedikit & memudar, teks baru
            // memudar masuk di posisi akhirnya. Placeholder juga memudar saat
            // panel "lirik tidak ditemukan" muncul.
            let slot_fade = if panel.is_some() && k == CENTER {
                (1.0 - chrome).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let prev_is_dots = self.prev_shown[k] == "...";
            if animating && !self.prev_shown[k].is_empty() {
                let prev_center = egui::pos2(rect.center().x, cy - 8.0 * e);
                let prev_color = tint(base, (1.0 - e) * slot_fade);
                if prev_is_dots && k == CENTER {
                    self.draw_dots(ui, prev_center, sizes[k], prev_color);
                } else {
                    self.draw_text_wrapped(
                        ui,
                        prev_center,
                        sizes[k],
                        &self.prev_wrap[k].lines,
                        prev_color,
                        k == CENTER,
                    );
                }
            }
            if !self.shown[k].is_empty() {
                let f = if animating { e } else { 1.0 };
                let center = egui::pos2(rect.center().x, cy);
                if let Some(at_ms) = line_at[k] {
                    self.lyric_hit.push((
                        egui::Rect::from_center_size(center, egui::vec2(max_w, heights[k])),
                        at_ms,
                    ));
                }
                let color = tint(base, f * slot_fade * if k == CENTER { pulse } else { 1.0 });
                if show_dots && k == CENTER {
                    self.draw_dots(ui, center, sizes[k], color);
                    y += heights[k] + gap;
                    continue;
                }
                if k == CENTER && self.cfg.word_karaoke && !self.cfg.romanize {
                    if let Some(words) = active_words.filter(|w| !w.is_empty()) {
                        self.draw_word_karaoke(ui, center, sizes[k], words, pos, color, max_w);
                        y += heights[k] + gap;
                        continue;
                    }
                }
                self.draw_text_wrapped(
                    ui,
                    center,
                    sizes[k],
                    &self.wrap[k].lines,
                    color,
                    k == CENTER,
                );
            }
            y += heights[k] + gap;
        }
        });

        if let Some(state) = panel {
            if self.current.is_some() && chrome > 0.01 {
                self.notfound_panel(ui, rect, state, chrome);
            }
        }
        if missing_idle && chrome < 0.01 {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }

    /// Panel pengganti lirik saat lookup kosong/gagal. Hanya digambar saat
    /// chrome terlihat; idle tetap satu baris placeholder yang tembus klik.
    fn notfound_panel(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        state: PanelState,
        chrome: f32,
    ) {
        let area = egui::Rect::from_min_max(
            egui::pos2(rect.left(), rect.top() + HEADER_H),
            egui::pos2(rect.right(), rect.bottom() - FOOTER_H),
        );
        if area.width() < 140.0 || area.height() < 60.0 {
            return;
        }
        let a = self.cfg.opacity.clamp(0.1, 1.0) * chrome;
        if self
            .file_msg
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(4))
        {
            self.file_msg = None;
        }
        let msg = self.file_msg.as_ref().map(|(m, _)| m.clone());
        let s = panel_scale(area.height());
        let show_icon = area.height() >= 170.0;
        let show_desc = area.height() >= 220.0;
        let wide = area.width() >= 380.0;
        let gap = (10.0 * s).max(6.0);
        let icon_d = (56.0 * s).max(40.0);

        let title_font = FontId::new(20.0, egui::FontFamily::Name(SEMI.into()));
        let desc_font = FontId::proportional(13.5);
        let caption_font = FontId::proportional(12.0);

        let (title, desc) = state.copy();
        let wrap = (area.width() - 64.0).clamp(160.0, 360.0);
        let desc_galley = show_desc.then(|| {
            ui.painter()
                .layout(desc.to_string(), desc_font.clone(), fade(NEXT_FG, a), wrap)
        });

        let caption = self.current.as_ref().map(|k| {
            let artist = if k.artist.is_empty() {
                String::new()
            } else {
                format!(" â€” {}", k.artist)
            };
            clip_text(
                ui,
                &format!("Dicari sebagai: {}{}", k.title, artist),
                12.0,
                false,
                (area.width() - 64.0).max(80.0),
            )
        });

        let labels: &[&str] = match state {
            PanelState::Missing => &["Cari manual", "Buka file .lrcâ€¦"],
            PanelState::Failed => &["Coba lagi", "Cari manual"],
            PanelState::Loading => &[],
        };
        let btn_h = 40.0;
        let btn_ws: Vec<f32> = labels
            .iter()
            .map(|l| (text_w(ui, l, 13.5, true) + 40.0).max(132.0))
            .collect();
        let btn_w = if wide {
            btn_ws.iter().sum::<f32>() + gap
        } else {
            (area.width() - 32.0).clamp(120.0, 260.0)
        };
        let buttons_h = if labels.is_empty() {
            0.0
        } else if wide {
            btn_h
        } else {
            btn_h * labels.len() as f32 + gap * (labels.len() - 1) as f32
        };

        let caption_h = if show_icon && caption.is_some() { 17.0 } else { 0.0 };
        let icon_h = if show_icon { icon_d } else { 0.0 };
        let title_h = 26.0;
        let desc_h = desc_galley.as_ref().map(|g| g.size().y).unwrap_or(0.0);
        let msg_h = if msg.is_some() { 18.0 } else { 0.0 };

        let mut total = title_h;
        for h in [icon_h, desc_h, caption_h, buttons_h, msg_h] {
            if h > 0.0 {
                total += gap + h;
            }
        }

        let mut y = area.center().y - total * 0.5;
        let cx = area.center().x;
        let painter = ui.painter().with_clip_rect(area);

        if show_icon {
            let circle = egui::Rect::from_center_size(
                egui::pos2(cx, y + icon_d * 0.5),
                egui::vec2(icon_d, icon_d),
            );
            painter.circle_filled(circle.center(), icon_d * 0.5, fade(MENU_HOVER, a));
            paint_search_off(&painter, circle.center(), icon_d * 0.5, fade(NEXT_FG, a));
            y += icon_d + gap;
        }

        painter.text(
            egui::pos2(cx, y + title_h * 0.5),
            Align2::CENTER_CENTER,
            title,
            title_font,
            fade(FG, a),
        );
        y += title_h;

        if let Some(g) = desc_galley {
            y += gap;
            painter.galley(egui::pos2(cx - g.size().x * 0.5, y), g.clone(), fade(NEXT_FG, a));
            y += g.size().y;
        }

        if let Some(caption) = caption.filter(|_| show_icon) {
            y += gap;
            painter.text(
                egui::pos2(cx, y + caption_h * 0.5),
                Align2::CENTER_CENTER,
                caption,
                caption_font,
                fade(DIM, a),
            );
            y += caption_h;
        }

        let mut action = None;
        if !labels.is_empty() {
            y += gap;
            let top = y;
            for (i, label) in labels.iter().enumerate() {
                let r = if wide {
                    let x = cx - btn_w * 0.5
                        + btn_ws[..i].iter().sum::<f32>()
                        + gap * i as f32;
                    egui::Rect::from_min_size(egui::pos2(x, top), egui::vec2(btn_ws[i], btn_h))
                } else {
                    egui::Rect::from_min_size(
                        egui::pos2(cx - btn_w * 0.5, top + i as f32 * (btn_h + gap)),
                        egui::vec2(btn_w, btn_h),
                    )
                };
                if self.panel_button(ui, i, r, label, i == 0, a) {
                    action = Some(i);
                }
            }
            y = top + buttons_h;
            if a > 0.55 {
                let ppp = ui.ctx().pixels_per_point();
                let r = egui::Rect::from_min_size(
                    egui::pos2(cx - btn_w * 0.5, top),
                    egui::vec2(btn_w, buttons_h),
                );
                hit::set_panel_rect(
                    (r.left() * ppp) as i32,
                    (r.top() * ppp) as i32,
                    (r.width() * ppp) as i32,
                    (r.height() * ppp) as i32,
                );
            }
            if let Some(m) = &msg {
                y += gap;
                painter.text(
                    egui::pos2(cx, y + 9.0),
                    Align2::CENTER_CENTER,
                    m,
                    FontId::proportional(12.0),
                    fade(DANGER, a),
                );
            }
        }

        match (state, action) {
            (PanelState::Missing, Some(0)) | (PanelState::Failed, Some(1)) => self.open_search(),
            (PanelState::Missing, Some(1)) => self.open_lrc_dialog(),
            (PanelState::Failed, Some(0)) => self.retry_lookup(ui.ctx()),
            _ => {}
        }
    }

    fn panel_button(
        &mut self,
        ui: &mut egui::Ui,
        idx: usize,
        rect: egui::Rect,
        label: &str,
        primary: bool,
        a: f32,
    ) -> bool {
        let sense = if a > 0.55 {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let resp = ui.interact(rect, ui.scope_id().with(("panel-btn", idx)), sense);
        let hovered = resp.hovered() && a > 0.55;
        let (bg, fg) = if primary {
            (
                if hovered {
                    Color32::from_rgb(0x9d, 0xf3, 0xd8)
                } else {
                    MINT
                },
                ON_MINT,
            )
        } else {
            (
                if hovered {
                    Color32::from_rgb(0x2c, 0x31, 0x3e)
                } else {
                    MENU_HOVER
                },
                FG,
            )
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 10.0, fade(bg, a));
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new(13.5, egui::FontFamily::Name(SEMI.into())),
            fade(fg, a),
        );
        if a > 0.55 {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        } else {
            false
        }
    }

    fn context_menu(&mut self, ctx: &egui::Context) {
        // Posisi disimpan dalam koordinat layar: menunya jendela sendiri,
        // ukurannya tidak ikut mengecil bersama jendela lirik.
        let origin = ctx
            .input(|i| i.viewport().outer_rect)
            .map_or(egui::Pos2::ZERO, |r| r.min);

        if ctx.input(|i| i.pointer.secondary_clicked()) {
            let hit_line = ctx.input(|i| i.pointer.interact_pos()).and_then(|p| {
                self.lyric_hit
                    .iter()
                    .find(|(r, _)| r.contains(p))
                    .map(|&(_, at)| at)
            });
            if !self.cfg.karaoke && let Some(at_ms) = hit_line {
                self.calibrate_to(at_ms);
                return;
            }
            self.menu = ctx
                .input(|i| i.pointer.interact_pos())
                .map(|p| origin + p.to_vec2());
            if self.menu.is_some() {
                hit::set_passthrough(false);
                self.menu_sub = None;
                self.menu_frames = 0;
            }
        }
        let Some(pos) = self.menu else {
            return;
        };
        self.menu_frames = self.menu_frames.saturating_add(1);

        // monitor_size dari eframe di mesin ini dalam piksel fisik, sedangkan
        // posisi/ukuran viewport dalam point; samakan satuannya.
        let ppp = ctx.pixels_per_point();
        let mon = ctx
            .input(|i| i.viewport().monitor_size)
            .map_or(egui::vec2(1920.0, 1080.0), |m| m / ppp);
        let h = self.menu_h.max(120.0).min((mon.y - 40.0).max(240.0));
        // Menu dibuka sedikit ke kanan-bawah kursor supaya tidak menutupi
        // tombol yang baru diklik; kalau mepet tepi kanan layar, dibuka ke
        // kiri kursor saja.
        let ox = 12.0;
        let oy = 12.0;
        let x = if pos.x + ox + MENU_W + 4.0 > mon.x {
            (pos.x - MENU_W - ox).max(4.0)
        } else {
            pos.x + ox
        };
        let y = (pos.y + oy).clamp(4.0, (mon.y - h - 4.0).max(4.0));

        let mut close = false;
        let mut quit = false;
        let mut content_h = 0.0f32;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("menu-window"),
            egui::ViewportBuilder::default()
                .with_title("Menu")
                .with_inner_size([MENU_W, h])
                .with_position([x, y])
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_resizable(false),
            |ui, _class| {
                // Tinggi menu baru diketahui setelah frame pertama; geser ulang
                // window ke posisi yang sudah dijepit layar memakai tinggi baru.
                if self.menu_frames > 1 {
                    let target = egui::pos2(x, y);
                    let cur = ui.input(|i| i.viewport().outer_rect).map(|r| r.min);
                    if cur.is_none_or(|c| (c - target).length() > 1.0) {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::OuterPosition(target));
                    }
                }
                ui.ctx().set_visuals(egui::Visuals::dark());
                // Klik di luar menu (window lain aktif) menutup menu. Dua frame
                // pertama belum tentu sudah fokus, jadi jangan langsung tutup.
                if self.menu_frames > 2 && ui.input(|i| i.viewport().focused == Some(false)) {
                    close = true;
                    self.menu_closed_at = Some(Instant::now());
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
                egui::Frame::NONE
                    .fill(MENU_BG)
                    .stroke(egui::Stroke::new(1.0, MENU_LINE))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(MENU_W - 14.0);
                        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                        let inner = egui::ScrollArea::vertical()
                            .max_height((h - 16.0).max(60.0))
                            .show(ui, |ui| {
                        ui.set_width(MENU_W - 24.0);

                        if menu_row(ui, "Cari laguâ€¦", Some(("Ctrl+F", DIM)), false) {
                            self.open_search();
                            close = true;
                        }

                        if menu_row(
                            ui,
                            "Selalu di atas",
                            self.cfg.topmost.then_some(("âœ“", MINT)),
                            false,
                        ) {
                            self.set_topmost(!self.cfg.topmost);
                            close = true;
                        }

                        if menu_row(
                            ui,
                            "Klik tembus jendela",
                            Some(("Ctrl+Alt+T", DIM)),
                            false,
                        ) {
                            self.cfg.click_through = !self.cfg.click_through;
                            hit::set_passthrough(self.cfg.click_through);
                            self.cfg.save();
                            close = true;
                        }
                        // Sumber pemutar: hanya sesi yang sedang membawa lagu.
                        let live = self.sessions.load_full();
                        if !live.is_empty() {
                            menu_sep(ui);
                            let auto = self.cfg.source_app.is_none();
                            if menu_row(
                                ui,
                                "Sumber pemutar: Otomatis",
                                auto.then_some(("âœ“", MINT)),
                                false,
                            ) {
                                self.set_source(None);
                                close = true;
                            }
                            for s in live.iter() {
                                let sel = self
                                    .cfg
                                    .source_app
                                    .as_deref()
                                    .is_some_and(|a| a.eq_ignore_ascii_case(&s.app_id));
                                let label = app_label(&s.app_id);
                                let hint = if s.playing { "â–¶" } else { "â¸" };
                                let hint = (hint, if sel { MINT } else { DIM });
                                if menu_row(ui, &label, Some(hint), false) {
                                    self.set_source(Some(s.app_id.clone()));
                                    close = true;
                                }
                            }
                        }
                        // Tombol dulu; transliterasi belum ada sumbernya.
                        let roman_hint = if self.cfg.romanize {
                            ("âœ“", MINT)
                        } else {
                            ("R", DIM)
                        };
                        if menu_row(ui, "Romanisasi lirik", Some(roman_hint), false) {
                            self.set_romanize(ctx, !self.cfg.romanize);
                            close = true;
                        }
                        if menu_row(
                            ui,
                            "Mode karaoke",
                            self.cfg.karaoke.then_some(("âœ“", MINT)),
                            false,
                        ) {
                            self.cfg.karaoke = !self.cfg.karaoke;
                            self.cfg.save();
                            close = true;
                        }
                        menu_sep(ui);

                        if menu_row(ui, "Perbesar font", Some(("Ctrl+=", DIM)), false) {
                            self.bump_font(2.0);
                            close = true;
                        }
                        if menu_row(ui, "Perkecil font", Some(("Ctrl+-", DIM)), false) {
                            self.bump_font(-2.0);
                            close = true;
                        }
                        // Pilihan warna/font/baris dibuka sebagai submenu, bukan
                        // diputar satu per satu.
                        let sub = self.menu_sub;
                        let hex = self.cfg.text_color.trim_start_matches('#').to_string();
                        let hex_color = config::parse_hex(&self.cfg.text_color).unwrap_or(MINT);
                        if menu_row(ui, "Warna teks", Some((&hex, hex_color)), false) {
                            self.menu_sub = if sub == Some(MenuSub::Color) {
                                None
                            } else {
                                Some(MenuSub::Color)
                            };
                        }
                        if sub == Some(MenuSub::Color) {
                            for (name, value) in PALETTE {
                                let hint = (value, config::parse_hex(value).unwrap_or(DIM));
                                if menu_row(ui, &format!("    {name}"), Some(hint), false) {
                                    self.cfg.text_color = value.to_string();
                                    self.cfg.save();
                                    close = true;
                                }
                            }
                        }
                        let font_name = self.cfg.font.clone();
                        if menu_row(ui, "Font lirik", Some((&font_name, DIM)), false) {
                            self.menu_sub = if sub == Some(MenuSub::Font) {
                                None
                            } else {
                                Some(MenuSub::Font)
                            };
                        }
                        if sub == Some(MenuSub::Font) {
                            for &(name, _) in FONTS {
                                if menu_row(ui, &format!("    {name}"), None, false) {
                                    self.cfg.font = name.to_string();
                                    load_fonts(ctx, name);
                                    self.cfg.save();
                                    close = true;
                                }
                            }
                        }
                        let rows = format!("{} â€º", self.cfg.lines_shown.clamp(1, 3));
                        if menu_row(ui, "Jumlah baris", Some((&rows, DIM)), false) {
                            self.menu_sub = if sub == Some(MenuSub::Rows) {
                                None
                            } else {
                                Some(MenuSub::Rows)
                            };
                        }
                        if sub == Some(MenuSub::Rows) {
                            for n in 1..=3u8 {
                                let hint = format!("{n} baris");
                                if menu_row(ui, &format!("    {hint}"), None, false) {
                                    self.cfg.lines_shown = n;
                                    self.cfg.save();
                                    close = true;
                                }
                            }
                        }
                        if menu_row(
                            ui,
                            "Latar teks",
                            self.cfg.backdrop.then_some(("âœ“", MINT)),
                            false,
                        ) {
                            self.cfg.backdrop = !self.cfg.backdrop;
                            self.cfg.save();
                            close = true;
                        }
                        // Slider opasitas background panel utama.
                        {
                            let w = ui.available_width();
                            let (hdr, _) =
                                ui.allocate_exact_size(egui::vec2(w, 22.0), egui::Sense::hover());
                            ui.painter().text(
                                hdr.left_center() + egui::vec2(12.0, 0.0),
                                Align2::LEFT_CENTER,
                                "Opasitas latar",
                                FontId::proportional(13.0),
                                FG,
                            );
                            let pct = format!(
                                "{:.0}%",
                                self.cfg.bg_opacity.clamp(0.1, 1.0) * 100.0
                            );
                            ui.painter().text(
                                hdr.right_center() - egui::vec2(12.0, 0.0),
                                Align2::RIGHT_CENTER,
                                pct,
                                FontId::proportional(12.0),
                                MINT,
                            );
                            let (srect, sresp) = ui.allocate_exact_size(
                                egui::vec2(w, 22.0),
                                egui::Sense::click_and_drag(),
                            );
                            let track = egui::Rect::from_min_max(
                                egui::pos2(srect.left() + 14.0, srect.center().y - 2.5),
                                egui::pos2(srect.right() - 14.0, srect.center().y + 2.5),
                            );
                            if sresp.dragged() || sresp.clicked() {
                                if let Some(pos) = sresp.interact_pointer_pos() {
                                    let t = ((pos.x - track.left()) / track.width())
                                        .clamp(0.0, 1.0);
                                    self.cfg.bg_opacity = 0.1 + t * 0.9;
                                }
                            }
                            if sresp.drag_stopped() || sresp.clicked() {
                                self.cfg.save();
                            }
                            let frac = ((self.cfg.bg_opacity - 0.1) / 0.9).clamp(0.0, 1.0);
                            let fill_w = track.width() * frac;
                            let painter = ui.painter();
                            painter.rect_filled(track, 2.5, PANEL_LINE);
                            painter.rect_filled(
                                egui::Rect::from_min_size(
                                    track.min,
                                    egui::vec2(fill_w, track.height()),
                                ),
                                2.5,
                                MINT,
                            );
                            let knob = egui::pos2(track.left() + fill_w, track.center().y);
                            painter.circle_filled(
                                knob,
                                if sresp.hovered() || sresp.dragged() { 6.5 } else { 5.5 },
                                MINT,
                            );
                        }
                        if menu_row(
                            ui,
                            "Sembunyikan saat jeda",
                            self.cfg.hide_paused.then_some(("âœ“", MINT)),
                            false,
                        ) {
                            self.cfg.hide_paused = !self.cfg.hide_paused;
                            self.cfg.save();
                            close = true;
                        }
                        if menu_row(
                            ui,
                            "Game mode",
                            self.cfg.game_mode.then_some(("âœ“", MINT)),
                            false,
                        ) {
                            self.cfg.game_mode = !self.cfg.game_mode;
                            if !self.cfg.game_mode {
                                self.game_detected = false;
                            }
                            self.cfg.save();
                            close = true;
                        }
                        if menu_row(
                            ui,
                            "Tutup ke tray",
                            self.cfg.close_to_tray.then_some(("âœ“", MINT)),
                            false,
                        ) {
                            self.cfg.close_to_tray = !self.cfg.close_to_tray;
                            self.cfg.save();
                            close = true;
                        }
                        menu_sep(ui);

                        let manual_hint = self
                            .current
                            .as_ref()
                            .is_some_and(lyrics::manual_exists)
                            .then_some(("manual", MINT));
                        if menu_row(ui, "Edit lirikâ€¦", manual_hint, false) {
                            self.open_editor();
                            close = true;
                        }
                        if menu_row(ui, "Reload lirik", None, false) {
                            self.reload_lyrics();
                            close = true;
                        }
                        let (cache_n, cache_b) = lyrics::cache_stats();
                        let cache_hint = format!("{cache_n} file Â· {} KB", cache_b / 1024);
                        let clear_armed = self
                            .clear_armed
                            .is_some_and(|t| t.elapsed() < Duration::from_secs(4));
                        if !clear_armed {
                            self.clear_armed = None;
                        }
                        if clear_armed {
                            if menu_row(
                                ui,
                                "Yakin? Bersihkan cache",
                                Some(("klik lagi", DANGER)),
                                true,
                            ) {
                                self.clear_armed = None;
                                self.clear_lyrics_cache(ctx);
                                close = true;
                            }
                        } else if menu_row(
                            ui,
                            "Bersihkan cache lirik",
                            Some((&cache_hint, DIM)),
                            false,
                        ) {
                            self.clear_armed = Some(Instant::now());
                        }
                        if menu_row(ui, "Ekspor backupâ€¦", None, false) {
                            self.export_backup_dialog();
                            close = true;
                        }
                        let import_armed = self
                            .import_armed
                            .as_ref()
                            .is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(8));
                        if !import_armed {
                            self.import_armed = None;
                        }
                        if import_armed {
                            if menu_row(
                                ui,
                                "Yakin? Impor backup",
                                Some(("klik lagi", DANGER)),
                                true,
                            ) {
                                if let Some((_, backup)) = self.import_armed.take() {
                                    self.apply_import(ctx, backup);
                                }
                                close = true;
                            }
                        } else if menu_row(ui, "Impor backupâ€¦", None, false) {
                            self.arm_import_dialog();
                            close = true;
                        }
                        if menu_row(ui, "Ambil ulang: Boidu", None, false) {
                            self.refetch_from(ctx, "boidu");
                            close = true;
                        }
                        if menu_row(ui, "Ambil ulang: AMLL", None, false) {
                            self.refetch_from(ctx, "amll");
                            close = true;
                        }
                        if menu_row(ui, "Ambil ulang: LRCLIB", None, false) {
                            self.refetch_from(ctx, "lrclib");
                            close = true;
                        }
                        if menu_row(ui, "Cari di LRCLIB", None, false) {
                            if let Some(k) = self.current.as_ref() {
                                let q = format!("{} {}", k.title, k.artist)
                                    .replace(' ', "+")
                                    .replace('&', "%26");
                                let url = format!("https://lrclib.net/search?q={q}");
                                let _ = std::process::Command::new("cmd")
                                    .args(["/C", "start", "", &url])
                                    .spawn();
                            }
                            close = true;
                        }
                        let off = format!("{:+.1} dtk", self.cfg.offset_ms as f32 / 1000.0);
                        if menu_row(ui, "Reset offset lagu ini", Some((&off, DIM)), false) {
                            self.reset_offset();
                            close = true;
                        }
                        if menu_row(ui, "Sembunyikan sampai ganti lagu", None, false) {
                            self.hidden = true;
                            self.hide_until_change = true;
                            close = true;
                        }
                        let state = self.update.clone();
                        match state {
                            UpdateState::Available(rel) => {
                                let label = format!("Perbarui ke v{}", rel.version);
                                if menu_row(ui, &label, Some(("baru", MINT)), false) {
                                    self.update = UpdateState::Downloading;
                                    update::spawn_download(
                                        self.update_tx.clone(),
                                        ctx.clone(),
                                        rel,
                                    );
                                }
                            }
                            UpdateState::Downloading => menu_busy(ui, "Mengunduh updateâ€¦"),
                            UpdateState::Checking => menu_busy(ui, "Mengecek pembaruanâ€¦"),
                            _ => {
                                let cur = format!("v{}", update::VERSION);
                                if menu_row(ui, "Cek pembaruan", Some((&cur, DIM)), false) {
                                    self.update = UpdateState::Checking;
                                    self.update_manual = true;
                                    update::spawn_check(
                                        self.update_tx.clone(),
                                        ctx.clone(),
                                        Duration::from_millis(800),
                                    );
                                }
                            }
                        }
                        menu_sep(ui);

                        if menu_row(ui, "Keluar", None, true) {
                            quit = true;
                            close = true;
                        }
                        menu_info(ui, &format!("Floating Lyrics v{}", update::VERSION));
                            });
                        // Window pas dengan isi: tinggi konten penuh (bukan
                        // tinggi viewport yang terpotong max_height), supaya
                        // menu membesar sampai batas layar.
                        content_h = inner.content_size.y + 16.0;
                    });
            },
        );
        if quit {
            self.quit = true;
        }
        if content_h > 0.0 {
            self.menu_h = content_h;
        }
        if close {
            self.menu = None;
            self.menu_sub = None;
            self.menu_frames = 0;
            self.clear_armed = None;
        }
    }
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
        if self.fit_key != fit_key && self.current.is_some() {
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
            ui.scope(|ui| {
                ui.set_clip_rect(panel_rect);
                ui.set_opacity(chrome);
                self.chrome_ui(ui, &ctx, panel_rect);
            });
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
