# Desain: game mode — sembunyikan otomatis saat layar penuh (2026-12-22)

Status: draft, menunggu persetujuan.

## Maksud

Saat pengguna bermain game layar penuh, overlay Floating Lyrics tetap terlihat di
atas game dan mengganggu. Game mode menyembunyikan overlay otomatis saat window
foreground lain berjalan layar penuh, dan menampilkannya kembali saat game
keluar layar penuh.

## Kondisi sekarang

- `self.hidden` (main.rs:4778) menyembunyikan overlay; saat `true`, blok render
  dilewati (main.rs:5095) dan seluruh window click-through
  (`set_full_passthrough(true)`, main.rs:5056).
- `hidden` di-set `false` saat lagu berganti (main.rs:1426) dan tombol `H`
  (main.rs:4911-4912).
- Loop UI `fn ui()` di main.rs:4845 dipanggil tiap frame.
- `hit.rs` sudah punya API Windows (`hwnd()`, `enforce_borderless()`,
  `set_full_passthrough()`).

## Perilaku

- Config baru `game_mode: bool` (default `false`).
- Saat `game_mode` aktif dan window foreground lain layar penuh → overlay
  disembunyikan (sama seperti `hidden = true` tapi otomatis).
- Saat game keluar layar penuh → overlay muncul kembali.
- Sembunyikan manual (`H` / menu) tetap prioritas; game mode tidak override.
- Tidak ada tombol toggle di UI (hanya config, bisa ditambah nanti).

## Implementasi

### 1. Config (`config.rs`)

Tambah field:

```rust
/// Sembunyikan overlay otomatis saat game layar penuh di foreground.
pub game_mode: bool,
```

Default `false` di `Config::default()` (main.rs:42-73). Serialize/deserialize
otomatis lewat serde (sudah ada derive).

### 2. Deteksi fullscreen foreground (`hit.rs`)

```rust
/// Apakah window foreground saat ini adalah window lain yang layar penuh.
pub fn foreground_is_fullscreen() -> bool;
```

Implementasi: `GetForegroundWindow()` → `GetWindowRect()` → `MonitorFromWindow()`
+ `GetMonitorInfoW()` untuk ambil rect monitor → hitung coverage window terhadap
monitor (≥90% dianggap fullscreen). Kalau foreground adalah HWND aplikasi
sendiri → `false`.

### 3. State di `App` (`main.rs`)

Tambah field di struct `App` (dekat `drag_anchor`, main.rs:1132):

```rust
/// Game mode terakhir kali terdeteksi fullscreen.
game_detected: bool,
/// Waktu pengecekan game mode terakhir.
last_game_check: Instant,
```

Inisialisasi di constructor (~main.rs:1387): `game_detected: false`,
`last_game_check: Instant::now()`.

### 4. Polling di `ui()` (`main.rs`)

Di awal `fn ui()`, tiap ~1 detik:

```rust
if self.cfg.game_mode {
    let now = Instant::now();
    if now - self.last_game_check >= Duration::from_secs(1) {
        self.last_game_check = now;
        self.game_detected = hit::foreground_is_fullscreen();
    }
}
```

### 5. Render gate (`main.rs`)

Ubah baris 5095 dari:

```rust
if !self.hidden {
```

menjadi:

```rust
let game_hiding = self.cfg.game_mode && self.game_detected;
if !self.hidden && !game_hiding {
```

Passthrough otomatis: saat `game_hiding`, `show_chrome` false →
`set_full_passthrough(true)` (main.rs:5056), window tetap click-through.

### File disentuh

- `src/config.rs`: field `game_mode` + default.
- `src/hit.rs`: `foreground_is_fullscreen()`.
- `src/main.rs`: field `game_detected`/`last_game_check`, polling di `ui()`,
  render gate di baris 5095.
- `Cargo.toml`: tidak berubah (API sudah ada di feature `windows`).

## Non-goal

- Tidak ada tombol toggle di UI menu (config saja).
- Tidak deteksi judul game tertentu; cuma fullscreen foreground.
- Tidak menyimpan state game mode per lagu.

## Verifikasi

- Manual: nyalakan `game_mode` di config, buka aplikasi/game layar penuh →
  overlay hilang. Keluar fullscreen → overlay muncul.
- Manual: game mode aktif, sembunyi manual dengan `H` → tetap sembunyi (game
  mode tidak override manual hide).
- Manual: restart aplikasi, `game_mode` tetap terbaca dari config.json.
- `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko

- Deteksi fullscreen via window rect × monitor rect bisa false-positive pada
  window maximized (bukan benar-benar fullscreen). Fallback: ambang coverage
  ≥90% area monitor.
- Multi-monitor: `MonitorFromWindow` menangani dengan benar.
- Polling 1 detik bisa terasa sedikit lama saat game ditutup. Dapat disesuaikan
  ke 500 ms jika terasa lambat.
