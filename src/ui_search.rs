use super::*;
use super::ui_menu::{Icon, paint_icon};

/// Hasil pencarian manual dari satu sumber, dengan skor kecocokan.
#[derive(Clone)]
pub(super) struct SearchHit {
    pub(super) rec: Record,
    pub(super) source: String,
    pub(super) score: f32,
}

/// Status pratinjau lirik untuk hasil remote (NetEase/QQ/AMLL) yang liriknya
/// belum ikut di data pencarian.
#[derive(Clone)]
pub(super) enum PreviewState {
    Loading,
    Ready {
        lrc: String,
        lines: Vec<(String, String)>,
    },
    Unavailable,
}

/// Hasil remote yang liriknya perlu diambil terpisah untuk pratinjau/pemakaian.
pub(super) fn remote_needs_preview(rec: &Record) -> bool {
    rec.synced().is_none()
        && (rec.amll_id.is_some()
            || rec.qq_mid.is_some()
            || rec.netease_id.is_some()
            || rec.yt_video_id.is_some()
            || rec.kugou_hash.is_some())
}

/// Baris pratinjau teks polos (tanpa timestamp).
pub(super) fn plain_preview_lines(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| (String::new(), l.to_string()))
        .collect()
}

/// Pesan dari thread pencarian: progres per sumber/variasi, hasil akhir, dan
/// pratinjau lirik hasil remote.
pub(super) enum SearchMsg {
    Progress { seq: u64, step: usize, total: usize, label: String },
    Done { seq: u64, hits: Option<Vec<SearchHit>> },
    Preview { seq: u64, index: usize, lrc: Option<String> },
}

/// Terapkan pesan dari thread pencarian ke state jendela. Pesan dengan `seq`
/// yang sudah basi dibuang: hasil lama tidak boleh menimpa lagu aktif.
/// Mengembalikan indeks hasil remote yang siap langsung dipakai (bila user
/// menekan "Pakai" saat pratinjaunya masih dimuat).
pub(super) fn apply_search_msg(w: &mut SearchWin, cur_gen: u64, msg: SearchMsg) -> Option<usize> {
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
pub(super) fn hit_can_apply(w: &SearchWin, index: Option<usize>) -> bool {
    let Some(i) = index else { return false };
    let Some(h) = w.results.get(i) else { return false };
    (h.rec.usable() || h.rec.plain().is_some())
        && !matches!(w.previews.get(&i), Some(PreviewState::Unavailable))
}

/// Hasil terpilih hanya teks polos (tombol jadi "Sinkronkan").
pub(super) fn selected_plain_only(w: &SearchWin) -> bool {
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
pub(super) fn dedup_hits(mut hits: Vec<SearchHit>) -> Vec<SearchHit> {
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
pub(super) fn search_row(ui: &mut egui::Ui, hit: &SearchHit, selected: bool) -> egui::Response {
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

pub(super) fn pill(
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

pub(super) fn chip(ui: &mut egui::Ui, rect: egui::Rect, label: &str, active: bool) -> bool {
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
pub(super) fn search_field(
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
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LyricFilter {
    All,
    Synced,
    Plain,
}

/// Filter mengikuti badge baris: synced mencakup karaoke, teks biasa hanya
/// hasil tanpa timestamp (bukan hasil synced yang kebetulan punya plain).
pub(super) fn matches_filter(rec: &Record, filter: LyricFilter) -> bool {
    match filter {
        LyricFilter::All => true,
        LyricFilter::Synced => rec.synced().is_some() || rec.amll_id.is_some(),
        LyricFilter::Plain => rec.plain_only(),
    }
}
pub(super) struct SearchWin {
    pub(super) open: bool,
    pub(super) title: String,
    pub(super) artist: String,
    pub(super) results: Vec<SearchHit>,
    /// Indeks di `results`, bukan indeks baris yang terlihat.
    pub(super) selected: Option<usize>,
    pub(super) filter: LyricFilter,
    pub(super) busy: bool,
    pub(super) failed: bool,
    pub(super) focus: bool,
    /// Progres terakhir: (label, step, total, waktu mulai pencarian).
    pub(super) progress: Option<(String, usize, usize, Instant)>,
    /// Posisi awal hanya dikirim sekali; setelah itu user bebas menggeser.
    pub(super) placed: bool,
    /// Pratinjau lirik hasil remote per indeks `results`.
    pub(super) previews: std::collections::HashMap<usize, PreviewState>,
    /// Indeks hasil remote yang menunggu pratinjau selesai lalu langsung dipakai.
    pub(super) pending_apply: Option<usize>,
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
impl App {
    /// Buka jendela Cari Lagu (tombol cari / Ctrl+F / menu).
    pub(super) fn open_search(&mut self) {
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

    pub(super) fn start_search(&mut self) {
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
    pub(super) fn request_preview(&mut self, index: usize) {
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
    pub(super) fn apply_remote_lrc(&mut self, lrc: &str, source: &str) {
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
    pub(super) fn apply_preview_lrc(&mut self, lrc: &str, source: &str) {
        if lyrics::parse_checked(lrc).is_some() {
            self.apply_remote_lrc(lrc, source);
        } else {
            self.open_sync(lrc);
        }
    }

    /// Pakai hasil pilihan: simpan ke cache lagu ini lalu tampilkan.
    pub(super) fn apply_search_pick(&mut self, _ctx: &egui::Context) {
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



    /// Jendela "Cari Lagu" (viewport kedua, 880x608 pt).
    pub(super) fn search_window(&mut self, ctx: &egui::Context) {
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

}
