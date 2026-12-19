# Versi aplikasi & pembaruan otomatis — rencana implementasi

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Menampilkan versi aplikasi di menu dan memasang versi baru dari dalam aplikasi lewat tombol, tanpa unduh manual dari GitHub.

**Architecture:** Modul baru `src/update.rs` menangani cek GitHub Releases, unduh asset, dan tukar exe. `App` menyimpan state update, menampilkan baris menu, dan memicu thread background seperti pola pencarian lirik yang sudah ada.

**Tech Stack:** Rust 2024, eframe/egui 0.38, ureq 3 (rustls), serde_json, Win32 lewat std (`fs::rename` exe yang sedang jalan).

**Spec:** `docs/superpowers/specs/2026-12-19-versi-dan-update-design.md`

## Global Constraints

- Tanpa dependency baru.
- `Cargo.toml` versi jadi `1.2.0` (fitur baru = minor, sesuai `AGENTS.md`).
- Versi ditampilkan dari `env!("CARGO_PKG_VERSION")`, bukan string manual.
- Tidak ada pemasangan update tanpa klik pengguna.
- `config.json` lama harus tetap terbaca; tidak ada field config baru.
- Tidak ada `unwrap()` pada IO/jaringan di `update.rs`.
- Commit bahasa Indonesia: `feat:`, `fix:`, `docs:`.
- Verifikasi: `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.
- Berhenti setelah commit; jangan push/merge/tag tanpa perintah user.

## Review Focus

- Exe di folder tanpa izin tulis: pemasangan harus gagal dengan pesan, exe lama utuh, aplikasi tetap jalan.
- Unduhan terputus / ukuran tidak cocok: exe lama tidak boleh tersentuh.
- Nama exe diubah pengguna: pakai `current_exe()`, jangan hardcode `floating-lyrics.exe`.
- Klik ganda saat mengunduh: hanya satu unduhan dan satu penukaran.
- Offline / rate limit GitHub: tidak ada toast galat berulang; baris "Cek pembaruan" tetap bisa dicoba lagi.

---

### Task 1: Modul update — cek rilis dan bandingkan versi

**Files:**
- Create: `src/update.rs`
- Modify: `Cargo.toml:3`
- Modify: `src/main.rs:3-10` (daftar `mod`)

**Interfaces:**
- Consumes: tidak ada.
- Produces:
  - `pub const VERSION: &str` — versi aplikasi.
  - `pub struct Release { pub version: String, pub url: String, pub size: u64 }`
  - `pub fn newer(latest: &str, current: &str) -> bool`
  - `pub fn parse_release(json: &str) -> Option<Release>`
  - `pub fn check() -> Result<Option<Release>, String>`

- [ ] **Step 1: Tulis test yang gagal**

Di `src/update.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_compares_numeric_versions() {
        assert!(newer("v1.2.0", "1.1.1"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2.0", "1.9.9"));
        assert!(!newer("1.2.0", "1.2.0"));
        assert!(!newer("1.0.9", "1.1.0"));
    }

    #[test]
    fn parse_release_picks_exe_asset() {
        let json = r#"{
            "tag_name": "v1.2.0",
            "assets": [
                {"name": "notes.txt", "browser_download_url": "https://x/notes.txt", "size": 10},
                {"name": "FloatingLyrics-v1.2.0-windows-x64.exe", "browser_download_url": "https://x/app.exe", "size": 99}
            ]
        }"#;
        let rel = parse_release(json).unwrap();
        assert_eq!(rel.version, "1.2.0");
        assert_eq!(rel.url, "https://x/app.exe");
        assert_eq!(rel.size, 99);
    }

    #[test]
    fn parse_release_rejects_missing_exe() {
        let json = r#"{"tag_name": "v1.2.0", "assets": [{"name": "notes.txt"}]}"#;
        assert!(parse_release(json).is_none());
    }
}
```

- [ ] **Step 2: Jalankan test, pastikan gagal**

Run: `cargo test update::`
Expected: FAIL — `newer`/`parse_release` belum ada.

- [ ] **Step 3: Implementasi**

`Cargo.toml` baris 3 → `version = "1.2.0"`.

`src/main.rs`: tambah `mod update;` di daftar modul.

`src/update.rs`:

```rust
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/awalhadi006/floating-lyrics/releases/latest";
const UA: &str = concat!("floating-lyrics/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug)]
pub struct Release {
    /// Tanpa awalan `v`, mis. "1.2.0".
    pub version: String,
    pub url: String,
    pub size: u64,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(5)))
        .user_agent(UA)
        .build()
        .into()
}

pub fn check() -> Result<Option<Release>, String> { /* GET API, status 200, parse_release, newer */ }

pub fn parse_release(json: &str) -> Option<Release> { /* serde_json::Value; tag_name; asset pertama berakhiran .exe */ }

pub fn newer(latest: &str, current: &str) -> bool { /* bandingkan [u64;3]; buang 'v' dan sufiks '-...' */ }
```

Aturan `newer`: pecah per `.`, ambil bagian sebelum `-`, `parse().unwrap_or(0)`, bandingkan komponen demi komponen sebagai angka.

- [ ] **Step 4: Jalankan test, pastikan lulus**

Run: `cargo test update::`
Expected: PASS 3 test.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock src/main.rs src/update.rs
git commit -m "feat: tambah modul cek versi rilis GitHub"
```

---

### Task 2: Unduh dan tukar exe

**Files:**
- Modify: `src/update.rs`

**Interfaces:**
- Consumes: `Release` dari Task 1.
- Produces:
  - `pub enum Event { Checked(Result<Option<Release>, String>), Downloaded(Result<PathBuf, String>) }`
  - `pub fn spawn_check(tx: Sender<Event>, ctx: egui::Context)`
  - `pub fn spawn_download(tx: Sender<Event>, ctx: egui::Context, rel: Release)`
  - `pub fn download(rel: &Release) -> Result<PathBuf, String>`
  - `pub fn apply(new_exe: &Path) -> Result<(), String>`
  - `pub fn cleanup_old()`
  - `fn swap(current: &Path, new_exe: &Path) -> Result<(), String>` (privat, diuji)

- [ ] **Step 1: Tulis test yang gagal**

Tambahan di `mod tests`:

```rust
#[test]
fn swap_replaces_exe_and_keeps_old_copy() {
    let dir = temp_dir("swap-ok");
    let cur = dir.join("app.exe");
    let new = dir.join("new.exe");
    std::fs::write(&cur, b"lama").unwrap();
    std::fs::write(&new, b"baru").unwrap();
    swap(&cur, &new).unwrap();
    assert_eq!(std::fs::read(&cur).unwrap(), b"baru");
    assert_eq!(std::fs::read(dir.join("app.old.exe")).unwrap(), b"lama");
}

#[test]
fn swap_restores_old_when_copy_fails() {
    let dir = temp_dir("swap-fail");
    let cur = dir.join("app.exe");
    std::fs::write(&cur, b"lama").unwrap();
    assert!(swap(&cur, &dir.join("hilang.exe")).is_err());
    assert_eq!(std::fs::read(&cur).unwrap(), b"lama");
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("fl-update-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
```

- [ ] **Step 2: Jalankan test, pastikan gagal**

Run: `cargo test update::`
Expected: FAIL — `swap` belum ada.

- [ ] **Step 3: Implementasi**

`src/update.rs` tambah:

- `pub enum Event` (derive `Debug`).
- `fn update_dir() -> PathBuf` — `%LOCALAPPDATA%\floating-lyrics\update`, fallback `.`.
- `pub fn download(rel: &Release) -> Result<PathBuf, String>` — nama file dari segmen terakhir `rel.url`; unduh dengan `agent()`; tolak status bukan 200; `read_to_vec()`; bila `rel.size > 0` dan panjang byte berbeda → `Err("unduhan tidak lengkap")`; tulis ke `update_dir()`.
- `fn old_path(current: &Path) -> PathBuf` — `app.exe` → `app.old.exe` lewat `file_stem`.
- `fn swap(current: &Path, new_exe: &Path) -> Result<(), String>` — hapus `old_path` (abaikan galat), rename `current` → old, `fs::copy(new, current)`; bila copy gagal, rename old kembali ke current lalu `Err`.
- `pub fn apply(new_exe: &Path) -> Result<(), String>` — `current_exe()`, `swap`, lalu `Command::new(&current).spawn()`.
- `pub fn cleanup_old()` — hapus `old_path(current_exe())`, abaikan galat.
- `pub fn spawn_check(tx: Sender<Event>, ctx: egui::Context)` dan `pub fn spawn_download(...)` — `std::thread::spawn`, kirim `Event`, `ctx.request_repaint()` setelah kirim.

- [ ] **Step 4: Jalankan test, pastikan lulus**

Run: `cargo test update::`
Expected: PASS 5 test.

- [ ] **Step 5: Commit**

```bash
git add src/update.rs
git commit -m "feat: unduh dan pasang update exe"
```

---

### Task 3: Versi, baris menu, toast, dan badge di aplikasi

**Files:**
- Modify: `src/main.rs:957-1045` (struct `App`)
- Modify: `src/main.rs:1136-1211` (`App::new`)
- Modify: `src/main.rs:177` (pemanggilan `App::new`)
- Modify: `src/main.rs:2425-2437` (badge tombol `⋮`)
- Modify: `src/main.rs:4006-4015` (baris menu)
- Modify: `src/main.rs:4111-4132` (poll channel di `ui`)
- Modify: `src/main.rs:544-570` (helper `menu_info`)

**Interfaces:**
- Consumes: `update::{VERSION, Event, Release, spawn_check, spawn_download, apply, cleanup_old}`.
- Produces: `enum UpdateState { Idle, Checking, Available(update::Release), Downloading, Failed(String) }` dan `fn menu_info(ui: &mut egui::Ui, text: &str)`.

- [ ] **Step 1: Tambah state dan helper**

`App` tambah field:

```rust
update_tx: Sender<update::Event>,
update_rx: Receiver<update::Event>,
update: UpdateState,
```

`enum UpdateState` (derive `Clone, Debug`) dengan varian di Interfaces.

Helper di dekat `menu_row`:

```rust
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
```

- [ ] **Step 2: Pasang di `App::new`**

Ubah signature jadi `fn new(cfg: Config, ctx: &egui::Context) -> Self`; di `main.rs:177` panggil `App::new(start, &cc.egui_ctx)`.

Di awal `new`, setelah channel search dibuat:

```rust
let (update_tx, update_rx) = mpsc::channel();
update::cleanup_old();
update::spawn_check(update_tx.clone(), ctx.clone());
```

Isi field baru: `update_tx`, `update_rx`, `update: UpdateState::Checking`.

- [ ] **Step 3: Poll hasil update di `ui`**

Setelah loop `search_rx` (`main.rs:4114-4132`):

```rust
while let Ok(ev) = self.update_rx.try_recv() {
    match ev {
        update::Event::Checked(Ok(Some(rel))) => {
            self.toast = Some((
                format!("Versi v{} tersedia — buka menu", rel.version),
                Instant::now(),
                4.0,
            ));
            self.update = UpdateState::Available(rel);
        }
        update::Event::Checked(_) => self.update = UpdateState::Idle,
        update::Event::Downloaded(Ok(path)) => match update::apply(&path) {
            Ok(()) => self.quit = true,
            Err(e) => {
                self.toast = Some((format!("Gagal memasang update: {e}"), Instant::now(), 5.0));
                self.update = UpdateState::Failed(e);
            }
        },
        update::Event::Downloaded(Err(e)) => {
            self.toast = Some((format!("Gagal mengunduh update: {e}"), Instant::now(), 5.0));
            self.update = UpdateState::Failed(e);
        }
    }
}
```

- [ ] **Step 4: Baris menu dan label versi**

Sebelum `menu_sep(ui);` di `main.rs:4010` (setelah "Sembunyikan sampai ganti lagu"):

```rust
let state = self.update.clone();
match state {
    UpdateState::Available(rel) => {
        let label = format!("Perbarui ke v{}", rel.version);
        if menu_row(ui, &label, Some(("baru", MINT)), false) {
            self.update = UpdateState::Downloading;
            update::spawn_download(self.update_tx.clone(), ctx.clone(), rel);
        }
    }
    UpdateState::Downloading => {
        menu_row(ui, "Mengunduh update…", None, false);
    }
    _ => {
        let cur = format!("v{}", update::VERSION);
        if menu_row(ui, "Cek pembaruan", Some((&cur, DIM)), false) {
            self.update = UpdateState::Checking;
            update::spawn_check(self.update_tx.clone(), ctx.clone());
        }
    }
}
```

Setelah baris "Keluar" (`main.rs:4012-4015`), tambahkan:

```rust
menu_info(ui, &format!("Floating Lyrics v{}", update::VERSION));
```

- [ ] **Step 5: Badge di tombol `⋮`**

Setelah `paint_icon(... Icon::Dots ...)` di `main.rs:2431-2436`:

```rust
if matches!(self.update, UpdateState::Available(_)) {
    painter.circle_filled(menu_rect_local.right_top() + egui::vec2(-7.0, 7.0), 3.0, MINT);
}
```

- [ ] **Step 6: Build dan test**

Run: `cargo check`, lalu `cargo test`
Expected: PASS semua test lama dan baru.

- [ ] **Step 7: Commit**

```bash
git add src/main.rs
git commit -m "feat: tampilkan versi dan tombol pembaruan di menu"
```

---

### Task 4: Dokumentasi

**Files:**
- Modify: `README.md` (bagian Fitur dan Catatan)
- Modify: `AGENTS.md` (langkah rilis)

**Interfaces:**
- Consumes: perilaku dari Task 1-3.
- Produces: tidak ada.

- [ ] **Step 1: README**

Tambah bullet fitur:

```markdown
- **Versi & pembaruan** — versi tampil di menu; bila ada rilis baru, menu menawarkan
  `Perbarui ke vX.Y.Z` dan aplikasi mengganti dirinya sendiri lalu restart.
```

Tambah catatan: update memerlukan koneksi internet, mempertahankan `config.json`, dan gagal dengan pesan bila folder exe tidak bisa ditulisi.

- [ ] **Step 2: AGENTS.md**

Di bagian "Saat user minta push/rilis", langkah 2, tambahkan: naikkan `version` di `Cargo.toml` sesuai aturan versi sebelum build, karena versi itu yang tampil dan dipakai pembaruan otomatis.

- [ ] **Step 3: Commit**

```bash
git add README.md AGENTS.md
git commit -m "docs: catat versi dan pembaruan otomatis"
```

---

### Task 5: Verifikasi end-to-end

**Files:** tidak ada perubahan permanen.

- [ ] **Step 1: Uji tampilan**

Run: `cargo build --release --target-dir "D:\floating-lyrics\target"`, lalu buka exe.
Expected: menu menampilkan `Floating Lyrics v1.2.0`; baris `Cek pembaruan` dengan hint `v1.2.0`; tidak ada baris update (rilis terakhir masih v1.1.1).

- [ ] **Step 2: Uji alur update sungguhan**

1. Ubah sementara `Cargo.toml` ke `version = "1.1.0"`.
2. `cargo build --release --target-dir target-fl-test`.
3. Jalankan exe hasil build, buka menu, tunggu cek selesai.
4. Expected: toast `Versi v1.1.1 tersedia`, titik mint di `⋮`, baris `Perbarui ke v1.1.1`.
5. Klik baris itu. Expected: baris berubah `Mengunduh update…`, lalu aplikasi menutup dan versi baru terbuka; `config.json` tetap ada; exe lama tersimpan sebagai `floating-lyrics.old.exe` di folder yang sama dan terhapus pada peluncuran berikutnya.
6. Kembalikan `Cargo.toml` ke `1.2.0`, hapus `target-fl-test`.

- [ ] **Step 3: Uji jalur gagal**

Jalankan exe dari folder read-only (atau cabut koneksi), klik `Perbarui`. Expected: toast galat, aplikasi tetap jalan, exe lama utuh, menu kembali menawarkan `Cek pembaruan`.

- [ ] **Step 4: Verifikasi akhir**

Run: `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.
Expected: semua lulus. Berhenti; jangan push.

---

## Self-review

- Cakupan spec: versi di menu (Task 3), cek senyap + toast + badge (Task 3), unduh dan pasang (Task 2-3), gagal pasang (Task 3), cleanup `*.old.exe` (Task 2), dokumentasi (Task 4), uji nyata (Task 5).
- Nama dan tipe konsisten: `Release`, `Event`, `UpdateState`, `update::VERSION`, `spawn_check`, `spawn_download`, `apply`, `cleanup_old`.
- Tidak ada dependency baru; `Cargo.lock` ikut berubah hanya karena versi paket.
- Catatan: spec menyebut versi `1.1.1`; diubah ke `1.2.0` karena fitur baru = minor menurut `AGENTS.md`. Spec sudah diperbarui.
