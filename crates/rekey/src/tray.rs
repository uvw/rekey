//! The tray icon: a Cmd glyph drawn at runtime, dimmed while rekey is paused.

#![allow(unsafe_code)]

use crate::log::log;
use crate::win::{self, wide};
use rekey_core::ipc::DaemonState;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateBitmap,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FW_NORMAL, GdiFlush,
    OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, FindWindowW, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON,
    WM_APP,
};

/// The tray icon's callback message to the daemon window.
pub const WM_TRAY: u32 = WM_APP + 21;

const GLYPH: &str = "\u{2318}";
/// Alpha kept for the dimmed icon, out of 255.
const DIM: u32 = 110;

pub fn tooltip(state: DaemonState, admin: bool, trace: bool) -> String {
    let notes: Vec<&str> = [
        admin.then_some("admin"),
        (state == DaemonState::Paused).then_some("paused"),
        (state == DaemonState::PausedForGame).then_some("paused for a game"),
        trace.then_some("key tracing on"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if notes.is_empty() {
        "Rekey".to_owned()
    } else {
        format!("Rekey ({})", notes.join(", "))
    }
}

pub fn dimmed(state: DaemonState) -> bool {
    state != DaemonState::Running
}

/// The glyph's color as `0x00RRGGBB`: the high contrast theme's text color, or white on a
/// dark taskbar and near black on a light one.
fn glyph_color() -> u32 {
    if let Some(color) = win::high_contrast_text() {
        return color;
    }
    let light = win::user_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    );
    if light == Some(1) {
        0x001C_1C1C
    } else {
        0x00FF_FFFF
    }
}

/// Turns white-on-black text pixels into `color` with the text's coverage as alpha.
pub fn coverage_to_alpha(pixels: &mut [u32], color: u32, dim: bool) {
    for pixel in pixels {
        let coverage = (*pixel & 0xFF)
            .max((*pixel >> 8) & 0xFF)
            .max((*pixel >> 16) & 0xFF);
        let alpha = if dim { coverage * DIM / 255 } else { coverage };
        *pixel = if alpha == 0 { 0 } else { (alpha << 24) | color };
    }
}

/// Moves the drawn pixels so their bounding box sits in the middle, whatever the font's
/// line metrics did to the glyph's position.
pub fn center(pixels: &[u32], size: usize) -> Vec<u32> {
    let mut min = (size, size);
    let mut max = (0, 0);
    for (i, pixel) in pixels.iter().enumerate() {
        if *pixel != 0 {
            let (x, y) = (i % size, i / size);
            min = (min.0.min(x), min.1.min(y));
            max = (max.0.max(x), max.1.max(y));
        }
    }
    if min.0 > max.0 {
        return pixels.to_vec();
    }
    let dx = (size - (max.0 - min.0 + 1)) / 2;
    let dy = (size - (max.1 - min.1 + 1)) / 2;
    let mut out = vec![0; pixels.len()];
    for y in min.1..=max.1 {
        for x in min.0..=max.0 {
            out[(y - min.1 + dy) * size + (x - min.0 + dx)] = pixels[y * size + x];
        }
    }
    out
}

/// Draws the glyph as ARGB pixels, top row first.
fn render(size: i32, color: u32, dim: bool) -> Option<Vec<u32>> {
    let header = BITMAPINFOHEADER {
        biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
        biWidth: size,
        biHeight: -size,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    // SAFETY: BITMAPINFO is plain data; only its header is used for a 32-bit DIB.
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader = header;
    let len = usize::try_from(size * size).ok()?;
    let face = wide("Segoe UI Symbol");
    let text = wide(GLYPH);
    // SAFETY: every GDI object created here is selected out and deleted before returning,
    // and the DIB's bits are read only while the bitmap is alive.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            dc,
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            std::ptr::null_mut(),
            0,
        );
        if bitmap.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old_bitmap = SelectObject(dc, bitmap);
        let font = CreateFontW(
            -(size * 13 / 10),
            0,
            0,
            0,
            FW_NORMAL.cast_signed(),
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            u32::from(OUT_DEFAULT_PRECIS),
            u32::from(CLIP_DEFAULT_PRECIS),
            u32::from(ANTIALIASED_QUALITY),
            0,
            face.as_ptr(),
        );
        let old_font = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT.cast_signed());
        SetTextColor(dc, 0x00FF_FFFF);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: size,
            bottom: size,
        };
        DrawTextW(
            dc,
            text.as_ptr(),
            -1,
            &raw mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        GdiFlush();
        let mut pixels = std::slice::from_raw_parts(bits.cast::<u32>(), len).to_vec();
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        DeleteObject(font);
        DeleteObject(bitmap);
        DeleteDC(dc);
        coverage_to_alpha(&mut pixels, color, dim);
        Some(center(&pixels, usize::try_from(size).ok()?))
    }
}

fn make_icon(size: i32, color: u32, dim: bool) -> HICON {
    let Some(pixels) = render(size, color, dim) else {
        return std::ptr::null_mut();
    };
    let mask_row = usize::try_from((size + 15) / 16 * 2).unwrap_or(0);
    let mask = vec![0u8; mask_row * usize::try_from(size).unwrap_or(0)];
    // SAFETY: the pixel and mask buffers match the sizes passed, and CreateIconIndirect
    // copies both bitmaps, so they're deleted right after.
    unsafe {
        let color = CreateBitmap(size, size, 1, 32, pixels.as_ptr().cast());
        let mask = CreateBitmap(size, size, 1, 1, mask.as_ptr().cast());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&raw const info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

/// The small icon size at the taskbar's scale, which can differ from rekey's own.
fn icon_size() -> i32 {
    let class = wide("Shell_TrayWnd");
    // SAFETY: the class name is null-terminated; the calls only read values.
    let size = unsafe {
        let taskbar = FindWindowW(class.as_ptr(), std::ptr::null());
        let dpi = if taskbar.is_null() {
            0
        } else {
            GetDpiForWindow(taskbar)
        };
        if dpi == 0 {
            GetSystemMetrics(SM_CXSMICON)
        } else {
            GetSystemMetricsForDpi(SM_CXSMICON, dpi)
        }
    };
    size.max(16)
}

#[derive(Debug)]
pub struct Tray {
    hwnd: HWND,
    icons: [HICON; 2],
    admin: bool,
    trace: bool,
}

impl Tray {
    pub fn new(hwnd: HWND, admin: bool, trace: bool) -> Self {
        let mut tray = Self {
            hwnd,
            icons: [std::ptr::null_mut(); 2],
            admin,
            trace,
        };
        tray.draw();
        tray
    }

    fn destroy_icons(&mut self) {
        for icon in &mut self.icons {
            if !icon.is_null() {
                // SAFETY: the icon came from CreateIconIndirect and is destroyed once.
                unsafe { DestroyIcon(*icon) };
                *icon = std::ptr::null_mut();
            }
        }
    }

    fn draw(&mut self) {
        self.destroy_icons();
        let size = icon_size();
        let color = glyph_color();
        self.icons = [make_icon(size, color, false), make_icon(size, color, true)];
    }

    /// Redraws the icon after the theme, the contrast, or the taskbar's scale changes.
    pub fn redraw(&mut self, state: DaemonState) {
        self.draw();
        self.update(state);
    }

    fn data(&self, state: DaemonState) -> NOTIFYICONDATAW {
        // SAFETY: NOTIFYICONDATAW is plain data, and all zeros is a valid value.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0);
        data.hWnd = self.hwnd;
        data.uID = 1;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = self.icons[usize::from(dimmed(state))];
        win::copy_wide(&tooltip(state, self.admin, self.trace), &mut data.szTip);
        data
    }

    /// Adds the icon. Also called when Explorer restarts and the taskbar comes back empty.
    pub fn add(&self, state: DaemonState) {
        let mut data = self.data(state);
        // SAFETY: `data` is fully initialized for the call.
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &raw const data) == 0 {
                log!("error: couldn't add the tray icon");
                return;
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &raw const data);
        }
    }

    pub fn update(&self, state: DaemonState) {
        let data = self.data(state);
        // SAFETY: `data` is fully initialized for the call.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const data) };
    }

    pub fn remove(&self) {
        let data = self.data(DaemonState::Running);
        // SAFETY: `data` names the icon added earlier.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.destroy_icons();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltips_and_dimming_follow_the_state() {
        assert_eq!(tooltip(DaemonState::Running, false, false), "Rekey");
        assert_eq!(tooltip(DaemonState::Paused, false, false), "Rekey (paused)");
        assert_eq!(
            tooltip(DaemonState::PausedForGame, false, false),
            "Rekey (paused for a game)"
        );
        assert_eq!(
            tooltip(DaemonState::Running, false, true),
            "Rekey (key tracing on)"
        );
        assert_eq!(
            tooltip(DaemonState::Paused, true, true),
            "Rekey (admin, paused, key tracing on)"
        );
        assert_eq!(tooltip(DaemonState::Running, true, false), "Rekey (admin)");
        assert!(!dimmed(DaemonState::Running));
        assert!(dimmed(DaemonState::Paused) && dimmed(DaemonState::PausedForGame));
    }

    #[test]
    fn coverage_becomes_white_alpha() {
        let mut pixels = [0x00FF_FFFF, 0x0080_8080, 0];
        coverage_to_alpha(&mut pixels, 0x00FF_FFFF, false);
        assert_eq!(pixels, [0xFFFF_FFFF, 0x80FF_FFFF, 0]);
        let mut pixels = [0x00FF_FFFF];
        coverage_to_alpha(&mut pixels, 0x001C_1C1C, true);
        assert_eq!(pixels[0] & 0x00FF_FFFF, 0x001C_1C1C);
        assert_eq!(pixels[0] >> 24, DIM);
    }

    #[test]
    fn centering_moves_the_bounding_box() {
        let mut pixels = vec![0; 16];
        pixels[0] = 1;
        pixels[1] = 2;
        let centered = center(&pixels, 4);
        assert_eq!(centered[4 + 1..4 + 3], [1, 2]);
        assert_eq!(centered.iter().filter(|p| **p != 0).count(), 2);
    }

    #[test]
    fn the_glyph_draws() {
        let pixels = render(32, 0x00FF_FFFF, false).unwrap();
        let opaque = pixels.iter().filter(|pixel| *pixel >> 24 == 0xFF).count();
        assert!(opaque > 40, "only {opaque} opaque pixels");
        let dim = render(32, 0x00FF_FFFF, true).unwrap();
        assert!(dim.iter().all(|pixel| pixel >> 24 <= DIM));
        if let Some(path) = std::env::var_os("REKEY_ICON_DUMP") {
            dump_bmp(&pixels, 32, std::path::Path::new(&path));
        }
    }

    /// Writes a 32-bit BMP so the glyph can be looked at while tuning it.
    fn dump_bmp(pixels: &[u32], size: u32, path: &std::path::Path) {
        let mut out = Vec::new();
        let data = size * size * 4;
        out.extend_from_slice(b"BM");
        for value in [54 + data, 0, 54, 40, size, size.wrapping_neg()] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        for value in [0u32, data, 2835, 2835, 0, 0] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for pixel in pixels {
            out.extend_from_slice(&pixel.to_le_bytes());
        }
        std::fs::write(path, out).unwrap();
    }
}
