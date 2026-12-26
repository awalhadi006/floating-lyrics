use super::*;
use super::ui_menu::{Icon, paint_icon};
use super::ui_search::pill;

/// Jendela "Sinkronkan Lirik": stempel baris teks biasa mengikuti lagu.
pub(super) struct SyncWin {
    pub(super) open: bool,
    pub(super) lines: Vec<String>,
    pub(super) stamps: Vec<Option<Duration>>,
    /// Indeks baris yang menunggu stempel berikutnya.
    pub(super) next: usize,
    pub(super) placed: bool,
    pub(super) track: Option<TrackKey>,
    pub(super) title: String,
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

pub(super) fn lrc_stamp(at: Duration) -> String {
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
pub(super) fn lrc_from_stamps(lines: &[String], stamps: &[Option<Duration>]) -> String {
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
pub(super) fn calibrate_offset(now_ms: i64, at_ms: i64) -> i64 {
    (at_ms - now_ms).clamp(-30_000, 30_000)
}
impl App {
    /// Buka jendela sinkron untuk lirik teks biasa.
    pub(super) fn open_sync(&mut self, plain: &str) {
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
    pub(super) fn save_sync(&mut self) {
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
    pub(super) fn sync_window(&mut self, ctx: &egui::Context) {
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

}
