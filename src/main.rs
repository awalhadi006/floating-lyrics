mod config;
mod hit;
mod lyrics;
mod media;
mod sync;

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use config::Config;
use egui::{Align2, Color32, FontId};
use lyrics::{clean_title, fetch_lyrics, Lyrics, TrackKey};
use media::{Command, Snapshot};
use sync::PlayClock;

const TOOLBAR_H: f32 = 32.0;
const OUTLINE: [(f32, f32); 8] = [
    (-1.5, 0.0),
    (1.5, 0.0),
    (0.0, -1.5),
    (0.0, 1.5),
    (-1.5, -1.5),
    (1.5, -1.5),
    (-1.5, 1.5),
    (1.5, 1.5),
];

fn main() -> eframe::Result {
    let cfg = Config::load();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Floating Lyrics")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(false)
            .with_inner_size([cfg.width, cfg.height])
            .with_position([cfg.pos.0, cfg.pos.1]),
        ..Default::default()
    };
    let start = cfg.clone();
    eframe::run_native(
        "floating-lyrics",
        options,
        Box::new(move |cc| {
            hit::install(cc);
            load_fonts(&cc.egui_ctx);
            hit::set_passthrough(start.click_through);
            Ok(Box::new(App::new(start)))
        }),
    )
}

fn load_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut added = false;
    for path in [
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "C:\\Windows\\Fonts\\malgun.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            let name = path.rsplit('\\').next().unwrap_or("font").to_string();
            fonts
                .font_data
                .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push(name);
            added = true;
        }
    }
    if added {
        ctx.set_fonts(fonts);
    }
}

struct App {
    cfg: Config,
    clock: PlayClock,
    snap: Snapshot,
    rx: Receiver<Snapshot>,
    cmd_tx: Sender<Command>,
    lyrics: Arc<ArcSwap<Option<Lyrics>>>,
    current: Option<TrackKey>,
    hidden: bool,
    menu: Option<egui::Pos2>,
}

impl App {
    fn new(cfg: Config) -> Self {
        let (snap_tx, snap_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        media::spawn(snap_tx, cmd_rx, cfg.apps.clone());
        Self {
            cfg,
            clock: PlayClock::new(),
            snap: Snapshot::none(),
            rx: snap_rx,
            cmd_tx,
            lyrics: Arc::new(ArcSwap::from_pointee(None)),
            current: None,
            hidden: false,
            menu: None,
        }
    }

    fn on_snapshot(&mut self, ctx: &egui::Context, s: Snapshot) {
        let key = if s.has_track() {
            let (title, artist) = clean_title(&s.title);
            let artist = if s.artist.is_empty() {
                artist.unwrap_or_default()
            } else {
                s.artist.clone()
            };
            Some(TrackKey {
                title,
                artist,
                album: s.album.clone(),
                duration_s: s.duration.map(|d| d.as_secs()),
            })
        } else {
            None
        };

        if key != self.current {
            self.current = key.clone();
            self.clock.reset();
            self.hidden = false;
            self.lyrics.store(Arc::new(None));
            if let Some(key) = key {
                let slot = self.lyrics.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let got = fetch_lyrics(&key);
                    slot.store(Arc::new(got));
                    ctx.request_repaint();
                });
            }
        }

        self.clock
            .reanchor(s.position, s.staleness, s.playing, Instant::now());
        self.snap = s;
    }

    fn position(&self) -> Duration {
        let raw = self.clock.now(Instant::now()).as_millis() as i64 + self.cfg.offset_ms;
        Duration::from_millis(raw.max(0) as u64)
    }

    fn bump_offset(&mut self, delta: i64) {
        self.cfg.offset_ms = (self.cfg.offset_ms + delta).clamp(-30_000, 30_000);
        self.cfg.save();
    }

    fn bump_font(&mut self, delta: f32) {
        self.cfg.font_size = (self.cfg.font_size + delta).clamp(16.0, 96.0);
        self.cfg.save();
    }

    fn cycle_color(&mut self) {
        const PALETTE: [&str; 6] = ["#FFD84A", "#FFFFFF", "#5BE7FF", "#7DFF8A", "#FF8AC8", "#FFA24A"];
        let idx = PALETTE
            .iter()
            .position(|c| *c == self.cfg.text_color)
            .unwrap_or(0);
        self.cfg.text_color = PALETTE[(idx + 1) % PALETTE.len()].to_string();
        self.cfg.save();
    }

    fn reload_lyrics(&mut self) {
        if let Some(key) = self.current.clone() {
            let _ = std::fs::remove_file(lyrics::cache_path(&key));
        }
        self.current = None;
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let small = |ui: &mut egui::Ui, label: &str| {
                ui.add(egui::Button::new(label).min_size(egui::vec2(26.0, 24.0)))
                    .clicked()
            };

            if small(ui, "⏮") {
                let _ = self.cmd_tx.send(Command::Prev);
            }
            let icon = if self.snap.playing { "⏸" } else { "▶" };
            if small(ui, icon) {
                let _ = self.cmd_tx.send(Command::Toggle);
            }
            if small(ui, "⏭") {
                let _ = self.cmd_tx.send(Command::Next);
            }
            if small(ui, "⏩") {
                let _ = self.cmd_tx.send(Command::Forward10);
            }
            if small(ui, "⟳") {
                self.reload_lyrics();
            }
            if small(ui, "▲") {
                self.bump_offset(100);
            }
            if small(ui, "▼") {
                self.bump_offset(-100);
            }
            if small(ui, "A+") {
                self.bump_font(2.0);
            }
            if small(ui, "A-") {
                self.bump_font(-2.0);
            }
            if small(ui, "●") {
                self.cycle_color();
            }

            let drag_w = (ui.available_width() - 86.0).max(0.0);
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(drag_w, 24.0), egui::Sense::drag());
            if resp.drag_started() || (resp.is_pointer_button_down_on() && resp.hovered()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            let _ = rect;

            if small(ui, "–") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            if small(ui, "□") {
                let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
            }
            if small(ui, "✕") {
                if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
                    self.cfg.pos = (r.min.x, r.min.y);
                    self.cfg.width = r.width();
                    self.cfg.height = r.height();
                }
                self.cfg.save();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn draw_text(&self, ui: &egui::Ui, center: egui::Pos2, size: f32, text: &str, color: Color32) {
        let painter = ui.painter();
        let font = FontId::proportional(size);
        for (dx, dy) in OUTLINE {
            painter.text(
                center + egui::vec2(dx, dy),
                Align2::CENTER_CENTER,
                text,
                font.clone(),
                Color32::BLACK,
            );
        }
        painter.text(center, Align2::CENTER_CENTER, text, font, color);
    }

    fn lyrics_ui(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        if rect.height() < 10.0 {
            return;
        }
        let base = self.cfg.color();
        let op = self.cfg.opacity.clamp(0.1, 1.0);
        let color = Color32::from_rgba_unmultiplied(
            base.r(),
            base.g(),
            base.b(),
            (255.0 * op) as u8,
        );

        let guard = self.lyrics.load();
        let loaded: Option<&Lyrics> = guard.as_ref().as_ref();
        let line = loaded.and_then(|l| l.line_at(self.position()));

        let (cur, next) = match line {
            Some((_, cur, next)) => (Some(cur.to_string()), next.map(str::to_string)),
            None => (None, None),
        };

        let (cur, next) = match cur {
            Some(c) => (c, next),
            None => {
                let fallback = if self.snap.has_track() {
                    let artist = if self.snap.artist.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", self.snap.artist)
                    };
                    format!("♪ {}{}", self.current.as_ref().map(|k| k.title.clone()).unwrap_or_default(), artist)
                } else {
                    "♪ waiting for media…".to_string()
                };
                (fallback, None)
            }
        };

        let max_w = (rect.width() - 24.0).max(40.0);
        let mut size = self.cfg.font_size;
        while size > 24.0
            && ui.ctx().fonts_mut(|f| {
                f.layout_no_wrap(cur.clone(), FontId::proportional(size), color)
                    .size()
                    .x
            }) > max_w
        {
            size -= 2.0;
        }

        let two = self.cfg.lines_shown > 1 && next.is_some();
        let line_h = size * 1.15;
        let center = rect.center();
        let first_y = if two { center.y - line_h * 0.5 } else { center.y };

        self.draw_text(ui, egui::pos2(center.x, first_y), size, &cur, color);
        if two {
            if let Some(n) = next {
                let dim = Color32::from_rgba_unmultiplied(
                    color.r(),
                    color.g(),
                    color.b(),
                    (color.a() as f32 * 0.75) as u8,
                );
                self.draw_text(ui, egui::pos2(center.x, first_y + line_h), size, &n, dim);
            }
        }
    }

    fn context_menu(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.secondary_clicked()) {
            self.menu = ctx.input(|i| i.pointer.interact_pos());
            if self.menu.is_some() {
                hit::set_passthrough(false);
            }
        }
        let Some(pos) = self.menu else { return };

        egui::Area::new(egui::Id::unique("ctx-menu"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(190.0);
                    let ct = if self.cfg.click_through {
                        "Click-through: ON"
                    } else {
                        "Click-through: OFF"
                    };
                    if ui.button(ct).clicked() {
                        self.cfg.click_through = !self.cfg.click_through;
                        hit::set_passthrough(self.cfg.click_through);
                        self.cfg.save();
                        self.menu = None;
                    }
                    let lines = if self.cfg.lines_shown > 1 {
                        "Lines: 2"
                    } else {
                        "Lines: 1"
                    };
                    if ui.button(lines).clicked() {
                        self.cfg.lines_shown = if self.cfg.lines_shown > 1 { 1 } else { 2 };
                        self.cfg.save();
                        self.menu = None;
                    }
                    if ui.button("Reload lyrics").clicked() {
                        self.reload_lyrics();
                        self.menu = None;
                    }
                    if ui.button("Search on LRCLIB").clicked() {
                        if let Some(k) = self.current.as_ref() {
                            let q = format!("{} {}", k.title, k.artist)
                                .replace(' ', "+")
                                .replace('&', "%26");
                            let url = format!("https://lrclib.net/search?q={q}");
                            let _ = std::process::Command::new("cmd")
                                .args(["/C", "start", "", &url])
                                .spawn();
                        }
                        self.menu = None;
                    }
                    if ui.button("Reset offset").clicked() {
                        self.cfg.offset_ms = 0;
                        self.cfg.save();
                        self.menu = None;
                    }
                    if ui.button("Hide until next track").clicked() {
                        self.hidden = true;
                        self.menu = None;
                    }
                    if ui.button("Quit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });

        if ctx.input(|i| i.pointer.primary_clicked()) {
            self.menu = None;
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        while let Ok(s) = self.rx.try_recv() {
            self.on_snapshot(&ctx, s);
        }
        hit::set_toolbar_height(TOOLBAR_H as i32);
        // Menu terbuka = jendela harus menerima klik walau click-through aktif.
        hit::set_passthrough(self.cfg.click_through && self.menu.is_none());

        // Simpan geometri di memori tiap frame; ditulis ke disk saat app ditutup
        // (Drop), supaya quit lewat menu ikut tersimpan.
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
            if !minimized && r.min.x > -10_000.0 {
                self.cfg.pos = (r.min.x, r.min.y);
                self.cfg.width = r.width();
                self.cfg.height = r.height();
            }
        }

        if !self.hidden {
            let alpha =
                (self.cfg.background_alpha.clamp(0.0, 1.0) * self.cfg.opacity.clamp(0.1, 1.0) * 255.0)
                    as u8;
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::from_black_alpha(alpha)))
                .show(ui, |ui| {
                    self.toolbar(ui, &ctx);
                    self.lyrics_ui(ui);
                });
            self.context_menu(&ctx);
        }

        let wait = if self.snap.playing { 16 } else { 250 };
        ctx.request_repaint_after(Duration::from_millis(wait));
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.cfg.save();
    }
}
