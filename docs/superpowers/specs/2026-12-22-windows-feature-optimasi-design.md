# Desain: optimasi fitur crate `windows` (2026-12-22)

Status: draft, menunggu persetujuan.

## Maksud

Crate `windows` (binding Win32 API) memaksa kompilasi semua modul yang diaktifkan di
`Cargo.toml`, meski hanya sebagian yang dipakai. Matikan modul yang tidak terpakai
supaya kompilasi lebih cepat dan binary sedikit lebih kecil.

## Kondisi sekarang

`Cargo.toml` aktifkan 10 modul:

- `Foundation`
- `Media_Control`
- `Win32_Foundation`
- `Win32_Graphics_Dwm`
- `Win32_System_Com`
- `Win32_System_LibraryLoader`
- `Win32_UI_Controls_Dialogs`
- `Win32_UI_Input_KeyboardAndMouse`
- `Win32_UI_Shell`
- `Win32_UI_WindowsAndMessaging`

Diguna di kode:

| Modul | Diguna di | Untuk |
|-------|-----------|-------|
| `Foundation` | hit.rs, media.rs | HWND, WPARAM, LPARAM, LRESULT |
| `Media_Control` | media.rs | SMTC session manager |
| `Win32_Foundation` | hit.rs | dasar tipe Windows |
| `Win32_Graphics_Dwm` | hit.rs | `strip_dwm_frame` |
| `Win32_System_Com` | media.rs | `CoInitializeEx` |
| `Win32_System_LibraryLoader` | hit.rs | `GetModuleHandleW`, `LoadImageW` |
| `Win32_UI_Controls_Dialogs` | main.rs | `GetOpenFileNameW`, `GetSaveFileNameW` |
| `Win32_UI_Input_KeyboardAndMouse` | hit.rs | `SetForegroundWindow`, `GetCursorPos` |
| `Win32_UI_Shell` | tray.rs (Task 8) | `Shell_NotifyIconW`, `NOTIFYICONDATAW` |
| `Win32_UI_WindowsAndMessaging` | hit.rs | pesan window, subclass, ikon |

Semua 10 modul terpakai. Tidak ada yang bisa dimatikan sepenuhnya saat ini.

## Perubahan

Tidak ada perubahan `Cargo.toml` saat ini — semua modul sudah terpakai. Spec ini
ditulis untuk mencatat:

1. Audit selesai: semua 10 modul digunakan.
2. Jika di masa depan fitur tertentu dihapus (mis. Task 8 tray tidak dilanjutkan),
   modul terkait (`Win32_UI_Shell`) bisa dimatikan di `Cargo.toml`.
3. Tidak ada perubahan kode.

## Non-goal

- Tidak mengubah fungsi atau perilaku aplikasi.
- Tidak mencoba "pipil" fungsi satu per satu dalam satu modul (tidak didukung crate
  `windows`).

## Verifikasi

- `cargo check` — harus tetap lolos tanpa perubahan fitur.
- Tidak ada perubahan ukuran binary saat ini (semua modul tetap aktif).
