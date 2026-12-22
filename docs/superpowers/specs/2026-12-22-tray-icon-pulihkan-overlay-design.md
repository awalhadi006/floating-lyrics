# Desain: tray icon + taskbar untuk kontrol visibilitas overlay (2026-12-22)

Status: draft, menunggu persetujuan.

## Maksud

"Sembunyikan sampai ganti lagu" membuat overlay tidak bisa dikembalikan secara
manual, dan klik ikon taskbar tidak me-minimize overlay. Dua perbaikan: tray icon
(pegangan permanen: indikator "sedang jalan", pulihkan, jalan keluar) dan taskbar
(klik ikon = minimize/restore standar). Tanpa dependency baru.

## Kondisi sekarang

- "Sembunyikan sampai ganti lagu" mengeset `self.hidden = true` (main.rs:4778).
  Saat `hidden`, seluruh blok render dilewati (main.rs:5095) dan
  `hit::set_full_passthrough(true)` (main.rs:5056) membuat seluruh window tembus
  klik — tidak bisa diklik atau difokus.
- Pemulih satu-satunya adalah tombol `H` (main.rs:4911) yang butuh fokus window.
  Window tersembunyi tidak bisa difokus, jadi `H` tidak terjangkau.
- `hidden` otomatis `false` lagi saat lagu berganti (main.rs:1426).
- Window dibuat `with_taskbar(false)`, jadi tidak ada tombol taskbar sebagai
  pegangan. Minimize memang bisa dipulihkan lewat taskbar, tapi hide ≠ minimize.
- Ikon app sudah di-embed sebagai resource id 1 dan dimuat lewat `LoadImageW`
  di `hit::set_window_icon` (hit.rs:351).

## Approaches

| Opsi | Cara | Trade-off |
|---|---|---|
| **Tray icon** (dipilih) | `Shell_NotifyIconW`; klik kiri pulihkan, klik kanan menu (Tampilkan/Keluar) | Paling jelas + indikator jalan + jalan keluar. Lebih banyak kode (ikon, menu tray). |
| Global hotkey | `RegisterHotKey` (`Ctrl+Alt+H`) toggle hidden | Paling kecil. Tapi pengguna harus ingat kombonya. |
| Relaunch-to-restore | Mutex single-instance; exe kedua menyuruh instance pertama tampil | Natural. Butuh deteksi single-instance di `main`. |

Dipilih tray icon: memenuhi kebutuhan inti (pulihkan) sekaligus menutup celah
lain — saat overlay tersembunyi tidak ada cara keluar aplikasi sama sekali.
Kekhawatiran lama "tray butuh dependency tambahan" sudah tidak berlaku: semua
API yang dibutuhkan ada di feature `windows` yang sudah aktif (`Win32_UI_Shell`,
`Win32_UI_WindowsAndMessaging`, `Win32_System_LibraryLoader`,
`Win32_UI_Input_KeyboardAndMouse`).

## Design

### Perilaku

- Tray icon **selalu tampil** selama aplikasi berjalan (indikator + jalan keluar).
- Klik kiri → pulihkan overlay (`hidden = false`).
- Klik kanan → menu popup: `Tampilkan` (pulihkan) dan `Keluar`.
- Tooltip: `Floating Lyrics`.
- Tidak ada toggle config (YAGNI; bisa ditambah nanti kalau diminta).

### Implementasi

#### 1. Ikon tray

Pakai ikon yang sama dengan window. Refactor `set_window_icon` (hit.rs:351)
menjadi helper `hit::load_app_icon() -> Option<HICON>` (LoadImageW dari resource
id 1), dipakai oleh `set_window_icon` dan tray.

#### 2. `Shell_NotifyIconW`

`NIM_ADD` dengan `NOTIFYICONDATAW`:

- `hWnd` = HWND overlay (sudah ada di `hit::hwnd()`, hit.rs:175).
- `uID` = 1, `uFlags` = `NIF_MESSAGE | NIF_ICON | NIF_TIP`.
- `uCallbackMessage` = `WM_APP + 1`.
- `hIcon` = dari `load_app_icon()`.
- `szTip` = `Floating Lyrics`.

#### 3. Menangani klik tray

Tray mengirim `WM_APP + 1` ke `hWnd`; `lParam` = pesan mouse. `subclass_proc`
(hit.rs:216) menangani:

- `lParam == WM_LBUTTONUP` → set flag `SHOW`.
- `lParam == WM_RBUTTONUP` → `TrackPopupMenu` dengan menu popup dua item
  (`Tampilkan` = id 1, `Keluar` = id 2), setelah `SetForegroundWindow(hwnd)`.
- `WM_COMMAND` dari menu → `LOWORD(wparam) == 1` → `SHOW`; `== 2` → `QUIT`.

Menu: `CreatePopupMenu` + `AppendMenuW(MF_STRING)` + `TrackPopupMenu` +
`DestroyMenu`; posisi dari `GetCursorPos`.

#### 4. Flag ke UI

Tambah statis di `hit.rs` (pola `PASSTHROUGH`/`FULL` yang sudah ada):

```rust
static SHOW: AtomicBool = AtomicBool::new(false);
static QUIT: AtomicBool = AtomicBool::new(false);
```

Getter `hit::take_show()` / `hit::take_quit()` (swap false, kembalikan nilai).
`main.rs` poll tiap frame di `ui()`:

- `take_show()` → `self.hidden = false`.
- `take_quit()` → `self.quit = true` (jalur quit yang sudah ada).

#### 5. Pemasangan & pembersihan

- `tray::install()` dipanggil setelah `hit::install` (HWND sudah ada).
- `NIM_DELETE` saat quit/`Drop` supaya ikon tidak menggantung.

## Taskbar: klik ikon = minimize

### Masalah

Klik ikon taskbar tidak me-minimize overlay; window tetap di layar. Penyebab:
`enforce_borderless` (hit.rs:291-297) membuang `WS_MINIMIZEBOX`. Tanpa flag itu
taskbar tidak menawarkan minimize saat tombolnya diklik (klik hanya mengaktifkan
window). Tombol `−` di header tetap jalan karena memanggil
`ViewportCommand::Minimized(true)` langsung (main.rs:3121), melewati cek taskbar.

### Perubahan

1. `enforce_borderless`: jangan buang `WS_MINIMIZEBOX | WS_MAXIMIZEBOX`. Border/
   shadow hantu datang dari `WS_THICKFRAME`/`WS_CAPTION` + DWM, yang sudah
   dimatikan `strip_dwm_frame`; flag minimize tidak menggambar frame, jadi aman.
2. (opsional) pertahankan `WS_SYSMENU` supaya klik kanan taskbar menampilkan menu
   konteks (Minimize/Close). Kalau memicu masalah, biarkan tetap terbuang.

### Nuansa aktivasi

Klik taskbar hanya me-minimize window yang sedang foreground (perilaku standar
Windows). Overlay mulai `with_active(false)`, jadi klik pertama mengaktifkan,
klik kedua me-minimize. Kalau ingin klik pertama langsung minimize, itu bukan
perilaku standar; lihat Risiko.

## File disentuh

- `src/hit.rs`: `load_app_icon()` (refactor dari `set_window_icon`), penanganan
  `WM_APP + 1` + `WM_COMMAND` di `subclass_proc`, statis `SHOW`/`QUIT`, getter,
  `enforce_borderless` (jangan buang `WS_MINIMIZEBOX`).
- `src/tray.rs` (baru): `install()`, `remove()`, `Shell_NotifyIconW`, menu popup.
- `src/main.rs`: panggil `tray::install` saat start, poll flag tiap frame,
  `tray::remove` saat quit.
- `Cargo.toml`: tidak berubah (feature sudah ada).

## Non-goal

- Tidak ada global hotkey atau single-instance (alternatif yang ditolak).
- Tidak ada toggle config untuk mematikan tray.
- Tidak mengubah perilaku "Sembunyikan sampai ganti lagu" itu sendiri (tetap
  auto-muncul saat lagu ganti).
- Tidak menambah dependency baru.

## Verifikasi

- Manual: klik "Sembunyikan sampai ganti lagu" → overlay hilang & tembus klik →
  klik kiri tray → overlay muncul lagi. Klik kanan tray → `Tampilkan` memunculkan,
  `Keluar` menutup aplikasi dan ikon tray hilang.
- Manual: restart aplikasi, ikon tray tidak duplikat (tidak ada sisa ikon).
- Manual: tutup lewat menu overlay "Keluar" → ikon tray ikut hilang.
- Manual: klik ikon taskbar saat overlay foreground → overlay minimize; klik lagi
  → restore. Ghost border/shadow tidak muncul lagi (strip_dwm_frame tetap aktif).
- `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko

- Tray callback memakai HWND overlay yang `with_active(false)`; `TrackPopupMenu`
  tetap perlu `SetForegroundWindow` dulu supaya menu bisa ditutup dengan klik di
  luar. Kalau menu tray tidak menutup benar, ganti ke message-only window
  (`HWND_MESSAGE`) di `tray.rs`.
- `Shell_NotifyIconW` butuh `NIM_SETVERSION` (`NOTIFYICON_VERSION_4`) untuk
  perilaku modern di Win10/11; tanpa itu tooltip/balon mungkin berbeda. Kalau
  tooltip tidak muncul, tambahkan `NIM_SETVERSION`.
- Kalau mempertahankan `WS_MINIMIZEBOX` mengembalikan border/shadow (seharusnya
  tidak, karena `strip_dwm_frame` tetap aktif), fallback: tangkap
  `WM_SYSCOMMAND`/`SC_MINIMIZE` di `subclass_proc` dan teruskan ke
  `ViewportCommand::Minimized(true)` lewat flag.
- Klik pertama hanya mengaktifkan, bukan langsung minimize (perilaku standar).
  Kalau pengguna mau klik-langsung-minimize, itu butuh pendekatan beda (mis.
  jadikan tray icon sebagai jalur minimize utama), bukan bagian spec ini.
