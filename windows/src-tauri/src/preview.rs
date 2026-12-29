//! A tiny non-activating window, owned entirely by the corner watcher.
//! Never shows the user's real board, and needs no second WebView.
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, RECT},
        Graphics::Gdi::{
            CreateRoundRectRgn, CreateSolidBrush, DeleteObject, FillRgn, GetDC, ReleaseDC,
            SetWindowRgn, HDC, HMONITOR,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW,
                SetLayeredWindowAttributes, ShowWindow, LWA_ALPHA, MSG, PM_REMOVE,
                SW_SHOWNOACTIVATE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
};

pub struct Preview {
    hwnd: HWND,
    dpi: i32,
    first: bool,
}

impl Preview {
    pub fn new(corner: u8, monitor: HMONITOR, area: RECT) -> Option<Self> {
        // The monitor is borrowed. The HWND is created and destroyed on this thread.
        unsafe {
            let (mut xdpi, mut ydpi) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut xdpi, &mut ydpi);
            let dpi = xdpi.clamp(96, 480) as i32;
            let (w, h, pad) = (138 * dpi / 96, 88 * dpi / 96, 9 * dpi / 96);
            let x = if corner == 1 || corner == 3 {
                area.left + pad
            } else {
                area.right - w - pad
            };
            let y = if corner <= 2 {
                area.top + pad
            } else {
                area.bottom - h - pad
            };
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                x,
                y,
                w,
                h,
                None,
                None,
                None,
                None,
            )
            .ok()?;
            let view = Self {
                hwnd,
                dpi,
                first: true,
            };
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 246, LWA_ALPHA).ok()?;
            let radius = 24 * dpi / 96;
            let mask = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius, radius);
            // On success the system owns the region.
            if SetWindowRgn(hwnd, Some(mask), false) == 0 {
                let _ = DeleteObject(mask.into());
            }
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Some(view)
        }
    }

    pub fn draw(&mut self, progress: f32) {
        // Only paint after pending messages for our own STATIC window have run.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, Some(self.hwnd), 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&msg);
                self.first = true;
            }
            let dc = GetDC(Some(self.hwnd));
            if dc.is_invalid() {
                return;
            }
            if self.first {
                self.paint(dc, 0, 0, 138, 88, 0xf5faf7);
                self.paint(dc, 44, 39, 27, 2, 0xb2c7bc);
                self.paint(dc, 69, 23, 2, 34, 0xb2c7bc);
                for y in [23, 55] {
                    self.paint(dc, 69, y, 18, 2, 0xb2c7bc);
                    self.paint(dc, 84, y - 10, 41, 22, 0xdcebe4);
                    self.paint(dc, 90, y - 2, 22, 2, 0x77a28f);
                    self.paint(dc, 90, y + 3, 15, 2, 0x9bbdae);
                }
                self.paint(dc, 13, 27, 42, 26, 0x21895d);
                self.paint(dc, 20, 35, 24, 3, 0xedfff6);
                self.paint(dc, 20, 42, 16, 2, 0xb1e8ca);
                self.paint(dc, 13, 76, 112, 3, 0xd6e6dc);
                self.first = false;
            }
            self.paint(
                dc,
                13,
                76,
                (112. * progress.clamp(0., 1.)).round() as i32,
                3,
                0x21895d,
            );
            ReleaseDC(Some(self.hwnd), dc);
        }
    }

    fn paint(&self, dc: HDC, x: i32, y: i32, w: i32, h: i32, rgb: u32) {
        if w <= 0 {
            return;
        }
        let px = |v: i32| v * self.dpi / 96;
        let r = px(h.min(10));
        unsafe {
            let rect = CreateRoundRectRgn(px(x), px(y), px(x + w) + 1, px(y + h) + 1, r, r);
            let brush = CreateSolidBrush(COLORREF(rgb.swap_bytes() >> 8));
            let _ = FillRgn(dc, rect, brush);
            let _ = DeleteObject(rect.into());
            let _ = DeleteObject(brush.into());
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
