use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, WM_NCHITTEST};

static PASSTHROUGH: AtomicBool = AtomicBool::new(false);
static TOOLBAR_H: AtomicI32 = AtomicI32::new(32);

pub fn set_passthrough(on: bool) {
    PASSTHROUGH.store(on, Ordering::Relaxed);
}

pub fn set_toolbar_height(px: i32) {
    TOOLBAR_H.store(px, Ordering::Relaxed);
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCHITTEST && PASSTHROUGH.load(Ordering::Relaxed) {
        let raw = lparam.0 as u32;
        let y = ((raw >> 16) & 0xFFFF) as u16 as i16 as i32;
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok()
            && y >= rect.top + TOOLBAR_H.load(Ordering::Relaxed)
        {
            // HTTRANSPARENT: klik diteruskan ke window di bawahnya.
            return LRESULT(-1);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

pub fn install(ctx: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = ctx.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(h) = handle.as_raw() {
        let hwnd = HWND(h.hwnd.get() as *mut core::ffi::c_void);
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(subclass_proc), 1, 0);
        }
    }
}
