# Floating Lyrics Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Overlay lirik tersinkron untuk lagu YouTube di Windows, membaca metadata dari SMTC, lirik dari LRCLIB, tampil sebagai window transparan always-on-top bergaya mini-lyrics.

**Architecture:** Thread media membaca WinRT SMTC dan mengirim snapshot lewat `mpsc`; `PlayClock` mengubah snapshot jadi posisi waktu sekarang; UI `eframe` menggambar toolbar dan 1–2 baris lirik dari LRC; `hit.rs` membuat area lirik tembus klik lewat `WM_NCHITTEST`.

**Tech Stack:** Rust 1.100 (host `x86_64-pc-windows-gnu`), eframe/egui 0.38, `windows` 0.101 (`Foundation`, `Media_Control`, `Win32_System_Com`, `Win32_Foundation`, `Win32_UI_WindowsAndMessaging`), ureq 3, serde/serde_json, arc-swap.

**Spec:** `docs/superpowers/specs/2026-12-09-floating-lyrics-design.md`

## Global Constraints

- Windows 10 1809+, target `x86_64-pc-windows-gnu`, tanpa Visual Studio.
- Tanpa API key. User-Agent LRCLIB: `FloatingLyrics/0.1 (local desktop app)`.
- Maksimal 2 request LRCLIB per pergantian lagu; hormati `Retry-After` sekali.
- Tanpa audio capture, tanpa ML, tanpa tray icon, tanpa global hotkey.
- Semua teks UI berbahasa Inggris agar konsisten dengan ikon toolbar.
- Config di `%APPDATA%\floating-lyrics\config.json`; cache di `%LOCALAPPDATA%\floating-lyrics\cache\`.

## Review Focus

- Judul YouTube kotor (`Artist - Title (Official Video) [4K]`) → harus jadi judul+artis yang bisa dicari, bukan judul utuh.
- Lagu tanpa lirik di LRCLIB → tampil `♪ judul — artis`, tidak pernah menampilkan lirik lagu lain.
- Laporan posisi SMTC basi atau beku → lirik tidak boleh melompat atau tertinggal >1 detik.
- Klik di area lirik saat mode click-through aktif → harus masuk ke window di belakang, dan toolbar tetap bisa mematikan mode.
- Tidak ada sesi media (browser tutup) → window tetap hidup dan tidak crash.

---

### Task 1: Scaffold, config, dan test pertama

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `src/main.rs`, `src/config.rs`

**Interfaces:**
- Produces: `Config { font_size: f32, text_color: String, background_alpha: f32, opacity: f32, offset_ms: i64, width: f32, height: f32, pos: (f32, f32), lines_shown: u8, click_through: bool, apps: Vec<String> }`, `Config::default()`, `Config::path() -> PathBuf`, `Config::load() -> Config`, `Config::save(&self)`, `Config::color(&self) -> egui::Color32`.

- [ ] **Step 1: Init git dan scaffold Cargo**

```bash
cd floating-lyrics && git init && git add -A && git commit -m "docs: design"
cargo init --name floating-lyrics --vcs none
```

- [ ] **Step 2: Tulis test config roundtrip di `src/config.rs`**

```rust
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
    let c = Config::load_from(std::path::Path::new("no-such-file.json"));
    assert_eq!(c.width, 720.0);
}
```

- [ ] **Step 3: Jalankan, pastikan gagal kompilasi (Config belum ada)**

Run: `cargo test config -- --nocapture`
Expected: error `cannot find type Config`.

- [ ] **Step 4: Implementasikan `Config`**

Field harus punya `#[serde(default)]` supaya config lama tetap terbaca. `load_from` membaca file, gagal → `Default::default()`. `save` menulis pretty JSON, membuat direktori induk. `color()` mem-parse hex `#RRGGBB`.

- [ ] **Step 5: `cargo test` hijau, commit**

```bash
git add -A && git commit -m "feat: config load/save"
```

---

### Task 2: `PlayClock`

**Files:**
- Create: `src/sync.rs`, tambah `mod sync;` di `main.rs`

**Interfaces:**
- Produces: `PlayClock::new()`, `reanchor(&mut self, position: Duration, staleness: Duration, playing: bool, now: Instant)`, `now(&self, now: Instant) -> Duration`, `playing(&self) -> bool`, `reset(&mut self)`.

- [ ] **Step 1: Test**

```rust
#[test]
fn advances_while_playing() {
    let mut c = PlayClock::new();
    let t0 = Instant::now();
    c.reanchor(Duration::from_secs(10), Duration::ZERO, true, t0);
    assert_eq!(c.now(t0 + Duration::from_secs(3)), Duration::from_secs(13));
}

#[test]
fn compensates_stale_report() {
    let mut c = PlayClock::new();
    let t0 = Instant::now();
    c.reanchor(Duration::from_secs(10), Duration::from_secs(2), true, t0);
    let got = c.now(t0);
    assert!(got >= Duration::from_secs(11) && got <= Duration::from_secs(13));
}

#[test]
fn freezes_when_paused() {
    let mut c = PlayClock::new();
    let t0 = Instant::now();
    c.reanchor(Duration::from_secs(5), Duration::ZERO, false, t0);
    assert_eq!(c.now(t0 + Duration::from_secs(9)), Duration::from_secs(5));
}

#[test]
fn jumps_on_seek() {
    let mut c = PlayClock::new();
    let t0 = Instant::now();
    c.reanchor(Duration::from_secs(5), Duration::ZERO, true, t0);
    c.reanchor(Duration::from_secs(90), Duration::ZERO, true, t0 + Duration::from_millis(500));
    assert_eq!(c.now(t0 + Duration::from_millis(500)), Duration::from_secs(90));
}
```

- [ ] **Step 2: Run, expected FAIL** (`cannot find type PlayClock`)

- [ ] **Step 3: Implementasi**

`pos_ref = position.saturating_add(staleness)`. `now = pos_ref + (now - anchor)` saat playing. Reanchor: selisih > 1 s → set anchor penuh; ≤ 1 s → koreksi 10% (`pos_ref + diff/10`). Simpan `(pos_ref, anchor_instant, playing)`.

- [ ] **Step 4: `cargo test` hijau, commit** `feat: play clock`

---

### Task 3: Parser LRC

**Files:**
- Create: `src/lyrics.rs`, tambah `mod lyrics;`

**Interfaces:**
- Produces: `Line { at: Duration, text: String }`, `Lyrics { lines: Vec<Line> }`, `parse_lrc(&str) -> Lyrics`, `Lyrics::line_at(&self, pos: Duration) -> Option<(Option<&str>, &str, Option<&str>)>` (prev, current, next), `Lyrics::is_empty()`.

- [ ] **Step 1: Test**

```rust
#[test]
fn parses_centiseconds_and_millis() {
    let l = parse_lrc("[00:12.34] a\n[01:02.345] b\n");
    assert_eq!(l.lines[0].at, Duration::from_millis(12_340));
    assert_eq!(l.lines[1].at, Duration::from_millis(62_345));
}

#[test]
fn multiple_tags_make_multiple_lines() {
    let l = parse_lrc("[00:01.00][00:03.00] chorus\n");
    assert_eq!(l.lines.len(), 2);
    assert_eq!(l.lines[1].at, Duration::from_secs(3));
}

#[test]
fn ignores_plain_text_and_metadata() {
    let l = parse_lrc("[ar: X]\nno timestamp here\n[00:05.00] real\n");
    assert_eq!(l.lines.len(), 1);
    assert_eq!(l.lines[0].text, "real");
}

#[test]
fn applies_offset_tag() {
    let l = parse_lrc("[offset:-500]\n[00:10.00] late\n");
    assert_eq!(l.lines[0].at, Duration::from_millis(9_500));
}

#[test]
fn line_at_returns_neighbours() {
    let l = parse_lrc("[00:01.00] one\n[00:02.00] two\n");
    let (p, c, n) = l.line_at(Duration::from_millis(2_500)).unwrap();
    assert_eq!((p, c, n), (Some("one"), "two", None));
}
```

- [ ] **Step 2: Run, expected FAIL**

- [ ] **Step 3: Implementasi**

Regex manual tanpa crate: tiap baris, ambil semua `[mm:ss.xx]` di depan, sisanya teks. `[offset:]` menggeser semua timestamp (positif = lebih awal per spesifikasi LRC: `at - offset`). Urutkan `at`. `line_at` pakai `partition_point`.

- [ ] **Step 4: `cargo test` hijau, commit** `feat: lrc parser`

---

### Task 4: Pembersih judul YouTube

**Files:**
- Modify: `src/lyrics.rs`

**Interfaces:**
- Produces: `clean_title(raw: &str) -> (String, Option<String>)`.

- [ ] **Step 1: Test**

```rust
#[test]
fn strips_artist_title_and_noise() {
    assert_eq!(clean_title("Tulus - Hati-Hati di Jalan (Official Video)"),
        ("Hati-Hati di Jalan".into(), Some("Tulus".into())));
    assert_eq!(clean_title("Great clouds roll over the hills - YouTube"),
        ("Great clouds roll over the hills".into(), None));
    assert_eq!(clean_title("Nadin Amizah - Sorai [Official Lyric Video]"),
        ("Sorai".into(), Some("Nadin Amizah".into())));
    assert_eq!(clean_title("Coldplay - Topic"), ("Coldplay".into(), None));
    assert_eq!(clean_title("A - B (4K Remastered)"), ("B".into(), Some("A".into())));
}
```

- [ ] **Step 2: Run, expected FAIL**

- [ ] **Step 3: Implementasi**

Buang suffix `- YouTube`/`| YouTube`. Buang grup `(...)`/`[...]` yang mengandung salah satu kata kunci: `official`, `lyric`, `audio`, `video`, `m/v`, `mv`, `4k`, `hd`, `hq`, `remaster`, `visualizer`, `performance`, `live`. Split pada `" - "` pertama → (artist, title); `- Topic` dibuang dari artist. Rapikan spasi ganda.

- [ ] **Step 4: `cargo test` hijau, commit** `feat: title cleaner`

---

### Task 5: Klien LRCLIB

**Files:**
- Modify: `src/lyrics.rs`

**Interfaces:**
- Produces: `TrackKey { title: String, artist: String, album: String, duration_s: Option<u64> }` (`Clone + PartialEq + Eq + Hash`), `pick_best(records: &[Record], duration_s: Option<u64>) -> Option<Record>`, `fetch_lyrics(&TrackKey) -> Option<Lyrics>`, `cache_path(&TrackKey) -> PathBuf`.

- [ ] **Step 1: Test `pick_best` dengan fixture JSON**

```rust
const RESULTS: &str = r#"[
 {"trackName":"A","artistName":"X","duration":200,"syncedLyrics":null},
 {"trackName":"A","artistName":"X","duration":201,"syncedLyrics":"[00:01.00] hi"},
 {"trackName":"A","artistName":"X","duration":260,"syncedLyrics":"[00:01.00] wrong"}
]"#;

#[test]
fn picks_closest_with_synced_lyrics() {
    let recs: Vec<Record> = serde_json::from_str(RESULTS).unwrap();
    let best = pick_best(&recs, Some(202)).unwrap();
    assert_eq!(best.duration, 201.0);
}

#[test]
fn rejects_far_duration_match() {
    let recs: Vec<Record> = serde_json::from_str(RESULTS).unwrap();
    assert!(pick_best(&recs, Some(400)).is_none());
}

#[test]
fn ignores_records_without_synced() {
    let recs: Vec<Record> = serde_json::from_str(RESULTS).unwrap();
    let best = pick_best(&recs, None).unwrap();
    assert!(best.synced_lyrics.is_some());
}
```

- [ ] **Step 2: Run, expected FAIL**

- [ ] **Step 3: Implementasi**

`Record` pakai `#[serde(rename_all = "camelCase")]` dengan `synced_lyrics: Option<String>`, `duration: f64`. `fetch_lyrics`: GET `/api/get` dengan param URL-encoded (encode manual: alfanumerik + `-_.~`, sisanya `%XX`); 404 → GET `/api/search?q=`; hasil di-`pick_best`; sukses → `parse_lrc`. Tulis/baca cache file `<hash>.lrc` di `%LOCALAPPDATA%\floating-lyrics\cache`. 429 → baca header `Retry-After`, tidur sekali (maks 60 s). Semua error → `None`, tidak panic.

- [ ] **Step 4: `cargo test` hijau, commit** `feat: lrclib client`

---

### Task 6: Thread SMTC

**Files:**
- Create: `src/media.rs`, tambah `mod media;`

**Interfaces:**
- Produces: `Snapshot { title, artist, album, duration: Option<Duration>, position: Duration, staleness: Duration, playing: bool, app_id: String }`, `Snapshot::none()`, `Command { Prev, Toggle, Next, Forward10 }`, `is_target_app(&str, &[String]) -> bool`, `spawn(Sender<Snapshot>, Receiver<Command>) -> JoinHandle<()>`.

- [ ] **Step 1: Test `is_target_app`**

```rust
#[test]
fn matches_chromium_sessions_only() {
    let apps = vec!["chrome".into(), "msedge".into()];
    assert!(is_target_app("Chrome", &apps));
    assert!(is_target_app("MSEdge", &apps));
    assert!(!is_target_app("Spotify.exe", &apps));
}
```

- [ ] **Step 2: Implementasi `spawn`**

Thread: `CoInitializeEx(None, COINIT_MULTITHREADED)`, `RequestAsync().get()`. Tiap 500 ms: pilih sesi (Playing diutamakan, filter `is_target_app`), baca Title/Artist/AlbumTitle + timeline + playback status, hitung `staleness = SystemTime::now().duration_since(last_updated).unwrap_or_default()` (clamp 0..5 s), kirim snapshot. Terima `Command` lewat `try_recv` tiap tick dan panggil `Try*Async().get()`. Semua error → snapshot `none()`.

- [ ] **Step 3: `cargo test` hijau + `cargo build`, commit** `feat: smtc reader`

---

### Task 7: UI overlay

**Files:**
- Modify: `src/main.rs`

**Interfaces:**
- Consumes: semua task sebelumnya.
- Produces: `struct App`, `impl eframe::App`, `fn draw_toolbar(&mut self, ui: &mut egui::Ui)`, `fn draw_lyrics(&mut self, ui: &mut egui::Ui)`.

- [ ] **Step 1: Implementasi window**

`NativeOptions` dengan `viewport: ViewportBuilder::default().with_decorations(false).with_transparent(true).with_always_on_top().with_taskbar(false).with_active(false).with_inner_size([720.0, 150.0])`. `clear_color` = transparan. Panel tanpa frame, latar `rgba(0,0,0,background_alpha)`.

- [ ] **Step 2: Implementasi toolbar dan lirik**

Toolbar 32 px: tombol teks `⏮ ▶ ⏭ ⏭|`, `🔍`, `↑ ↓`, `A+ A-`, `●`, lalu spacer, `− □ ✕`. Tombol memanggil `Command`/mutasi config. Area kosong toolbar → `ViewportCommand::StartDrag`. Lirik: bold 42 px (menyusut sampai muat, min 24), warna dari config, outline 8 offset 1.5 px, dua baris (kedua alpha 0.75) atau satu baris sesuai `lines_shown`.

- [ ] **Step 3: Menu klik kanan + repaint**

`response.context_menu`: Click-through, 1 line/2 lines, Reload lyrics, Search on LRCLIB (`Command::new("explorer").arg(url)`), Reset offset, Hide until next track, Quit. Repaint 16 ms saat playing, 250 ms saat paused.

- [ ] **Step 4: `cargo build --release` sukses, jalankan manual, commit** `feat: overlay ui`

---

### Task 8: Click-through per area

**Files:**
- Create: `src/hit.rs`, tambah `mod hit;`

**Interfaces:**
- Produces: `install(&eframe::CreationContext)`, `set_passthrough(bool)`, `set_toolbar_height(i32)`.

- [ ] **Step 1: Implementasi**

Ambil HWND dari `cc.winit_window()` → `window_handle().as_raw()` → `HWND(hwnd as _)`. `SetWindowSubclass` dengan prosedur yang menangani `WM_NCHITTEST`: `HTTRANSPARENT` (-1) saat flag aktif dan `y > toolbar_h`, selain itu `DefSubclassProc`. Flag di `AtomicBool`, tinggi di `AtomicI32`. Sebut `set_toolbar_height` tiap frame.

- [ ] **Step 2: Verifikasi manual**

Nyalakan mode, klik di area lirik di atas Notepad → Notepad menerima klik. Klik toolbar → menu tetap terbuka.

- [ ] **Step 3: Commit** `feat: per-area click-through`

---

### Task 9: Wiring, README, checklist

**Files:**
- Modify: `src/main.rs`, Create: `README.md`

- [ ] **Step 1: Sambungkan fetch lirik**

Saat `(title, artist, duration)` berubah: set `lyrics = None`, spawn thread `fetch_lyrics`, simpan ke `ArcSwap`, `ctx.request_repaint()`.

- [ ] **Step 2: README**

Cara build (`cargo build --release`), lokasi config/cache, dan checklist uji manual dari spec §7.6.

- [ ] **Step 3: Jalankan seluruh test + build release, commit** `chore: wire up and docs`
