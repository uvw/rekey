//! The tray icon: the violet Cmd glyph with one loop turned into an arrow, gray while Rekey is
//! paused.

#![allow(unsafe_code)]

mod art;

use crate::log::log;
use crate::win::{self, wide};
use rekey_core::ipc::DaemonState;
use rekey_settings::i18n::Catalog;
use rekey_update::Version;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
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

/// Alpha kept for the dimmed icon, out of 255.
const DIM: u32 = 110;

pub fn tooltip(catalog: &Catalog, state: DaemonState, trace: bool) -> String {
    let notes: Vec<String> = [
        (state == DaemonState::Paused).then_some("tray.note.paused"),
        (state == DaemonState::PausedForExclusion).then_some("tray.note.pausedForExclusion"),
        trace.then_some("tray.note.tracing"),
    ]
    .into_iter()
    .flatten()
    .map(|key| catalog.t(key))
    .collect();
    if notes.is_empty() {
        "Rekey".to_owned()
    } else {
        let notes = notes.join(&catalog.t("tray.noteSeparator"));
        catalog.format("tray.tooltip", &[("notes", &notes)])
    }
}

/// The tooltip with a second line for a release on offer.
pub fn with_update(catalog: &Catalog, tooltip: String, update: Option<Version>) -> String {
    match update {
        Some(version) => {
            let version = format!("v{version}");
            let line = catalog.format("tray.updateAvailable", &[("version", &version)]);
            format!("{tooltip}\n{line}")
        }
        None => tooltip,
    }
}

pub fn dimmed(state: DaemonState) -> bool {
    state != DaemonState::Running
}

const VIOLET: u32 = 0x00A8_55F7;
/// A deeper violet that keeps the thin glyph readable on a light taskbar.
const VIOLET_ON_LIGHT: u32 = 0x0093_33EA;
const GRAY: u32 = 0x008A_8A8A;

/// The running and paused icons' colors as `0x00RRGGBB`, each with whether it's dimmed. A high
/// contrast theme's text color replaces both, dimmed while paused.
pub fn glyph_colors(high_contrast: Option<u32>, light_taskbar: bool) -> [(u32, bool); 2] {
    match high_contrast {
        Some(text) => [(text, false), (text, true)],
        None if light_taskbar => [(VIOLET_ON_LIGHT, false), (GRAY, false)],
        None => [(VIOLET, false), (GRAY, false)],
    }
}

fn current_colors() -> [(u32, bool); 2] {
    let light = win::user_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    );
    glyph_colors(win::high_contrast_text(), light == Some(1))
}

/// One drawn size of the tray icon, generated from `assets/icon/build.mjs`.
pub struct Art {
    pub size: i32,
    pub rows: &'static [&'static str],
}

/// The largest drawn size that fits `size`, so the art is never scaled and stays sharp.
pub fn art_for(size: i32) -> &'static Art {
    art::ART
        .iter()
        .rev()
        .find(|art| art.size <= size)
        .unwrap_or(&art::ART[0])
}

/// The icon as ARGB pixels, top row first: the art in `color`, centered on a square `width`
/// pixels wide, which must be at least the art's size.
pub fn pixels(art: &Art, width: usize, color: u32, dim: bool) -> Vec<u32> {
    let offset = (width - art.rows.len()) / 2;
    let mut out = vec![0; width * width];
    for (y, row) in art.rows.iter().enumerate() {
        for (x, level) in row.chars().enumerate() {
            let alpha = level.to_digit(16).unwrap_or(0) * 17;
            let alpha = if dim { alpha * DIM / 255 } else { alpha };
            if alpha != 0 {
                out[(y + offset) * width + x + offset] = (alpha << 24) | color;
            }
        }
    }
    out
}

fn make_icon(size: i32, color: u32, dim: bool) -> HICON {
    let art = art_for(size);
    let size = size.max(art.size);
    let Ok(width) = usize::try_from(size) else {
        return std::ptr::null_mut();
    };
    let pixels = pixels(art, width, color, dim);
    let mask_row = usize::try_from((size + 15) / 16 * 2).unwrap_or(0);
    let mask = vec![0u8; mask_row * width];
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

/// The small icon size at the taskbar's scale, which can differ from Rekey's own.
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
    trace: bool,
    update: Option<Version>,
    catalog: Catalog,
}

impl Tray {
    pub fn new(hwnd: HWND, trace: bool, catalog: Catalog) -> Self {
        let mut tray = Self {
            hwnd,
            icons: [std::ptr::null_mut(); 2],
            trace,
            update: None,
            catalog,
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
        let [(running, running_dim), (paused, paused_dim)] = current_colors();
        self.icons = [
            make_icon(size, running, running_dim),
            make_icon(size, paused, paused_dim),
        ];
    }

    /// Redraws the icon after the theme, the contrast, or the taskbar's scale changes.
    pub fn redraw(&mut self, state: DaemonState) {
        self.draw();
        self.update(state);
    }

    /// Words the tooltip in another language, from the next update on.
    pub fn set_catalog(&mut self, catalog: Catalog) {
        self.catalog = catalog;
    }

    /// Names a release on offer in the tooltip, from the next update on.
    pub fn set_update(&mut self, update: Option<Version>) {
        self.update = update;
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
        let tip = tooltip(&self.catalog, state, self.trace);
        let tip = with_update(&self.catalog, tip, self.update);
        win::copy_wide(&tip, &mut data.szTip);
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
        let en = Catalog::for_code("en");
        let tooltip = |state, trace| tooltip(&en, state, trace);
        assert_eq!(tooltip(DaemonState::Running, false), "Rekey");
        assert_eq!(tooltip(DaemonState::Paused, false), "Rekey (paused)");
        assert_eq!(
            tooltip(DaemonState::PausedForExclusion, false),
            "Rekey (paused for an excluded app)"
        );
        assert_eq!(
            tooltip(DaemonState::Running, true),
            "Rekey (key tracing on)"
        );
        assert_eq!(
            tooltip(DaemonState::Paused, true),
            "Rekey (paused, key tracing on)"
        );
        assert!(!dimmed(DaemonState::Running));
        assert!(dimmed(DaemonState::Paused) && dimmed(DaemonState::PausedForExclusion));
    }

    #[test]
    fn a_release_on_offer_adds_a_line() {
        let en = Catalog::for_code("en");
        let version = Version::parse("0.2.0");
        assert_eq!(
            with_update(&en, tooltip(&en, DaemonState::Paused, false), version),
            "Rekey (paused)\nUpdate available: v0.2.0"
        );
        assert_eq!(with_update(&en, "Rekey".into(), None), "Rekey");
    }

    #[test]
    fn the_tooltip_follows_the_language() {
        let de = Catalog::for_code("de");
        assert_eq!(
            tooltip(&de, DaemonState::Paused, false),
            format!("Rekey ({})", de.t("tray.note.paused"))
        );
        assert_ne!(de.t("tray.note.paused"), "paused");
    }

    #[test]
    fn colors_follow_the_taskbar_and_high_contrast() {
        assert_eq!(glyph_colors(None, false), [(VIOLET, false), (GRAY, false)]);
        assert_eq!(
            glyph_colors(None, true),
            [(VIOLET_ON_LIGHT, false), (GRAY, false)]
        );
        assert_eq!(
            glyph_colors(Some(0x00FF_FF00), true),
            [(0x00FF_FF00, false), (0x00FF_FF00, true)]
        );
    }

    #[test]
    fn every_drawn_size_is_square_and_valid() {
        let mut last = 0;
        for art in &art::ART {
            assert!(art.size > last, "sizes go up");
            last = art.size;
            assert_eq!(art.rows.len(), usize::try_from(art.size).unwrap());
            for row in art.rows {
                assert_eq!(row.len(), art.rows.len(), "row of {}: {row}", art.size);
                assert!(row.chars().all(|c| c == '.' || c.is_ascii_hexdigit()));
            }
        }
    }

    #[test]
    fn the_size_picks_the_largest_art_that_fits() {
        for (size, expected) in [
            (16, 16),
            (20, 20),
            (24, 24),
            (28, 24),
            (32, 32),
            (36, 32),
            (40, 40),
            (48, 48),
            (64, 48),
            (12, 16),
        ] {
            assert_eq!(art_for(size).size, expected, "for {size} px");
        }
    }

    #[test]
    fn pixels_take_the_color_and_center_the_art() {
        let art = art_for(28);
        let lit = pixels(art, 28, 0x00FF_FFFF, false);
        assert_eq!(lit.len(), 28 * 28);
        assert!(
            lit.iter()
                .all(|p| *p == 0 || p & 0x00FF_FFFF == 0x00FF_FFFF)
        );
        assert!(lit.iter().filter(|p| *p >> 24 == 0xFF).count() > 60);
        // 24 px of art on 28 px leaves a 2 px clear border all round.
        assert!(lit[..28 * 2].iter().all(|p| *p == 0));
        assert!((0..28).all(|y| lit[y * 28] == 0 && lit[y * 28 + 27] == 0));
        let dim = pixels(art, 28, 0x001C_1C1C, true);
        assert!(dim.iter().all(|p| p >> 24 <= DIM));
        assert!(dim.iter().any(|p| p >> 24 == DIM));
    }
}
