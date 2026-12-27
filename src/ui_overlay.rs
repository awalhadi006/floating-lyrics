use super::*;

/// Pecah teks jadi token yang bisa dibungkus: kata (spasi ikut di belakang)
/// untuk teks Latin, atau per karakter untuk CJK tanpa spasi.
pub(super) fn split_tokens(text: &str) -> Vec<String> {
    if text.split_whitespace().count() <= 1 {
        text.chars().map(|c| c.to_string()).collect()
    } else {
        text.split_inclusive(' ').map(|s| s.to_string()).collect()
    }
}

pub(super) fn measure_w(ctx: &egui::Context, text: &str, font: FontId) -> f32 {
    ctx.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x)
}

/// Greedy wrap: kembalikan indeks awal tiap baris baru (tanpa batas jumlah
/// baris) supaya teks tetap utuh saat window sempit.
pub(super) fn wrap_breaks(tokens: &[String], max_w: f32, font: FontId, ctx: &egui::Context) -> Vec<usize> {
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
pub(super) fn join_lines(tokens: &[String], breaks: &[usize]) -> Vec<String> {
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
pub(super) fn wrap_word_groups(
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
pub(super) fn active_word_wipe(words: &[Word], pos: Duration) -> Option<(usize, f32)> {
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
/// Ikon kaca pembesar dengan tanda silang di dalamnya, diskalakan bebas.
pub(super) fn paint_search_off(painter: &egui::Painter, center: egui::Pos2, size: f32, color: Color32) {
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
/// Lirik ber-timestamp kata (TTML/KPOE) sehingga sorotan per kata bisa jalan.
pub(super) fn has_word_timing(lookup: &Lookup) -> bool {
    matches!(lookup, Lookup::Found(l) if l.lines.iter().any(|ln| !ln.words.is_empty()))
}
/// Jumlah slot lirik: 3 sebelum & 3 sesudah baris aktif.
pub(super) const SLOTS: usize = 7;
pub(super) const CENTER: usize = SLOTS / 2;

/// Skala font per jarak dari baris aktif.
pub(super) fn slot_scale(dist: usize) -> f32 {
    match dist {
        0 => 1.0,
        1 => 0.68,
        2 => 0.56,
        _ => 0.46,
    }
}

/// Hasil bungkus satu slot lirik. Dihitung ulang hanya saat teks, ukuran, atau
/// lebar berubah supaya tiap frame tidak mengukur teks yang sama berulang.
pub(super) struct WrapCache {
    pub(super) text: String,
    pub(super) size_bits: u32,
    pub(super) max_w_bits: u32,
    pub(super) lines: Vec<String>,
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
    pub(super) fn update(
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
impl App {
    pub(super) fn draw_text(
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

    pub(super) fn draw_text_anchor(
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
    pub(super) fn draw_text_clipped(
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
    pub(super) fn draw_word_karaoke(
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
    pub(super) fn draw_backdrop(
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
    pub(super) fn draw_dots(&self, ui: &egui::Ui, center: egui::Pos2, size: f32, color: Color32) {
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

    pub(super) fn draw_text_wrapped(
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
pub(super) fn wrap_text_lines(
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
    pub(super) fn lyrics_ui(&mut self, ui: &mut egui::Ui, rect: egui::Rect, chrome: f32, fade: f32) {
        if rect.height() < 10.0 {
            return;
        }
        let op = (self.cfg.opacity * fade).clamp(0.0, 1.0);
        let accent = self.cover_accent_color().unwrap_or_else(|| self.cfg.color());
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
        // Bilah: satu slot aktif saja, tanpa baris berikutnya.
        let karaoke = self.cfg.karaoke || self.cfg.bar_mode;
        let slots: Vec<usize> = if self.cfg.bar_mode {
            vec![CENTER]
        } else if karaoke {
            // Karaoke: hanya baris sekarang dan baris berikutnya.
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
            // Bilah tinggi tetap: baris aktif dikecilkan sampai muat satu
            // baris, bukan dibungkus ke baris kedua yang terpotong.
            if self.cfg.bar_mode && k == CENTER && !self.shown_disp[k].is_empty() {
                let font = FontId::new(sizes[k], egui::FontFamily::Name(BOLD.into()));
                let w = measure_w(ui.ctx(), &self.shown_disp[k], font);
                sizes[k] = bar_font_size(sizes[k], w, max_w);
            }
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
        // Bilah mengabaikan cadangan header/footer (chrome tidak digambar).
        let (area_top, area_bottom) = if self.cfg.bar_mode {
            (rect.top(), rect.bottom())
        } else {
            (rect.top() + HEADER_H, rect.bottom() - FOOTER_H)
        };
        let mut y = (area_top + area_bottom) * 0.5 - total * 0.5 + self.scroll_y;
        let lyrics_clip = if self.cfg.bar_mode {
            rect
        } else {
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.top() + HEADER_H * chrome),
                egui::pos2(rect.right(), rect.bottom() - FOOTER_H * chrome),
            )
        };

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
    pub(super) fn notfound_panel(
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

    pub(super) fn panel_button(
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

}
