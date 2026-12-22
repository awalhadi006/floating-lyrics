# Plan: game mode — sembunyikan otomatis saat layar penuh (Task 9)

Spec: `docs/superpowers/specs/2026-12-22-game-mode-design.md`
Scope: `src/config.rs`, `src/hit.rs`, `src/main.rs`. `Cargo.toml` tidak berubah.

## Tujuan

Saat `game_mode` aktif dan window foreground lain layar penuh → overlay disembunyikan otomatis; muncul kembali saat game keluar layar penuh. Sembunyikan manual tetap prioritas.

## Task 1 — Config `game_mode` (`config.rs`)

Tambah field di `Config` (dekat `clear_mode`, config.rs:38):

```rust
/// Sembunyikan overlay otomatis saat game layar penuh di foreground.
pub game_mode: bool,
```

Default `false` di `Config::default()` (config.rs:41-73). Serialize otomatis lewat serde (sudah ada derive). Tidak butuh migrasi config lama — default false saat field hilang.

## Task 2 — Deteksi fullscreen foreground (`hit.rs`)

```rust
/// Apakah window foreground saat ini adalah window lain yang layar penuh.
pub fn foreground_is_fullscreen() -> bool;
```

Implementasi:
- `GetForegroundWindow()` → kalau 0 atau HWND aplikasi sendiri (`hit::hwnd()`) → `false`.
- `GetWindowRect()` → rect window foreground.
- `MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)` → `GetMonitorInfoW()` → rect monitor.
- Hitung overlap window vs monitor; ≥90% → `true`, else `false`.

Butuh import: `Win32_Foundation`, `Win32_Graphics_Dwm` (sudah ada), `Win32_UI_WindowsAndMessaging` (sudah ada) untuk `GetForegroundWindow`, `GetWindowRect`, `MonitorFromWindow`, `GetMonitorInfoW`, `MONITORINFO`.

## Task 3 — State + polling di `App` (`main.rs`)

Tambah field di `App` (dekat `drag_anchor`, main.rs:1132):

```rust
game_detected: bool,
last_game_check: Instant,
```

Inisialisasi di constructor (~main.rs:1387): `game_detected: false`, `last_game_check: Instant::now()`.

Di awal `fn ui()` (main.rs:4845), setelah `enforce_borderless()`:

```rust
if self.cfg.game_mode {
    let now = Instant::now();
    if now - self.last_game_check >= Duration::from_secs(1) {
        self.last_game_check = now;
        self.game_detected = hit::foreground_is_fullscreen();
    }
}
```

Butuh `use std::time::Instant;` (sudah ada di file).

## Task 4 — Render gate (`main.rs`)

Ubah baris 5095:

```rust
if !self.hidden {
```

menjadi:

```rust
let game_hiding = self.cfg.game_mode && self.game_detected;
if !self.hidden && !game_hiding {
```

Tidak perlu sentuh passthrough: saat `game_hiding`, `show_chrome` false → `set_full_passthrough(true)` (main.rs:5056), window tetap click-through.

## Verifikasi

- Manual: nyalakan `game_mode` di config.json, buka aplikasi/game layar penuh → overlay hilang. Keluar fullscreen → overlay muncul.
- Manual: game mode aktif, tekan `H` → sembunyi manual tetap bekerja (game mode tidak override).
- Manual: restart aplikasi, `game_mode` tetap terbaca dari config.json.
- `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko

- Window maximized (bukan benar-benar fullscreen) bisa terdeteksi fullscreen karena overlap ≥90%. Ambang 90% sudah jaga sebagian; kalau masih terlalu sensitif, naikkan ke 95% atau deteksi style `WS_MAXIMIZE` bukan cuma rect.
- Polling 1 detik → munculnya overlay sedikit telat setelah keluar game. Bisa turunkan ke 500 ms jika perlu.
- Belum ada test otomatis (memerlukan HWND windows); verifikasi manual.
