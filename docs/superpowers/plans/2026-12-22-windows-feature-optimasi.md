# Plan: optimasi fitur crate `windows` (audit)

Status: selesai (audit). Tidak ada perubahan `Cargo.toml`.

## Tujuan

Verifikasi apakah modul crate `windows` yang diaktifkan semuanya terpakai, dan
matikan yang tidak terpakai untuk memperkecil binary.

## Hasil audit

Semua 10 modul terpakai:

| Modul | File yang memakainya |
|-------|---------------------|
| `Foundation` | hit.rs, media.rs |
| `Media_Control` | media.rs |
| `Win32_Foundation` | hit.rs |
| `Win32_Graphics_Dwm` | hit.rs |
| `Win32_System_Com` | media.rs |
| `Win32_System_LibraryLoader` | hit.rs |
| `Win32_UI_Controls_Dialogs` | main.rs |
| `Win32_UI_Input_KeyboardAndMouse` | hit.rs |
| `Win32_UI_Shell` | tray.rs (Task 8) |
| `Win32_UI_WindowsAndMessaging` | hit.rs |

Tidak ada modul yang bisa dimatikan saat ini.

## File disentuh

Tidak ada. `Cargo.toml` tidak berubah.

## Catatan untuk masa depan

Jika Task 8 (tray icon) tidak dilanjutkan, matikan `Win32_UI_Shell` di
`Cargo.toml`. Jika dialog file (`GetOpenFileNameW`) dihapus, matikan
`Win32_UI_Controls_Dialogs`.

## Verifikasi

- `cargo check` lolos tanpa perubahan.

## Estimasi

Selesai (audit only).
