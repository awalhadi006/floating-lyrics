use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_LBUTTON,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetForegroundWindow,
    SetWindowPos,
    WM_CAPTURECHANGED, WM_LBUTTONUP, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDOWN,
    WM_NCLBUTTONUP, WM_NCPAINT,
};

static PASSTHROUGH: AtomicBool = AtomicBool::new(false);
static FULL: AtomicBool = AtomicBool::new(false);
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

/// HWND overlay, dipakai sebagai owner dialog file.
pub fn hwnd() -> Option<HWND> {
    let raw = WINDOW.load(Ordering::Relaxed);
    (raw != 0).then(|| HWND(raw as *mut core::ffi::c_void))
}

/// 8 px tepi window tetap bisa di-drag untuk resize walau tanpa WS_THICKFRAME.
const RESIZE_EDGE: i32 = 8;

/// Resize yang dijalankan sendiri. `DefWindowProc` punya sizing loop modal
/// yang memblokir event loop aplikasi: selama user men-drag tepi, egui tidak
/// menggambar satu frame pun dan Windows meregangkan frame terakhir (semua
/// teks/tombol terlihat kedut). Karena itu tombol tepi diambil alih di sini.
struct ResizeDrag {
    /// Window rect saat tombol ditekan (px fisik), tetap sebagai jangkar.
    start: RECT,
    /// Rect terakhir yang sudah diterapkan (biar tidak SetWindowPos tiap frame).
    last: RECT,
    /// Posisi kursor saat tombol ditekan.
    cursor: (i32, i32),
    /// Arah yang di-drag: -1/0/1 per sumbu.
    dx: i32,
    dy: i32,
}

/// Ukuran minimum window saat resize manual, px fisik.
const MIN_RESIZE: (i32, i32) = (300, 96);

static RESIZE: Mutex<Option<ResizeDrag>> = Mutex::new(None);

fn global_cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// Terapkan resize yang sedang berjalan. Dipanggil tiap frame oleh app; selama
/// true app wajib terus repaint (tanpa event pun) supaya tepi window dan isinya
/// bergerak bersama.
pub fn poll_resize() -> bool {
    // Salin state dulu: SetWindowPos di bawah memicu pesan window secara
    // sinkron, jadi jangan memegang lock saat memanggilnya.
    let (start, last, cursor, dx, dy) = {
        let guard = RESIZE.lock().unwrap();
        match guard.as_ref() {
            Some(d) => (d.start, d.last, d.cursor, d.dx, d.dy),
            None => return false,
        }
    };
    let raw = WINDOW.load(Ordering::Relaxed);
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    // Tombol kiri sudah lepas tapi WM_LBUTTONUP tidak sampai: akhiri juga.
    let down = unsafe { GetKeyState(VK_LBUTTON.0 as i32) } < 0;
    let Some((cx, cy)) = global_cursor() else {
        return true;
    };
    if !down || raw == 0 {
        *RESIZE.lock().unwrap() = None;
        unsafe {
            let _ = ReleaseCapture();
        }
        return false;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (start.left, start.top, start.right, start.bottom);
    let ddx = cx - cursor.0;
    let ddy = cy - cursor.1;
    if dx < 0 {
        x0 = (x0 + ddx).min(x1 - MIN_RESIZE.0);
    } else if dx > 0 {
        x1 = (x1 + ddx).max(x0 + MIN_RESIZE.0);
    }
    if dy < 0 {
        y0 = (y0 + ddy).min(y1 - MIN_RESIZE.1);
    } else if dy > 0 {
        y1 = (y1 + ddy).max(y0 + MIN_RESIZE.1);
    }
    if (x0, y0, x1, y1) != (last.left, last.top, last.right, last.bottom) {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                x0,
                y0,
                x1 - x0,
                y1 - y0,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        if let Some(d) = RESIZE.lock().unwrap().as_mut() {
            d.last = RECT {
                left: x0,
                top: y0,
                right: x1,
                bottom: y1,
            };
        }
    }
    true
}

/// Resize manual sedang berjalan (tombol tepi masih ditahan).
pub fn resize_active() -> bool {
    RESIZE.lock().unwrap().is_some()
}

fn start_resize(hwnd: HWND, code: isize) -> bool {
    let (dx, dy) = match code {
        c if c == HTLEFT as isize => (-1, 0),
        c if c == HTRIGHT as isize => (1, 0),
        c if c == HTTOP as isize => (0, -1),
        c if c == HTBOTTOM as isize => (0, 1),
        c if c == HTTOPLEFT as isize => (-1, -1),
        c if c == HTTOPRIGHT as isize => (1, -1),
        c if c == HTBOTTOMLEFT as isize => (-1, 1),
        c if c == HTBOTTOMRIGHT as isize => (1, 1),
        _ => return false,
    };
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return false;
    }
    let Some(cursor) = global_cursor() else {
        return false;
    };
    *RESIZE.lock().unwrap() = Some(ResizeDrag {
        start: rect,
        last: rect,
        cursor,
        dx,
        dy,
    });
    unsafe {
        SetCapture(hwnd);
        // Klik tepi tetap mengaktifkan window seperti sizing loop bawaan.
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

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
    if msg == WM_NCHITTEST && FULL.load(Ordering::Relaxed) {
        return LRESULT(-1);
    }
    // Tepi window: mulai resize sendiri, jangan lepas ke DefWindowProc yang
    // akan menjalankan sizing loop modal dan membekukan render.
    if msg == WM_NCLBUTTONDOWN && start_resize(hwnd, wparam.0 as isize) {
        return LRESULT(0);
    }
    if (msg == WM_LBUTTONUP || msg == WM_NCLBUTTONUP) && resize_active() {
        *RESIZE.lock().unwrap() = None;
        unsafe {
            let _ = ReleaseCapture();
        }
        // Jangan ditelan: egui tetap harus melihat tombol lepas.
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }
    if msg == WM_CAPTURECHANGED && resize_active() {
        *RESIZE.lock().unwrap() = None;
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
        WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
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
        | WS_MINIMIZEBOX.0
        | WS_MAXIMIZEBOX.0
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

/// Window class tidak punya ikon sendiri, jadi ikon taskbar/alt-tab diambil
/// dari resource exe (id 1, lihat `assets/app.rc`) lalu dipasang eksplisit.
fn set_window_icon(hwnd: HWND) {
    use windows::Win32::Foundation::HINSTANCE;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadImageW, SendMessageW,
        WM_SETICON,
    };

    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let Ok(icon) = (unsafe {
        LoadImageW(
            Some(HINSTANCE(module.0)),
            windows::core::PCWSTR(1 as *const u16),
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        )
    }) else {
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
