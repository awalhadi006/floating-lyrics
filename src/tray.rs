use crate::hit;
use windows::core::PCWSTR;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, MF_STRING, SetForegroundWindow,
    TrackPopupMenu, TPM_LEFTALIGN, TPM_RIGHTBUTTON,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Pasang ikon tray permanen: indikator jalan, pulihkan overlay, dan keluar.
pub fn install() -> bool {
    let Some(hwnd) = hit::hwnd() else {
        return false;
    };
    let Some(icon) = hit::load_app_icon() else {
        return false;
    };
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: hit::TRAY_MSG,
        hIcon: icon,
        ..Default::default()
    };
    let tip = wide("Floating Lyrics");
    data.szTip[..tip.len()].copy_from_slice(&tip);
    unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() }
}

pub fn remove() {
    let Some(hwnd) = hit::hwnd() else {
        return;
    };
    let data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

/// Menu klik kanan tray: `Tampilkan` (id 1) / `Keluar` (id 2).
/// Pilihan dikirim balik sebagai `WM_COMMAND` ke hwnd overlay.
pub fn show_menu() {
    let Some(hwnd) = hit::hwnd() else {
        return;
    };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let show = wide("Tampilkan");
        let quit = wide("Keluar");
        let _ = AppendMenuW(menu, MF_STRING, 1, PCWSTR(show.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, 2, PCWSTR(quit.as_ptr()));
        let mut pos = POINT::default();
        if GetCursorPos(&mut pos).is_ok() {
            let _ = SetForegroundWindow(hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_RIGHTBUTTON,
                pos.x,
                pos.y,
                None,
                hwnd,
                None,
            );
        }
        let _ = DestroyMenu(menu);
    }
}
