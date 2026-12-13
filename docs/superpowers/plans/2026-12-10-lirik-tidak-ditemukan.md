# Panel Lirik Tidak Ditemukan: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Overlay menampilkan panel "Lirik tidak ditemukan" (mockup `design/Kondisi lirik tidak ditemukan-html`) dengan state mencari/tidak ada/gagal, tombol cari manual dan buka file `.lrc`.

**Architecture:** `lyrics::Lookup` menggantikan `Option<Lyrics>` sebagai satu-satunya sumber state lirik. `lyrics_ui` menggambar panel di area antara header dan footer saat chrome (hover) terlihat; idle tetap satu baris placeholder. Dialog file memakai `GetOpenFileNameW` dari crate `windows` yang sudah ada.

**Tech Stack:** Rust 2024, eframe/egui 0.38, ureq, crate `windows` 0.101.

**Spec:** `docs/superpowers/specs/2026-12-10-lirik-tidak-ditemukan-design.md`

## Global Constraints

- Window tetap selalu-on-top, transparan, tembus klik saat idle; ukuran window tidak diubah oleh state ini.
- Radius panel window tetap 14 (bukan 16).
- Tanpa dependency baru; cukup fitur `Win32_UI_Controls_Dialogs` di crate `windows` yang sudah dipakai.
- Copy UI memakai teks mockup apa adanya, termasuk em dash pada "Dicari sebagai".
- Semua tombol harus benar-benar berfungsi (tidak ada kontrol mati).
- Teks normal >= 4.5:1, teks besar >= 3:1 terhadap latarnya.
- Build: `$env:PATH` berisi `...\mingw64\bin`; kill `floating-lyrics` sebelum build; keberhasilan ditandai `Finished` / `test result: ok`.

## Review Focus

- Lagu dengan lirik tersimpan di cache tetapi file `*.lrc` rusak: overlay tidak boleh kosong tanpa penjelasan, harus jatuh ke `Missing` atau `Failed`.
- Judul lagu berisi karakter non-ASCII dan sangat panjang: caption "Dicari sebagai" harus dipotong dengan ellipsis, bukan meluber.
- Window di-resize sangat kecil (di bawah 220 pt area): panel tidak boleh menabrak header/footer atau membuat tombol keluar layar.
- Klik ketika window berstatus tembus klik (idle): tidak boleh ada tombol yang setengah aktif saat panel belum terlihat.
- File `.lrc` tanpa timestamp atau berisi BOM/UTF-16: jangan tampilkan overlay kosong; beri pesan.

---

### Task 1: State lookup di lapisan lirik

**Files:**
- Modify: `src/lyrics.rs` (`fetch_lyrics`, `pick_best` pemakaian, test)
- Modify: `src/main.rs:232-254` (tipe field), `:2477` (`fetch_lyrics` pemanggil), `apply_search_pick`, `footer_ui`, `lyrics_ui`
- Test: `src/lyrics.rs` `mod tests`

**Interfaces:**
- Produces:
  - `pub enum Lookup { Loading, Found(Lyrics), Missing, Failed }` di `src/lyrics.rs`
  - `pub fn fetch_lyrics(key: &TrackKey) -> Lookup`
  - `Lookup` diturunkan `Debug` (untuk test) tanpa `Clone`.
- Field baru: `lyrics: Arc<arc_swap::ArcSwap<Lookup>>` di `App`.

- [ ] **Step 1: Tulis test yang gagal**

```rust
#[test]
fn lookup_marks_http_error_as_failed() {
    // request ke host yang tidak bisa di-resolve harus Failed, bukan Missing
    let key = TrackKey { title: "x".into(), artist: "y".into(), album: String::new(), duration_s: None };
    assert!(matches!(lookup_from_response(Err(())), Lookup::Failed));
}

#[test]
fn lookup_marks_empty_body_as_missing() {
    assert!(matches!(lookup_from_response(Ok((200, "[]".to_string()))), Lookup::Missing));
}

#[test]
fn lookup_marks_bad_json_as_missing() {
    assert!(matches!(lookup_from_response(Ok((200, "bukan json".to_string()))), Lookup::Missing));
}

#[test]
fn parse_checked_rejects_plain_text_and_accepts_bom() {
    assert!(parse_checked("lirik tanpa waktu\n").is_none());
    assert_eq!(parse_checked("\u{feff}[00:01.00] halo").unwrap().lines.len(), 1);
}
```

- [ ] **Step 2: Jalankan test, pastikan gagal**

Run: `cargo test lookup_marks -- --nocapture`
Expected: FAIL `cannot find function lookup_from_response`

- [ ] **Step 3: Implementasi**

`lyrics.rs`:

```rust
pub enum Lookup {
    Loading,
    Found(Lyrics),
    Missing,
    Failed,
}

fn lookup_from_response(res: Result<(u16, String), ()>) -> Lookup {
    let Ok((status, body)) = res else { return Lookup::Failed };
    if status != 200 { return Lookup::Failed; }
    let Ok(recs) = serde_json::from_str::<Vec<Record>>(&body) else { return Lookup::Missing };
    match pick_best(&recs, None) {
        Some(r) => match r.synced_lyrics.as_deref().and_then(|l| parse_checked(l)) {
            Some(l) => Lookup::Found(l),
            None => Lookup::Missing,
        },
        None => Lookup::Missing,
    }
}

pub fn fetch_lyrics(key: &TrackKey) -> Lookup {
    if let Some(lrc) = read_cache(key) {
        if let Some(l) = parse_checked(&lrc) {
            return Lookup::Found(l);
        }
    }
    let agent = agent();
    let url = format!("https://lrclib.net/api/get?artist_name={}&track_name={}", enc(&key.artist), enc(&key.title));
    lookup_from_response(request(&agent, &url))
}

pub fn parse_checked(lrc: &str) -> Option<Lyrics> {
    let l = parse_lrc(lrc.trim_start_matches('\u{feff}'));
    (!l.lines.is_empty()).then_some(l)
}
```

`read_cache` dibungkus dari pembacaan file yang sekarang ada di `fetch_lyrics`. Kalau `parse_lrc` mengembalikan `Lyrics` dengan `lines` kosong, itu `Missing`.

`main.rs`:
- Ganti field `lyrics: Arc<ArcSwap<Option<Lyrics>>>` menjadi `Arc<ArcSwap<Lookup>>`, inisialisasi `ArcSwap::from_pointee(Lookup::Missing)`.
- `on_snapshot`: `self.lyrics.store(Arc::new(Lookup::Loading));` lalu thread menyimpan `fetch_lyrics(&key)`.
- Baca state: `footer_ui` memakai `matches!(&**guard, Lookup::Found(_))`; `lyrics_ui` mengambil `Lookup::Found` untuk baris lirik.
- `apply_search_pick`: `self.lyrics.store(Arc::new(Lookup::Found(parse_lrc(lrc))));`
- `reload_lyrics`: `store(Arc::new(Lookup::Loading))`.

- [ ] **Step 4: Jalankan test, pastikan lulus**

Run: `cargo test`
Expected: semua test lulus (termasuk 2 test baru)

- [ ] **Step 5: Commit**

```bash
git add src/lyrics.rs src/main.rs
git commit -m "refactor: track lyric lookup state explicitly"
```

---

### Task 2: Geometri dan isi panel

**Files:**
- Modify: `src/main.rs` (konstanta baru, `lyrics_ui`, `paint_icon`/`Icon`, `footer_ui`)
- Test: `src/main.rs` `#[cfg(test)] mod tests` (fungsi murni)

**Interfaces:**
- Consumes: `lyrics::Lookup`
- Produces:
  - `fn panel_scale(area_h: f32) -> f32` (0.72..=1.0)
  - `fn fitted(text: &str, size: f32, strong: bool, max_w: f32, ui: &egui::Ui) -> String` (memakai `clip_text` yang sudah ada)
  - `enum PanelState { Loading, Missing, Failed }` hasil konversi dari `Lookup`, dengan `fn copy(&self) -> (&str, &str)`.

- [ ] **Step 1: Tulis test yang gagal**

```rust
#[test]
fn panel_scale_stays_in_range() {
    assert_eq!(panel_scale(400.0), 1.0);
    assert!(panel_scale(242.0) < 0.9 && panel_scale(242.0) > 0.7);
    assert!(panel_scale(120.0) >= 0.72);
}

#[test]
fn panel_copy_matches_state() {
    assert_eq!(PanelState::Missing.copy().0, "Lirik tidak ditemukan");
    assert_eq!(PanelState::Failed.copy().0, "Tidak bisa menghubungi LRCLIB");
    assert_eq!(PanelState::Loading.copy().1, "Menghubungi LRCLIB untuk lagu ini.");
}
```

- [ ] **Step 2: Jalankan test, pastikan gagal**

Run: `cargo test panel_ -- --nocapture`
Expected: FAIL `cannot find function panel_scale`

- [ ] **Step 3: Implementasi**

- `panel_scale(h)` = `(h / 290.0).clamp(0.72, 1.0)`.
- `PanelState::copy()` mengembalikan pasangan (judul, deskripsi) persis seperti tabel spec.
- Ikon baru `Icon::SearchOff`: gambar `Icon::Search` lalu dua garis silang di dalam lingkaran (`paint_icon`).
- Di `lyrics_ui`, setelah baris lirik dihitung: kalau state bukan `Found` dan `chrome > 0.01`, gambar panel dengan alpha `chrome`:
  - area = `rect` dikurangi `HEADER_H`/`FOOTER_H`; konten rata tengah.
  - s = `panel_scale(area.height())`; ikon 56s (min 40), jarak 10s (min 6), padding vertikal 24s (min 8), judul 20 semi, deskripsi 13.5 (maks 360 px, dibungkus), caption 12, tombol 40 dengan jarak 8.
  - deskripsi disembunyikan saat `area.height() < 220`; ikon dan caption disembunyikan saat `area.height() < 170`; tombol ditumpuk vertikal (lebar penuh, maks 260) saat `area.width() < 380`. Panel hanya digambar kalau `self.current.is_some()`; tanpa lagu tetap `♪ waiting for media…`.
  - placeholder `♪` digambar dengan alpha `1.0 - chrome` agar crossfade.
  - tombol memakai `pill` (mint) dan `pill` dengan bg `MENU_HOVER`/fg `FG`; interaksi hanya saat `chrome > 0.5`.
- Caption: `format!("Dicari sebagai: {} — {}", key.title, key.artist)` dipotong `clip_text`; hanya kalau `self.current.is_some()`.
- `footer_ui`: status kanan `"Tersinkron"` / `"Mencari lirik…"` / `"Tanpa lirik"`.

- [ ] **Step 4: Jalankan test dan build**

Run: `cargo test`, lalu `cargo build --release`
Expected: lulus, `Finished`

- [ ] **Step 5: Commit**

```bash
git add src/main.rs
git commit -m "feat: draw not-found panel in lyric area"
```

---

### Task 3: Aksi panel (cari manual, retry, buka file .lrc)

**Files:**
- Modify: `Cargo.toml` (fitur `Win32_UI_Controls_Dialogs`)
- Modify: `src/hit.rs` (getter `hwnd`)
- Modify: `src/main.rs` (`pick_lrc`, aksi panel, field `file_msg`)
- Test: `src/lyrics.rs` (parse file), `src/main.rs` (aksi state)

**Interfaces:**
- Consumes: `Lookup`, `PanelState`, `pill`, `lyrics::save_lrc`, `lyrics::parse_lrc`
- Produces:
  - `pub fn hwnd() -> Option<windows::Win32::Foundation::HWND>` di `hit.rs`
  - `fn pick_lrc(owner: HWND) -> Option<std::path::PathBuf>` di `main.rs`
  - `fn load_lrc_file(&mut self, path: &Path) -> Result<(), String>`
  - field `file_msg: Option<(String, std::time::Instant)>`

- [ ] **Step 1: Tulis test yang gagal**

```rust
#[test]
fn lrc_file_without_timestamps_is_rejected() {
    let txt = "lirik tanpa waktu\nbaris kedua\n";
    assert!(lyrics::parse_lrc(txt).lines.is_empty());
}

#[test]
fn lrc_file_with_bom_parses() {
    let txt = "\u{feff}[00:01.00] halo\n";
    assert_eq!(lyrics::parse_lrc(txt.trim_start_matches('\u{feff}')).lines.len(), 1);
}
```

- [ ] **Step 2: Jalankan test, pastikan gagal**

Run: `cargo test lrc_file -- --nocapture`
Expected: FAIL pada test BOM (parse_lrc tidak membersihkan BOM)

- [ ] **Step 3: Implementasi**

- `Cargo.toml`: tambahkan `"Win32_UI_Controls_Dialogs"` ke fitur `windows`.
- `hit.rs`: `pub fn hwnd() -> Option<HWND> { let h = WINDOW.load(Ordering::Relaxed); (h != 0).then(|| HWND(h as *mut _)) }`.
- `pick_lrc`: `OPENFILENAMEW` dengan filter `Lirik (*.lrc)\0*.lrc\0Semua file\0*.*\0\0`, buffer 32 KB, `OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER`, `hwndOwner = owner`; kembalikan `PathBuf` dari buffer kalau `GetOpenFileNameW` mengembalikan TRUE.
- `load_lrc_file`: baca bytes, buang BOM UTF-8, decode UTF-8 lossy, `parse_checked`; kalau kosong kembalikan `Err("File .lrc tidak punya timestamp yang bisa dipakai.".into())`; kalau ada, `save_lrc(key, &text)` dan `store(Lookup::Found(lines))`, kembalikan `Ok(())`.
- Di panel: `Cari manual` -> `self.open_search()`; `Buka file .lrc…` -> `if let Some(h) = hit::hwnd() { if let Some(p) = pick_lrc(h) { self.load_lrc_file(&p) } }`; `Coba lagi` -> spawn fetch ulang untuk `self.current` (tanpa hapus cache) dan `store(Lookup::Loading)`.
- `file_msg` ditampilkan sebagai teks `DANGER` 12 px di bawah tombol selama 4 detik; reset setiap aksi baru.

- [ ] **Step 4: Jalankan test dan build**

Run: `cargo test`, `cargo build --release`
Expected: lulus, `Finished`

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock src/hit.rs src/main.rs
git commit -m "feat: wire not-found panel actions"
```

---

### Task 4: Saklar dev, verifikasi runtime, dokumentasi

**Files:**
- Modify: `src/main.rs` (`FL_FORCE_LOOKUP` di `on_snapshot`/startup)
- Modify: `README.md`, `.superpowers/sdd/2026-12-09-floating-lyrics/progress.md`

**Interfaces:**
- Consumes: semua di atas
- Produces: env `FL_FORCE_LOOKUP=missing|failed|loading` yang memaksa state setelah fetch.

- [ ] **Step 1: Implementasi saklar**

Baca env sekali di `App::new` ke `Option<PanelState>`; di `on_snapshot` setelah spawn, kalau `Some(s)` simpan `Lookup::Missing/Failed/Loading` sesuai nilai. Tanpa env, tidak ada efek.

- [ ] **Step 2: Probe runtime**

Jalankan app dengan `FL_FORCE_LOOKUP=missing`, hover window, lalu ukur:
- panel tampil: teks di area tengah, tombol mint (piksel `140,240,207`) di bawah;
- klik `Cari manual` membuka jendela cari 1100x700;
- tutup jendela cari, klik `Buka file .lrc…` membuka dialog Windows, Esc menutup dialog;
- window utama tetap 907x450;
- idle (kursor jauh) kembali menampilkan hanya satu baris teks dan hit-test tembus.

Ulangi dengan `FL_FORCE_LOOKUP=failed` untuk tombol `Coba lagi`.

- [ ] **Step 3: Perbarui dokumentasi**

README: tambah bagian "Lirik tidak ditemukan" berisi state, tombol, dan saklar dev. Progress ledger: catat keputusan ukuran, nilai warna, dan hasil probe.

- [ ] **Step 4: Verifikasi akhir**

Run: `cargo test` dan `cargo build --release`; jalankan app tanpa env untuk memastikan perilaku normal.

- [ ] **Step 5: Commit**

```bash
git add README.md .superpowers/sdd/2026-12-09-floating-lyrics/progress.md src/main.rs
git commit -m "docs: document not-found panel"
```
