use std::sync::atomic::{AtomicBool, Ordering};

use crate::hit;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    ITaskbarList, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetForegroundWindow, MF_STRING,
    SetForegroundWindow, TrackPopupMenu, TPM_LEFTALIGN, TPM_RIGHTBUTTON,
};

const CLSID_TASKBAR_LIST: GUID = GUID::from_u128(0x56fdf344_fd6d_11d0_958a_006097c9a090);
static IN_TRAY: AtomicBool = AtomicBool::new(false);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Tampilkan/sembunyikan tombol window di taskbar.
fn set_taskbar_visible(visible: bool) {
    let Some(hwnd) = hit::hwnd() else {
        return;
    };
    let list: ITaskbarList = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        match CoCreateInstance(
            &CLSID_TASKBAR_LIST,
            None::<&windows::core::IUnknown>,
            CLSCTX_INPROC_SERVER,
        ) {
            Ok(l) => l,
            Err(_) => return,
        }
    };
    unsafe {
        if list.HrInit().is_err() {
            return;
        }
        let _ = if visible {
            list.AddTab(hwnd)
        } else {
            list.DeleteTab(hwnd)
        };
    }
}

/// Sinkronkan mode tray: di tray hanya ikon tray (taskbar hilang),
/// di luar tray hanya taskbar (ikon tray hilang).
pub fn sync(in_tray: bool) {
    if IN_TRAY.swap(in_tray, Ordering::Relaxed) == in_tray {
        return;
    }
    if in_tray {
        set_taskbar_visible(false);
        if !install() {
            set_taskbar_visible(true);
        }
    } else {
        remove();
        set_taskbar_visible(true);
    }
}

/// Pasang ikon tray: indikator jalan, pulihkan overlay, dan keluar.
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
            // Popup menu butuh foreground supaya bisa ditutup saat klik di luar;
            // setelah menu selesai kembalikan fokus agar overlay tray tidak
            // menahan ketikan user.
            let prev = GetForegroundWindow();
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
            if GetForegroundWindow() == hwnd && prev.0 != std::ptr::null_mut() && prev != hwnd {
                let _ = SetForegroundWindow(prev);
            }
        }
        let _ = DestroyMenu(menu);
    }
}
