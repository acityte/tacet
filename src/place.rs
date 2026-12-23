//! Where the overlay is: which screen, and where on it.

use windows::Win32::Foundation::{LPARAM, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowRect, IsZoomed,
};
use windows::core::BOOL;

/// Gap to the screen edges that the overlay snaps to, in pixels at 100% display scaling.
const MARGIN: f32 = 16.0;
/// How close it has to be to snap.
const SNAP: f32 = 10.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Like `\\.\DISPLAY1`.
    pub name: String,
    pub area: RECT,
    pub scale: f32,
}

impl Screen {
    pub fn main() -> Self {
        Self::read(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
    }

    pub fn at(x: i32, y: i32) -> Self {
        Self::read(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
    }

    /// The main screen if this one isn't connected.
    pub fn named(name: &str) -> Self {
        all()
            .into_iter()
            .map(Self::read)
            .find(|screen| screen.name == name)
            .unwrap_or_else(Self::main)
    }

    fn read(monitor: HMONITOR) -> Self {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let (mut dpi, mut dpi_y) = (96, 96);
        unsafe {
            let _ = GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>());
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        }
        let end = info.szDevice.iter().position(|&unit| unit == 0);
        Self {
            name: String::from_utf16_lossy(&info.szDevice[..end.unwrap_or(info.szDevice.len())]),
            area: info.monitorInfo.rcMonitor,
            scale: dpi as f32 / 96.0,
        }
    }
}

fn all() -> Vec<HMONITOR> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(monitor) };
        BOOL(1)
    }
    let mut list: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut list as isize));
    }
    list
}

/// Whether the window the user is in fills its whole screen, like a borderless game.
/// It only looks at the window from outside. A video in full screen counts too.
pub fn is_game_in_front() -> bool {
    unsafe {
        let window = GetForegroundWindow();
        let mut area = RECT::default();
        // A maximized window can fill the screen too when the taskbar hides itself.
        if window.is_invalid()
            || IsZoomed(window).as_bool()
            || GetWindowRect(window, &mut area).is_err()
        {
            return false;
        }
        let mut class = [0; 32];
        let length = GetClassNameW(window, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..length]);
        // The desktop.
        if class == "Progman" || class == "WorkerW" {
            return false;
        }
        let screen = Screen::read(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST));
        covers(&area, &screen.area)
    }
}

fn covers(area: &RECT, screen: &RECT) -> bool {
    area.left <= screen.left
        && area.top <= screen.top
        && area.right >= screen.right
        && area.bottom >= screen.bottom
}

/// A position that works for any size: 0 is the left or top edge, 1 the right or bottom edge.
/// The pop-up and the controls share it, so both stay in the same corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
}

pub const PLACES: [(&str, Place); 9] = [
    ("Top left", Place { x: 0.0, y: 0.0 }),
    ("Top center", Place { x: 0.5, y: 0.0 }),
    ("Top right", Place { x: 1.0, y: 0.0 }),
    ("Middle left", Place { x: 0.0, y: 0.5 }),
    ("Center", Place { x: 0.5, y: 0.5 }),
    ("Middle right", Place { x: 1.0, y: 0.5 }),
    ("Bottom left", Place { x: 0.0, y: 1.0 }),
    ("Bottom center", Place { x: 0.5, y: 1.0 }),
    ("Bottom right", Place { x: 1.0, y: 1.0 }),
];

impl Default for Place {
    fn default() -> Self {
        Self { x: 1.0, y: 0.0 }
    }
}

impl Place {
    /// Whether both look the same. Rounding to whole pixels moves a place a little.
    pub fn is_at(self, other: Self) -> bool {
        (self.x - other.x).abs() < 0.002 && (self.y - other.y).abs() < 0.002
    }

    /// The top left corner of a window of this size, in real pixels.
    pub fn corner(self, screen: &Screen, size: SIZE) -> (i32, i32) {
        let area = &screen.area;
        let margin = MARGIN * screen.scale;
        let along = |share: f32, start: i32, end: i32, size: i32| {
            let free = (end - start - size) as f32 - 2.0 * margin;
            let position = start as f32 + margin + share * free;
            (position.round() as i32).min(end - size).max(start)
        };
        (
            along(self.x, area.left, area.right, size.cx),
            along(self.y, area.top, area.bottom, size.cy),
        )
    }

    /// The opposite of `corner`.
    pub fn from_corner(screen: &Screen, size: SIZE, (x, y): (i32, i32)) -> Self {
        let area = &screen.area;
        let margin = MARGIN * screen.scale;
        let share = |position: i32, start: i32, end: i32, size: i32| {
            let free = (end - start - size) as f32 - 2.0 * margin;
            if free < 1.0 {
                return 0.5;
            }
            ((position - start) as f32 - margin) / free
        };
        Self {
            x: share(x, area.left, area.right, size.cx),
            y: share(y, area.top, area.bottom, size.cy),
        }
    }

    /// Pulls a position to the edges and the middle of the screen if it is close.
    pub fn snapped(self, screen: &Screen, size: SIZE) -> Self {
        let area = &screen.area;
        let snap = |share: f32, length: i32| {
            let free = length as f32 - 2.0 * MARGIN * screen.scale;
            [0.0, 0.5, 1.0]
                .into_iter()
                .find(|target| ((share - target) * free).abs() < SNAP * screen.scale)
                .unwrap_or(share)
        };
        Self {
            x: snap(self.x, area.right - area.left - size.cx),
            y: snap(self.y, area.bottom - area.top - size.cy),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_covers_its_whole_screen() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let screen = rect(-1920, 0, 0, 1080);
        assert!(covers(&screen, &screen));
        // Some borderless modes are a little too big.
        assert!(covers(&rect(-1922, 0, 0, 1082), &screen));
        assert!(!covers(&rect(-1920, 0, 0, 1040), &screen));
    }

    const SIZE_A: SIZE = SIZE { cx: 340, cy: 116 };
    const SIZE_B: SIZE = SIZE { cx: 270, cy: 66 };

    fn screen() -> Screen {
        Screen {
            name: String::new(),
            area: RECT {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1080,
            },
            scale: 1.0,
        }
    }

    #[test]
    fn both_sizes_share_a_corner() {
        let place = Place::default();
        assert_eq!(place.corner(&screen(), SIZE_A), (-356, 16));
        assert_eq!(place.corner(&screen(), SIZE_B), (-286, 16));
        let bottom = Place { x: 1.0, y: 1.0 };
        assert_eq!(bottom.corner(&screen(), SIZE_B), (-286, 998));
    }

    #[test]
    fn corner_and_back() {
        for corner in [(-1000, 500), (-1920, 0), (-340, 964)] {
            let place = Place::from_corner(&screen(), SIZE_A, corner);
            assert_eq!(place.corner(&screen(), SIZE_A), corner);
        }
    }

    #[test]
    fn stays_on_the_screen_and_snaps() {
        let outside = Place::from_corner(&screen(), SIZE_A, (500, -300));
        assert_eq!(outside.corner(&screen(), SIZE_A), (-340, 0));
        let near = Place::from_corner(&screen(), SIZE_A, (-350, 21));
        assert_eq!(near.snapped(&screen(), SIZE_A), Place::default());
        let far = Place::from_corner(&screen(), SIZE_A, (-700, 300));
        assert_eq!(far.snapped(&screen(), SIZE_A), far);
    }
}
