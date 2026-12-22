# Plan: tray icon + taskbar minimize (Task 8)

Spec: `docs/superpowers/specs/2026-12-22-tray-icon-pulihkan-overlay-design.md`
Scope: `src/hit.rs`, `src/tray.rs` (baru), `src/main.rs`. `Cargo.toml` tidak berubah.

## Tujuan

Tray icon selalu tampil (indikator + pulihkan + keluar) dan klik ikon taskbar
me-minimize overlay (sekarang tidak terjadi karena `WS_MINIMIZEBOX` dibuang).

## Keputusan

- Klik kiri tray → pulihkan (`hidden = false`). Klik kanan → menu `Tampilkan` /
  `Keluar`. Tooltip `Floating Lyrics`.
- Perilaku taskbar = standar Windows: klik pertama aktifkan, klik kedua minimize.
  Tidak ada "klik-langsung-minimize".
- Flag ke UI lewat atomik pola `PASSTHROUGH`/`FULL` yang sudah ada di `hit.rs`.

## Task 1 — `hit.rs`: `load_app_icon` + flag + tray msg

Refactor `set_window_icon` (hit.rs:351): pisahkan bagian `LoadImageW` jadi helper
publik:

```rust
/// Ikon resource id 1 (assets/app.rc). None kalau gagal dimuat.
pub fn load_app_icon() -> Option<HICON>;
```

`set_window_icon` tetap, tapi pakai `load_app_icon()`.

Tambah statis + getter (pola `PASSTHROUGH`, hit.rs:10):

```rust
static SHOW: AtomicBool = AtomicBool::new(false);
static QUIT: AtomicBool = AtomicBool::new(false);
pub fn take_show() -> bool; // swap(false), kembalikan nilai
pub fn take_quit() -> bool;
```

Di `subclass_proc` (hit.rs:216), tangani:
- `msg == WM_APP + 1` (callback tray): `lParam == WM_LBUTTONUP` → `SHOW.store(true)`;
  `lParam == WM_RBUTTONUP` → panggil `tray::show_menu()`.
- `msg == WM_COMMAND`: `LOWORD(wparam) == 1` → `SHOW`; `== 2` → `QUIT`.

Konstanta `WM_APP + 1` = `const TRAY_MSG: u32` (simpan di `hit.rs` atau `tray.rs`,
dipakai keduanya).

## Task 2 — `hit.rs`: jangan buang `WS_MINIMIZEBOX`

`enforce_borderless` (hit.rs:291): hapus `WS_MINIMIZEBOX`/`WS_MAXIMIZEBOX` dari
`strip`. Border/shadow hantu datang dari `WS_CAPTION`/`WS_THICKFRAME` + DWM (sudah
dimatikan `strip_dwm_frame`, hit.rs:317), jadi flag minimize aman.

## Task 3 — `src/tray.rs` (baru)

Modul baru, dideklarasikan di `main.rs` (`mod tray;`).

```rust
pub fn install() -> bool;   // NIM_ADD; hWnd dari hit::hwnd()
pub fn remove();            // NIM_DELETE
pub fn show_menu();         // CreatePopupMenu + TrackPopupMenu (Tampilkan/Keluar)
```

- `NOTIFYICONDATAW` dengan `hWnd = hit::hwnd()`, `uID = 1`,
  `uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP`, `uCallbackMessage = TRAY_MSG`,
  `hIcon = load_app_icon()`, `szTip = "Floating Lyrics"`.
- `show_menu`: `SetForegroundWindow` dulu, `TrackPopupMenu` di `GetCursorPos`,
  item `Tampilkan` (id 1) + `Keluar` (id 2), lalu `DestroyMenu`.
- Opsional: `NIM_SETVERSION` (`NOTIFYICON_VERSION_4`) untuk perilaku Win10/11.

## Task 4 — `main.rs`: pasang + poll + bersihkan

- Setelah `hit::install` (cari titik panggilnya, ~`install` di awal) → `tray::install()`.
- Di `ui()` (dekat poll `search_rx`, main.rs:4914) tiap frame:
  `if hit::take_show() { self.hidden = false; }`
  `if hit::take_quit() { self.quit = true; }` (pakai jalur quit yang ada).
- Saat quit → `tray::remove()`.

## Verifikasi

- Manual: "Sembunyikan sampai ganti lagu" → overlay hilang & tembus → klik kiri tray
  → muncul lagi. Klik kanan tray → `Tampilkan` memunculkan, `Keluar` menutup + ikon
  hilang.
- Manual: restart, ikon tray tidak duplikat. Tutup lewat menu overlay "Keluar" →
  ikon tray ikut hilang.
- Manual: klik ikon taskbar saat foreground → minimize; klik lagi → restore; tanpa
  ghost border/shadow.
- `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko / yang belum dicek

- `TrackPopupMenu` di HWND overlay yang `with_active(false)` perlu `SetForegroundWindow`
  dulu supaya menu menutup dengan klik di luar. Kalau tetap macet, ganti ke
  message-only window (`HWND_MESSAGE`) di `tray.rs` — fallback sudah ditulis di spec.
- Kalau mempertahankan `WS_MINIMIZEBOX` mengembalikan border/shadow (seharusnya
  tidak), fallback: tangkap `SC_MINIMIZE` di `subclass_proc` dan teruskan ke
  `ViewportCommand::Minimized(true)`.
- Belum ada test otomatis (Windows GUI); semua verifikasi manual.
