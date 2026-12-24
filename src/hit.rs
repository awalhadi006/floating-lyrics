use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, WM_APP, WM_COMMAND, WM_LBUTTONUP, WM_NCACTIVATE, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCPAINT, WM_RBUTTONUP,
};

static PASSTHROUGH: AtomicBool = AtomicBool::new(false);
static FULL: AtomicBool = AtomicBool::new(false);
static SHOW: AtomicBool = AtomicBool::new(false);
static QUIT: AtomicBool = AtomicBool::new(false);
pub const TRAY_MSG: u32 = WM_APP + 1;
static HEADER_H: AtomicI32 = AtomicI32::new(0);
static FOOTER_H: AtomicI32 = AtomicI32::new(0);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Area tombol panel "lirik tidak ditemukan" (px fisik), tetap bisa diklik
/// walau mode klik-tembus aktif. Nol = tidak ada panel.
static PANEL: [AtomicI32; 4] = [
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
];

/// Window overlay sedang jadi foreground (diaktifkan lewat taskbar / Alt+Tab).
pub fn is_foreground() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let raw = WINDOW.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    unsafe { GetForegroundWindow().0 as isize == raw }
}

/// User sedang memegang tepi window: Windows sedang menjalankan sizing loop
/// dan mouse di-capture ke window ini. Dipakai supaya chrome tidak sempat
/// fade-out saat drag berhenti sedetik.
pub fn is_sizing() -> bool {
    let raw = WINDOW.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == hwnd }
}

/// Batas seluruh desktop virtual (semua monitor), px fisik: (x, y, w, h).
pub fn virtual_screen() -> (i32, i32, i32, i32) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

/// Posisi kursor global (px fisik). Dipakai untuk menggeser window manual:
/// posisi lokal egui ikut bergeser saat window bergerak, jadi tidak bisa
/// dipakai sebagai jangkar drag.
pub fn cursor_pos() -> Option<(f32, f32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x as f32, p.y as f32))
}

/// Kursor global, bukan event window: tetap jalan walau click-through aktif.
pub fn cursor_over_window() -> bool {
    let raw = WINDOW.load(Ordering::Relaxed);
    if raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        let mut p = POINT::default();
        let mut r = RECT::default();
        if GetCursorPos(&mut p).is_err() || GetWindowRect(hwnd, &mut r).is_err() {
            return false;
        }
        p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    }
}

pub fn take_show() -> bool {
    SHOW.swap(false, Ordering::Relaxed)
}

pub fn take_quit() -> bool {
    QUIT.swap(false, Ordering::Relaxed)
}

pub fn set_passthrough(on: bool) {
    PASSTHROUGH.store(on, Ordering::Relaxed);
}

/// Seluruh window dilewati klik (dipakai saat overlay tak terlihat).
pub fn set_full_passthrough(on: bool) {
    FULL.store(on, Ordering::Relaxed);
}

/// Tinggi header/footer (px fisik) yang tetap menerima klik saat klik-tembus.
pub fn set_chrome_heights(header: i32, footer: i32) {
    HEADER_H.store(header, Ordering::Relaxed);
    FOOTER_H.store(footer, Ordering::Relaxed);
}

/// Area (relatif client, px fisik) yang tetap menerima klik saat klik-tembus.
pub fn set_panel_rect(x: i32, y: i32, w: i32, h: i32) {
    PANEL[0].store(x, Ordering::Relaxed);
    PANEL[1].store(y, Ordering::Relaxed);
    PANEL[2].store(w, Ordering::Relaxed);
    PANEL[3].store(h, Ordering::Relaxed);
}

fn in_panel(x: i32, y: i32) -> bool {
    let (px, py, pw, ph) = (
        PANEL[0].load(Ordering::Relaxed),
        PANEL[1].load(Ordering::Relaxed),
        PANEL[2].load(Ordering::Relaxed),
        PANEL[3].load(Ordering::Relaxed),
    );
    pw > 0 && ph > 0 && x >= px && y >= py && x < px + pw && y < py + ph
}

/// Terapkan `WS_EX_TRANSPARENT` ke seluruh window: klik benar-benar diteruskan
/// ke aplikasi lain (bukan hanya ke window di thread yang sama seperti
/// `HTTRANSPARENT`). Kalau aktif, header/footer pun tidak bisa diklik; window
/// baru interaktif setelah diaktifkan lewat taskbar / Alt+Tab.
pub fn update_transparency() {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_EX_LAYERED,
        WS_EX_TRANSPARENT,
    };
    let want = FULL.load(Ordering::Relaxed);
    let raw = WINDOW.load(Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // Baca style asli tiap frame: winit/eframe bisa menimpa ulang ex-style
    // (mis. saat window dibuat/fokus), jadi cache internal gampang basi.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        // WS_EX_LAYERED wajib dipasang bersama WS_EX_TRANSPARENT; tanpa itu
        // TRANSPARENT hanya mengubah urutan paint, bukan hit-testing.
        let mask = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize;
        let has = style & mask == mask;
        if has == want {
            return;
        }
        let style = if want {
            style | mask
        } else {
            style & !mask
        };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
        // SetWindowLongPtr saja tidak cukup: tanpa SetWindowPos(FRAMECHANGED)
        // Windows masih memakai hasil hit-test lama, jadi window tetap
        // "menangkap" klik walau ex-style sudah berubah. Ini yang dilakukan
        // minilyricsv2 di tray::toggle_lock_state.
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED
                | SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOACTIVATE,
        );
    }
}

/// Apakah window foreground saat ini adalah window lain yang layar penuh.
pub fn foreground_is_fullscreen() -> bool {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetShellWindow, GetWindowRect, IsZoomed,
    };

    let raw = WINDOW.load(Ordering::Relaxed);
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg.0 as isize == raw {
            return false;
        }
        let mut class_buf = [0u16; 64];
        let class_len = GetClassNameW(fg, &mut class_buf).max(0) as usize;
        let class = String::from_utf16_lossy(&class_buf[..class_len.min(class_buf.len())]);
        let shell = fg == GetShellWindow() || is_shell_class(&class);
        let mut win = RECT::default();
        if GetWindowRect(fg, &mut win).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return false;
        }
        is_fullscreen_window(win, info.rcMonitor, IsZoomed(fg).as_bool(), shell)
    }
}

fn is_shell_class(class: &str) -> bool {
    matches!(
        class,
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

fn is_fullscreen_window(win: RECT, mon: RECT, zoomed: bool, shell: bool) -> bool {
    !zoomed && !shell && covers_monitor(win, mon)
}

/// Coverage ≥90% area monitor dianggap layar penuh.
fn covers_monitor(win: RECT, mon: RECT) -> bool {
    let mon_w = (mon.right - mon.left) as i64;
    let mon_h = (mon.bottom - mon.top) as i64;
    if mon_w <= 0 || mon_h <= 0 {
        return false;
    }
    let w = (win.right.min(mon.right) - win.left.max(mon.left)).max(0) as i64;
    let h = (win.bottom.min(mon.bottom) - win.top.max(mon.top)).max(0) as i64;
    w * h * 10 >= mon_w * mon_h * 9
}

/// HWND overlay, dipakai sebagai owner dialog file.
pub fn hwnd() -> Option<HWND> {
    let raw = WINDOW.load(Ordering::Relaxed);
    (raw != 0).then(|| HWND(raw as *mut core::ffi::c_void))
}

/// 8 px tepi window tetap bisa di-drag untuk resize walau tanpa WS_THICKFRAME.
const RESIZE_EDGE: i32 = 8;

fn resize_hit(hwnd: HWND, lparam: LPARAM) -> Option<isize> {
    let raw = lparam.0 as u32;
    let x = (raw & 0xFFFF) as u16 as i16 as i32;
    let y = ((raw >> 16) & 0xFFFF) as u16 as i16 as i32;
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r) }.ok()?;
    let e = RESIZE_EDGE;
    let left = x < r.left + e;
    let right = x >= r.right - e;
    let top = y < r.top + e;
    let bottom = y >= r.bottom - e;
    let code = if left && top {
        HTTOPLEFT
    } else if right && top {
        HTTOPRIGHT
    } else if left && bottom {
        HTBOTTOMLEFT
    } else if right && bottom {
        HTBOTTOMRIGHT
    } else if left {
        HTLEFT
    } else if right {
        HTRIGHT
    } else if top {
        HTTOP
    } else if bottom {
        HTBOTTOM
    } else {
        return None;
    };
    Some(code as isize)
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == TRAY_MSG {
        let event = lparam.0 as u32;
        if event == WM_LBUTTONUP {
            SHOW.store(true, Ordering::Relaxed);
        } else if event == WM_RBUTTONUP {
            crate::tray::show_menu();
        }
        return LRESULT(0);
    }
    if msg == WM_COMMAND {
        match (wparam.0 as u32) & 0xFFFF {
            1 => {
                SHOW.store(true, Ordering::Relaxed);
                return LRESULT(0);
            }
            2 => {
                QUIT.store(true, Ordering::Relaxed);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    if msg == WM_NCHITTEST && FULL.load(Ordering::Relaxed) {
        return LRESULT(-1);
    }
    // DWM menyisakan 1 px bingkai di atas (client mulai 1 px di bawah window),
    // jadi garis abu-abu tipis muncul di puncak overlay. Client = seluruh window.
    if msg == WM_NCCALCSIZE && wparam.0 != 0 {
        return LRESULT(0);
    }
    // Caption/frame non-client jangan digambar sama sekali. Tanpa ini, saat
    // fokus pindah (buka/tutup menu viewport) Windows sempat menggambar
    // caption asli 1-2 frame sebelum style dibuang ulang -> kedip di atas.
    // WM_NCACTIVATE harus tetap return TRUE (1): return 0 menolak perubahan
    // aktivasi, window menolak kehilangan fokus, viewport menu tak pernah
    // aktif dan langsung menutup dirinya.
    if msg == WM_NCPAINT {
        return LRESULT(0);
    }
    if msg == WM_NCACTIVATE {
        return LRESULT(1);
    }
    if msg == WM_NCHITTEST {
        if let Some(code) = resize_hit(hwnd, lparam) {
            return LRESULT(code);
        }
    }
    if msg == WM_NCHITTEST && PASSTHROUGH.load(Ordering::Relaxed) {
        let raw = lparam.0 as u32;
        let x = (raw & 0xFFFF) as u16 as i16 as i32;
        let y = ((raw >> 16) & 0xFFFF) as u16 as i16 as i32;
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
            let header = HEADER_H.load(Ordering::Relaxed);
            let footer = FOOTER_H.load(Ordering::Relaxed);
            if in_panel(x - rect.left, y - rect.top)
                || y < rect.top + header
                || y >= rect.bottom - footer
            {
                // Header/footer/tombol panel tetap menerima klik; hanya body lirik
                // yang tembus.
                return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            }
            // HTTRANSPARENT: klik diteruskan ke window di bawahnya.
            return LRESULT(-1);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// `with_decorations(false)` tidak menghapus WS_CAPTION/WS_THICKFRAME di build ini:
/// frame tak terlihat itu masih memicu garis tepi + bayangan DWM.
pub fn enforce_borderless() {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_BORDER, WS_CAPTION, WS_DLGFRAME,
        WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };

    let raw = WINDOW.load(Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // Saat user sedang drag/resize window, SetWindowPos(FRAMECHANGED) akan
    // memutus sizing loop milik Windows (resize berhenti di tengah jalan).
    if unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() } == hwnd {
        return;
    }
    let strip = (WS_CAPTION.0
        | WS_THICKFRAME.0
        | WS_SYSMENU.0
        | WS_BORDER.0
        | WS_DLGFRAME.0) as isize;
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        if style & strip == 0 {
            return;
        }
        SetWindowLongPtrW(hwnd, GWL_STYLE, (style & !strip) | WS_POPUP.0 as isize);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Windows 11 tetap menggambar sudut membulat + garis tepi walau window transparan.
fn strip_dwm_frame(hwnd: HWND) {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMNCRP_DISABLED, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };
    const COLOR_NONE: u32 = 0xFFFF_FFFE;
    let round = DWMWCP_DONOTROUND;
    let color = COLOR_NONE;
    let policy = DWMNCRP_DISABLED;
    unsafe {
        // Tanpa ini DWM tetap menggambar bayangan di sekeliling window.
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            &policy as *const _ as *const core::ffi::c_void,
            size_of_val(&policy) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as *const core::ffi::c_void,
            size_of_val(&round) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &color as *const _ as *const core::ffi::c_void,
            size_of_val(&color) as u32,
        );
    }
}

/// Ikon resource id 1 (assets/app.rc). None kalau gagal dimuat.
pub fn load_app_icon() -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    use windows::Win32::Foundation::HINSTANCE;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        HICON, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadImageW,
    };

    let module = unsafe { GetModuleHandleW(None) }.ok()?;
    let handle = unsafe {
        LoadImageW(
            Some(HINSTANCE(module.0)),
            windows::core::PCWSTR(1 as *const u16),
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        )
    }
    .ok()?;
    Some(HICON(handle.0))
}

/// Window class tidak punya ikon sendiri, jadi ikon taskbar/alt-tab diambil
/// dari resource exe (id 1, lihat `assets/app.rc`) lalu dipasang eksplisit.
fn set_window_icon(hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{ICON_BIG, ICON_SMALL, SendMessageW, WM_SETICON};

    let Some(icon) = load_app_icon() else {
        return;
    };
    for which in [ICON_SMALL, ICON_BIG] {
        unsafe {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(which as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RECT, covers_monitor, is_fullscreen_window, is_shell_class};

    fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
        RECT {
            left: l,
            top: t,
            right: r,
            bottom: b,
        }
    }

    #[test]
    fn exact_monitor_coverage_is_fullscreen() {
        assert!(covers_monitor(
            rect(0, 0, 1920, 1080),
            rect(0, 0, 1920, 1080)
        ));
    }

    #[test]
    fn coverage_at_ninety_percent_is_fullscreen() {
        assert!(covers_monitor(
            rect(0, 0, 900, 1000),
            rect(0, 0, 1000, 1000)
        ));
    }

    #[test]
    fn coverage_just_under_ninety_percent_is_not_fullscreen() {
        assert!(!covers_monitor(
            rect(0, 0, 899, 1000),
            rect(0, 0, 1000, 1000)
        ));
    }

    #[test]
    fn shifted_monitor_coordinates_are_handled() {
        assert!(covers_monitor(
            rect(1920, 0, 3840, 1080),
            rect(1920, 0, 3840, 1080)
        ));
        assert!(!covers_monitor(
            rect(0, 0, 1920, 1080),
            rect(1920, 0, 3840, 1080)
        ));
    }

    #[test]
    fn window_partially_outside_monitor_is_not_fullscreen() {
        assert!(!covers_monitor(
            rect(-200, 0, 800, 1000),
            rect(0, 0, 1000, 1000)
        ));
    }

    #[test]
    fn maximized_window_is_not_fullscreen() {
        assert!(!is_fullscreen_window(
            rect(0, 0, 1920, 1080),
            rect(0, 0, 1920, 1080),
            true,
            false
        ));
    }

    #[test]
    fn desktop_shell_is_not_fullscreen() {
        assert!(!is_fullscreen_window(
            rect(0, 0, 1920, 1080),
            rect(0, 0, 1920, 1080),
            false,
            true
        ));
    }

    #[test]
    fn normal_fullscreen_window_passes() {
        assert!(is_fullscreen_window(
            rect(0, 0, 1920, 1080),
            rect(0, 0, 1920, 1080),
            false,
            false
        ));
    }

    #[test]
    fn shell_window_classes_are_excluded() {
        for class in ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
            assert!(is_shell_class(class), "{class}");
        }
        assert!(!is_shell_class("Chrome_WidgetWin_1"));
    }
}

pub fn install(ctx: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = ctx.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(h) = handle.as_raw() {
        let hwnd = HWND(h.hwnd.get() as *mut core::ffi::c_void);
        WINDOW.store(h.hwnd.get() as isize, Ordering::Relaxed);
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(subclass_proc), 1, 0);
        }
        strip_dwm_frame(hwnd);
        set_window_icon(hwnd);
    }
}
