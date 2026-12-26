use super::*;
use super::ui_menu::{Icon, paint_icon};
use super::ui_search::pill;

/// Jendela "Edit Lirik": sunting LRC/teks lalu simpan sebagai lirik manual.
pub(super) struct EditorWin {
    pub(super) open: bool,
    pub(super) text: String,
    /// Isi awal saat editor dibuka; pembanding untuk status belum disimpan.
    pub(super) baseline: String,
    pub(super) track: Option<TrackKey>,
    pub(super) title: String,
    pub(super) placed: bool,
    pub(super) dirty: bool,
    /// Kapan terakhir teks berubah; draft ditulis setelah jeda 800 ms.
    pub(super) draft_at: Option<Instant>,
    /// Ketukan pertama Esc/âœ• saat ada perubahan belum disimpan.
    pub(super) close_armed_at: Option<Instant>,
    pub(super) error: Option<String>,
    /// Teks biasa (tanpa timestamp) siap dikirim ke Tap Sinkron.
    pub(super) offer_sync: bool,
    pub(super) focus: bool,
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

/// Isi awal editor: lirik aktif dikembalikan ke bentuk LRC.
pub(super) fn lyrics_to_lrc(l: &Lyrics) -> String {
    l.lines
        .iter()
        .map(|ln| format!("{}{}", lrc_stamp(ln.at), ln.text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Baris teks biasa untuk Tap Sinkron; timestamp LRC yang tertinggal dibuang.
pub(super) fn editor_plain_lines(text: &str) -> Vec<String> {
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

pub(super) fn track_label(k: &TrackKey) -> String {
    if k.artist.is_empty() {
        k.title.clone()
    } else {
        format!("{} â€” {}", k.title, k.artist)
    }
}
impl App {
    /// Buka editor lirik untuk lagu aktif; draft tersimpan diprioritaskan.
    pub(super) fn open_editor(&mut self) {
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

    pub(super) fn save_editor(&mut self, ctx: &egui::Context) {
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

    pub(super) fn send_editor_to_sync(&mut self) {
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

    pub(super) fn close_editor_cancel(&mut self) {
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
    pub(super) fn remove_manual_lyrics(&mut self, ctx: &egui::Context) {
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
    pub(super) fn restore_auto_lyrics(&mut self, ctx: &egui::Context) {
        let Some(key) = self.current.clone() else {
            return;
        };
        lyrics::clear_manual(&key);
        self.manual = false;
        self.toast = Some(("kembali ke lirik otomatis".into(), Instant::now(), 1.8));
        self.retry_lookup(ctx);
    }

    /// Jendela "Edit Lirik": sunting LRC/teks lalu simpan sebagai lirik manual.
    pub(super) fn editor_window(&mut self, ctx: &egui::Context) {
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

}
