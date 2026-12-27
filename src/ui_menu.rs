use super::*;
use super::ui_overlay::has_word_timing;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Icon {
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
pub(super) fn paint_icon(painter: &egui::Painter, rect: egui::Rect, icon: Icon, color: Color32) {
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
pub(super) fn offset_btn(ui: &mut egui::Ui, rect: egui::Rect, label: &str, tip: &str) -> bool {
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
pub(super) fn transport_btn(ui: &mut egui::Ui, rect: egui::Rect, id: &str, icon: Icon, tip: &str) -> bool {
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
pub(super) fn toggle_chip(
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
pub(super) fn menu_row(ui: &mut egui::Ui, label: &str, hint: Option<(&str, Color32)>, danger: bool) -> bool {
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
pub(super) fn menu_busy(ui: &mut egui::Ui, label: &str) {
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
pub(super) fn menu_info(ui: &mut egui::Ui, text: &str) {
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
pub(super) fn menu_sep(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 6.0), egui::Sense::hover());
    ui.painter().hline(
        (rect.left() + 6.0)..=(rect.right() - 6.0),
        rect.center().y,
        egui::Stroke::new(1.0, MENU_LINE),
    );
}
impl App {
    /// Tombol 34x34 ala mockup: ikon digambar manual karena font yang dimuat
    /// tidak punya glyph panah/titik yang bisa diandalkan.
    pub(super) fn chrome_button(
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
    pub(super) fn drag_window(&mut self, ctx: &egui::Context, resp: &egui::Response) {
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

    pub(super) fn header_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: egui::Rect) {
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

        // Sampul album bila sesi menyediakan; tanpa sampul ikon not (mint).
        let thumb_sz = 36.0;
        let leading_w = if self.cover_tex.is_some() {
            thumb_sz
        } else {
            icon_sz
        };
        if let Some(tex) = &self.cover_tex {
            let r = egui::Rect::from_center_size(
                egui::pos2(left + thumb_sz * 0.5, cy),
                egui::vec2(thumb_sz, thumb_sz),
            );
            painter.image(
                tex.id(),
                r,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            painter.rect_stroke(r, 8.0, egui::Stroke::new(1.0, PANEL_LINE), egui::StrokeKind::Inside);
        } else {
            let icon_r = egui::Rect::from_center_size(
                egui::pos2(left + icon_sz * 0.5, cy),
                egui::vec2(icon_sz, icon_sz),
            );
            paint_icon(&painter, icon_r, Icon::MusicNote, MINT);
        }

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
        let title_x0 = left + leading_w + 8.0;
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

    pub(super) fn footer_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: egui::Rect) {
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
            self.cover_accent_color().unwrap_or(MINT),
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

    pub(super) fn mmss(d: Duration) -> String {
        let s = d.as_secs();
        format!("{:02}:{:02}", s / 60, s % 60)
    }

    pub(super) fn chrome_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: egui::Rect) {
        let header = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), HEADER_H));
        let footer = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.bottom() - FOOTER_H),
            egui::vec2(rect.width(), FOOTER_H),
        );
        self.header_ui(ui, ctx, header);
        self.footer_ui(ui, ctx, footer);
    }

    pub(super) fn toggle_clear(&mut self) {
        self.cfg.clear_mode = !self.cfg.clear_mode;
        self.cfg.save();
    }

}
impl App {
    pub(super) fn context_menu(&mut self, ctx: &egui::Context) {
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
                        let bar_hint = if self.cfg.bar_mode {
                            ("âœ“", MINT)
                        } else {
                            ("B", DIM)
                        };
                        if menu_row(ui, "Mode bilah", Some(bar_hint), false) {
                            let on = !self.cfg.bar_mode;
                            self.set_bar_mode(ctx, on);
                            close = true;
                        }
                        // Preset adalah kombinasi setelan; tidak ada field
                        // sendiri. Submenu mengikuti pola Warna/Font/Baris.
                        let preset_active = config::Preset::active(&self.cfg);
                        let preset_hint = preset_active
                            .map(|p| p.label())
                            .unwrap_or("—");
                        if menu_row(ui, "Preset tampilan", Some((preset_hint, DIM)), false) {
                            self.menu_sub = if self.menu_sub == Some(MenuSub::Preset) {
                                None
                            } else {
                                Some(MenuSub::Preset)
                            };
                        }
                        if self.menu_sub == Some(MenuSub::Preset) {
                            for p in [
                                config::Preset::Fokus,
                                config::Preset::Kerja,
                                config::Preset::Santai,
                            ] {
                                let hint = (preset_active == Some(p)).then_some(("✓", MINT));
                                if menu_row(ui, &format!("    {}", p.label()), hint, false) {
                                    // Preset berlaku untuk window biasa;
                                    // bilah dikembalikan ke geometri semula.
                                    if self.cfg.bar_mode {
                                        self.set_bar_mode(ctx, false);
                                    }
                                    p.apply(&mut self.cfg);
                                    self.cfg.save();
                                    close = true;
                                }
                            }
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
                        let cover_hint = if self.cfg.cover_accent {
                            ("âœ“", MINT)
                        } else {
                            ("—", DIM)
                        };
                        if menu_row(ui, "Warna aksen dari sampul", Some(cover_hint), false) {
                            self.cfg.cover_accent = !self.cfg.cover_accent;
                            self.cfg.save();
                            close = true;
                        }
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
