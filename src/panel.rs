//! The settings window. Changes show on the overlay right away.

use std::sync::Arc;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, AlphaBlend, BLENDFUNCTION, BeginPaint, BitBlt, ClientToScreen,
    EndPaint, GetMonitorInfoW, HDC, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_LCONTROL, VK_LMENU,
    VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
    VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HICON, ICON_BIG, ICON_SMALL, IDC_ARROW,
    LoadCursorW, RegisterClassW, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW,
    SetForegroundWindow, SetWindowPos, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE,
    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_PAINT, WM_SETICON, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSW, WS_CAPTION,
    WS_MINIMIZEBOX, WS_SYSMENU,
};
use windows::core::{BOOL, Result, w};

use crate::layout::{Control, Kind, Layout, Options, Rect, SHAPES, Shape, contains, grow, rect};
use crate::paint::{Align, Canvas, Font, Painter};
use crate::place::{PLACES, Place};
use crate::player::State;
use crate::settings::{ACTIONS, BARS, Bar, Hotkey, Settings};
use crate::style::{STYLES, Style, hex, white};
use crate::tray;
use crate::view::{Frame, Picture};

const WIDTH: f32 = 880.0;
const HEIGHT: f32 = 772.0;
const EDGE: f32 = 28.0;
/// Where the second column starts.
const RIGHT: f32 = 484.0;
const ROWS_TOP: f32 = 312.0;
/// From one row to the next.
const ROW: f32 = 38.0;
const PLACE_FIELD: Rect = rect(
    156.0,
    ROWS_TOP + 8.0 * ROW,
    316.0,
    ROWS_TOP + 8.0 * ROW + 30.0,
);
const TILE: (f32, f32) = (197.0, 74.0);

const ICON_DOWN: &str = "\u{E70D}";

const STYLE_BITS: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Style(Style),
    Size(Kind, Shape),
    Bar(Bar),
    /// Longer or shorter pop-ups.
    Seconds(i32),
    GrowOnHover,
    ShrinkOnLeave,
    Animations,
    Place(Place),
    Locked,
    Competitive,
    /// Index in `ACTIONS`.
    Hotkey(usize, Option<Hotkey>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Change(Change),
    /// Wait for a new hotkey for this action.
    Capture(usize),
    StopCapture,
    /// Open the list of positions.
    PickPlace,
    WindowsColors,
    Close,
    Quit,
}

/// What the window shows.
pub struct Info<'a> {
    pub settings: &'a Settings,
    pub state: &'a State,
    /// Hotkeys that another program already has.
    pub taken: &'a [bool; ACTIONS.len()],
    pub blurred: bool,
    pub save_problem: Option<&'a str>,
}

enum Look {
    Tile(&'static str, bool),
    Segment(&'static str, bool),
    Button(&'static str),
    Switch(bool),
    Dropdown(&'static str),
    Key(String, bool),
}

struct Item {
    area: Rect,
    press: Press,
    look: Look,
}

/// Index in `PLACES`, unless the user dragged it somewhere else.
fn place_index(settings: &Settings) -> Option<usize> {
    PLACES
        .iter()
        .position(|(_, place)| settings.place.is_at(*place))
}

fn items(info: &Info, capturing: Option<usize>) -> Vec<Item> {
    let settings = info.settings;
    let mut items = Vec::new();
    for (index, (name, style)) in STYLES.into_iter().enumerate() {
        let left = EDGE + (index % 4) as f32 * (TILE.0 + 12.0);
        let top = 54.0 + (index / 4) as f32 * 108.0;
        items.push(Item {
            area: rect(left, top, left + TILE.0, top + TILE.1),
            press: Press::Change(Change::Style(style)),
            look: Look::Tile(name, settings.style == style),
        });
    }

    let row = |index: usize| ROWS_TOP + index as f32 * ROW;
    let mut segments = |index: usize, choices: Vec<(&'static str, bool, Change)>| {
        let width = (RIGHT - 40.0 - 156.0) / choices.len().max(4) as f32;
        for (place, (name, selected, change)) in choices.into_iter().enumerate() {
            let left = 156.0 + place as f32 * width;
            items.push(Item {
                area: rect(left, row(index), left + width, row(index) + 30.0),
                press: Press::Change(change),
                look: Look::Segment(name, selected),
            });
        }
    };
    let sizes = |kind: Kind, shapes: &[(&'static str, Shape)]| {
        let current = match kind {
            Kind::Popup => settings.popup_size,
            Kind::Controls => settings.controls_size,
        };
        shapes
            .iter()
            .map(|&(name, shape)| {
                let selected = shape.size(settings.style) == current;
                (name, selected, Change::Size(kind, shape))
            })
            .collect()
    };
    segments(0, sizes(Kind::Popup, &SHAPES));
    segments(1, sizes(Kind::Controls, &SHAPES[2..]));
    segments(
        4,
        BARS.into_iter()
            .map(|(name, bar)| (name, settings.bar == bar, Change::Bar(bar)))
            .collect(),
    );

    items.push(Item {
        area: rect(156.0, row(2) + 4.0, 196.0, row(2) + 26.0),
        press: Press::Change(Change::GrowOnHover),
        look: Look::Switch(settings.grow_on_hover),
    });
    items.push(Item {
        area: rect(156.0, row(3) + 4.0, 196.0, row(3) + 26.0),
        press: Press::Change(Change::ShrinkOnLeave),
        look: Look::Switch(settings.shrink_on_leave),
    });
    for (left, name, step) in [(156.0, "−", -1), (246.0, "+", 1)] {
        items.push(Item {
            area: rect(left, row(5), left + 30.0, row(5) + 30.0),
            press: Press::Change(Change::Seconds(step)),
            look: Look::Button(name),
        });
    }
    items.push(Item {
        area: rect(156.0, row(6) + 4.0, 196.0, row(6) + 26.0),
        press: Press::Change(Change::Animations),
        look: Look::Switch(settings.animations),
    });
    items.push(Item {
        area: rect(156.0, row(7) + 4.0, 196.0, row(7) + 26.0),
        press: Press::Change(Change::Competitive),
        look: Look::Switch(settings.competitive),
    });
    let place = place_index(settings).map_or("Your own spot", |index| PLACES[index].0);
    items.push(Item {
        area: PLACE_FIELD,
        press: Press::PickPlace,
        look: Look::Dropdown(place),
    });
    items.push(Item {
        area: rect(156.0, row(9) + 4.0, 196.0, row(9) + 26.0),
        press: Press::Change(Change::Locked),
        look: Look::Switch(settings.locked),
    });
    if settings.style == Style::Glass && !info.blurred {
        items.push(Item {
            area: rect(RIGHT, HEIGHT - 44.0, RIGHT + 176.0, HEIGHT - 16.0),
            press: Press::WindowsColors,
            look: Look::Button("Open Windows settings"),
        });
    }

    for (index, hotkey) in settings.hotkeys.iter().enumerate() {
        let top = ROWS_TOP + index as f32 * 31.0;
        let text = match hotkey {
            _ if capturing == Some(index) => "Press keys".to_owned(),
            Some(hotkey) => hotkey.to_string(),
            None => "Off".to_owned(),
        };
        items.push(Item {
            area: rect(WIDTH - EDGE - 150.0, top, WIDTH - EDGE, top + 26.0),
            press: Press::Capture(index),
            look: Look::Key(text, capturing == Some(index)),
        });
    }
    items.push(Item {
        area: rect(
            WIDTH - EDGE - 96.0,
            HEIGHT - 44.0,
            WIDTH - EDGE,
            HEIGHT - 16.0,
        ),
        press: Press::Quit,
        look: Look::Button("Quit Tacet"),
    });
    items
}

pub struct Panel {
    pub window: HWND,
    scale: f32,
    canvas: Option<Canvas>,
    /// Small pictures of each style, and the cover and bar they show.
    previews: Vec<Picture>,
    preview_key: (usize, Bar),
    hovered: Option<usize>,
    /// Moved with the Tab key.
    focused: Option<usize>,
    capturing: Option<usize>,
    note: Option<String>,
    /// Whether the user is in this window. The overlay then stays below it.
    pub active: bool,
}

impl Panel {
    pub fn capturing(&self) -> bool {
        self.capturing.is_some()
    }

    /// Starts or stops waiting for a hotkey.
    pub fn capture(&mut self, index: Option<usize>) {
        self.capturing = index;
        self.note = None;
    }

    /// Shows the list of positions below its field. Call it outside of `with_app`.
    pub fn pick_place(window: HWND, scale: f32, settings_place: Option<usize>) -> Option<Place> {
        let corner = |x: f32, y: f32| {
            let mut point = POINT {
                x: (x * scale).round() as i32,
                y: (y * scale).round() as i32,
            };
            let _ = unsafe { ClientToScreen(window, &mut point) };
            point
        };
        let field = RECT {
            left: corner(PLACE_FIELD.left, 0.0).x,
            top: corner(0.0, PLACE_FIELD.top).y,
            right: corner(PLACE_FIELD.right, 0.0).x,
            bottom: corner(0.0, PLACE_FIELD.bottom).y,
        };
        let names = PLACES.map(|(name, _)| name);
        let picked = tray::list(window, &names, settings_place, field);
        picked.map(|index| PLACES[index].1)
    }

    /// What `pick_place` needs.
    pub fn place_list(&self, settings: &Settings) -> (HWND, f32, Option<usize>) {
        (self.window, self.scale, place_index(settings))
    }

    fn position(&self, lparam: LPARAM) -> (f32, f32) {
        let (x, y) = (lparam.0 as i16, (lparam.0 >> 16) as i16);
        (f32::from(x) / self.scale, f32::from(y) / self.scale)
    }

    fn item_at(&self, info: &Info, (x, y): (f32, f32)) -> Option<usize> {
        items(info, self.capturing)
            .iter()
            .position(|item| contains(&item.area, x, y))
    }

    /// Returns true if something looks different now.
    pub fn mouse_moved(&mut self, info: &Info, lparam: LPARAM) -> bool {
        let hovered = self.item_at(info, self.position(lparam));
        std::mem::replace(&mut self.hovered, hovered) != hovered
    }

    pub fn click(&mut self, info: &Info, lparam: LPARAM) -> Option<Press> {
        self.focused = None;
        match self.item_at(info, self.position(lparam)) {
            Some(index) => Some(items(info, self.capturing)[index].press),
            None => self.capturing.map(|_| Press::StopCapture),
        }
    }

    pub fn key(&mut self, info: &Info, key: u32, modifiers: HOT_KEY_MODIFIERS) -> Option<Press> {
        let is = |wanted: VIRTUAL_KEY| key == u32::from(wanted.0);
        let Some(index) = self.capturing else {
            let count = items(info, None).len();
            if is(VK_TAB) {
                let step = if modifiers == MOD_SHIFT { count - 1 } else { 1 };
                self.focused = Some(self.focused.map_or(0, |index| (index + step) % count));
                return None;
            }
            if is(VK_RETURN) || is(VK_SPACE) {
                let index = self.focused.filter(|index| *index < count)?;
                return Some(items(info, None)[index].press);
            }
            return is(VK_ESCAPE).then_some(Press::Close);
        };
        if is(VK_ESCAPE) {
            return Some(Press::StopCapture);
        }
        if (is(VK_DELETE) || is(VK_BACK)) && modifiers.0 == 0 {
            return Some(Press::Change(Change::Hotkey(index, None)));
        }
        const MODIFIERS: [VIRTUAL_KEY; 11] = [
            VK_SHIFT,
            VK_LSHIFT,
            VK_RSHIFT,
            VK_CONTROL,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_MENU,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
        ];
        if MODIFIERS.into_iter().any(is) {
            return None;
        }
        let hotkey = match Hotkey::new(modifiers, key) {
            Ok(hotkey) => hotkey,
            Err(reason) => {
                self.note = Some(format!("Try another: {reason}"));
                return None;
            }
        };
        let other = info
            .settings
            .hotkeys
            .iter()
            .position(|other| *other == Some(hotkey))
            .filter(|other| *other != index);
        if let Some(other) = other {
            self.note = Some(format!("{hotkey} is already used for {}", ACTIONS[other].1));
            return None;
        }
        Some(Press::Change(Change::Hotkey(index, Some(hotkey))))
    }

    pub fn paint(&mut self, painter: &Painter, info: &Info, screen: HDC) -> Result<()> {
        let size = SIZE {
            cx: (WIDTH * self.scale).round() as i32,
            cy: (HEIGHT * self.scale).round() as i32,
        };
        let canvas = match self.canvas.take() {
            Some(canvas) if canvas.size == size => canvas,
            _ => Canvas::new(painter, size, self.scale)?,
        };
        let items = items(info, self.capturing);
        canvas.draw(&hex(0x141518), || {
            self.draw(&canvas, painter, info, &items);
            Ok(())
        })?;
        self.draw_previews(&canvas, painter, info, &items)?;
        unsafe {
            BitBlt(
                screen,
                0,
                0,
                size.cx,
                size.cy,
                Some(canvas.surface.dc),
                0,
                0,
                SRCCOPY,
            )?;
        }
        self.canvas = Some(canvas);
        Ok(())
    }

    fn draw(&self, canvas: &Canvas, painter: &Painter, info: &Info, items: &[Item]) {
        let font = |size, weight, align| Font {
            family: "Instrument Sans",
            size,
            weight,
            align,
        };
        let text = |text: &str, font: Font, area: Rect, opacity: f32| {
            canvas.text(painter, text, font, &area, &white(opacity));
        };
        let heading = font(15.0, 600, Align::Left);
        let label = font(13.5, 400, Align::Left);
        let small = font(12.5, 400, Align::Left);
        let middle = font(13.0, 500, Align::Center);

        text("Style", heading, rect(EDGE, 20.0, 400.0, 44.0), 0.94);
        let line = ROWS_TOP - 36.0;
        text(
            "Overlay",
            heading,
            rect(EDGE, line, 400.0, line + 24.0),
            0.94,
        );
        text(
            "Hotkeys",
            heading,
            rect(RIGHT, line, 700.0, line + 24.0),
            0.94,
        );

        let rows = [
            "Small size",
            "Big size",
            "Grow on hover",
            "Shrink on leave",
            "Song bar",
            "Pop-up time",
            "Animations",
            "Competitive",
            "Position",
            "Lock position",
        ];
        for (index, name) in rows.into_iter().enumerate() {
            let top = ROWS_TOP + index as f32 * ROW;
            text(name, label, rect(EDGE, top, 150.0, top + 30.0), 0.74);
        }
        let top = ROWS_TOP + 5.0 * ROW;
        let time = match info.settings.popup_seconds {
            Some(seconds) => format!("{seconds} s"),
            None => "Off".to_owned(),
        };
        text(&time, middle, rect(186.0, top, 246.0, top + 30.0), 0.94);

        let top = ROWS_TOP + 7.0 * ROW;
        let area = rect(210.0, top, RIGHT - 10.0, top + 30.0);
        text("No motion or live blur in games", small, area, 0.6);

        let hints = [
            "New songs pop up small. Click the overlay to switch between small and big.",
            if info.settings.locked {
                "Unlock it to move or resize it with the mouse."
            } else {
                "Drag it to move it. Drag its edges to resize it."
            },
        ];
        for (index, hint) in hints.into_iter().enumerate() {
            let top = HEIGHT - 72.0 + index as f32 * 18.0;
            text(hint, small, rect(EDGE, top, RIGHT - 10.0, top + 18.0), 0.6);
        }
        if info.settings.style == Style::Glass && !info.blurred {
            text(
                "Glass can't blur the game: Windows transparency effects are off.",
                small,
                rect(EDGE, HEIGHT - 32.0, RIGHT - 10.0, HEIGHT - 12.0),
                0.94,
            );
        }

        for (index, (_, name, _)) in ACTIONS.into_iter().enumerate() {
            let top = ROWS_TOP + index as f32 * 31.0;
            text(name, label, rect(RIGHT, top, 690.0, top + 26.0), 0.74);
            if info.taken[index] {
                let area = rect(RIGHT + 120.0, top, WIDTH - EDGE - 160.0, top + 26.0);
                let right = font(12.5, 400, Align::Right);
                canvas.text(painter, "In use", right, &area, &hex(0xffa28a));
            }
        }
        let note = match (&self.note, self.capturing, info.save_problem) {
            (Some(note), ..) => note,
            (None, Some(_), _) => "Esc cancels, Delete turns it off",
            (None, None, Some(problem)) => problem,
            (None, None, None) => "Click one to change it",
        };
        let right = font(12.5, 400, Align::Right);
        let area = rect(RIGHT + 70.0, line, WIDTH - EDGE, line + 24.0);
        text(note, right, area, 0.6);

        // One box behind each group of segments.
        for (index, count) in [(0.0, 4.0), (1.0, 2.0), (4.0, 5.0)] {
            let top = ROWS_TOP + index * ROW;
            let width = (RIGHT - 40.0 - 156.0) / f32::max(count, 4.0);
            let area = rect(156.0, top, 156.0 + count * width, top + 30.0);
            canvas.fill(&area, 7.0, &white(0.06));
        }
        for (index, item) in items.iter().enumerate() {
            let area = &item.area;
            let hovered = self.hovered == Some(index);
            match &item.look {
                Look::Tile(name, selected) => {
                    canvas.fill(area, 8.0, &hex(if hovered { 0x464c55 } else { 0x3b4048 }));
                    if *selected {
                        canvas.outline(&grow(area, 4.0), 12.0, 2.0, &white(0.94));
                    }
                    let below = rect(area.left, area.bottom + 6.0, area.right, area.bottom + 26.0);
                    let weight = if *selected { 600 } else { 400 };
                    let opacity = if *selected || hovered { 0.94 } else { 0.7 };
                    text(name, font(13.0, weight, Align::Left), below, opacity);
                }
                Look::Segment(name, selected) => {
                    if *selected {
                        canvas.fill(&grow(area, -2.0), 5.0, &white(0.16));
                    }
                    let opacity = if *selected || hovered { 0.94 } else { 0.66 };
                    text(name, middle, *area, opacity);
                }
                Look::Button(name) => {
                    canvas.fill(area, 6.0, &white(if hovered { 0.16 } else { 0.1 }));
                    text(name, middle, *area, 0.94);
                }
                Look::Switch(on) => {
                    let radius = (area.bottom - area.top) / 2.0;
                    canvas.fill(area, radius, &white(if *on { 0.94 } else { 0.18 }));
                    let x = if *on {
                        area.right - radius
                    } else {
                        area.left + radius
                    };
                    let y = area.top + radius;
                    let dot = grow(&rect(x, y, x, y), radius - 3.0);
                    let color = if *on { hex(0x141518) } else { white(0.94) };
                    canvas.fill(&dot, radius - 3.0, &color);
                }
                Look::Dropdown(name) => {
                    canvas.fill(area, 6.0, &white(if hovered { 0.16 } else { 0.1 }));
                    let (left, right) = (area.left + 12.0, area.right - 12.0);
                    let words = font(13.0, 500, Align::Left);
                    text(name, words, rect(left, area.top, right, area.bottom), 0.94);
                    let arrow = rect(right - 12.0, area.top, right, area.bottom);
                    text(ICON_DOWN, Font::icon(10.0), arrow, 0.74);
                }
                Look::Key(name, waiting) => {
                    let shade = match (*waiting, hovered) {
                        (true, _) => 0.2,
                        (false, true) => 0.12,
                        (false, false) => 0.06,
                    };
                    canvas.fill(area, 6.0, &white(shade));
                    let opacity = if name == "Off" { 0.6 } else { 0.94 };
                    text(name, middle, *area, opacity);
                }
            }
            if self.focused == Some(index) {
                canvas.outline(&grow(area, 3.0), 9.0, 2.0, &hex(0x8fb4ff));
            }
        }
    }

    /// Puts a small picture of the real overlay in each style tile.
    fn draw_previews(
        &mut self,
        canvas: &Canvas,
        painter: &Painter,
        info: &Info,
        items: &[Item],
    ) -> Result<()> {
        let cover = info.state.cover.as_ref();
        let key = (
            cover.map_or(0, |cover| Arc::as_ptr(cover) as usize),
            info.settings.bar,
        );
        let normal = Shape::Compact.size(Style::Tint);
        let scale = (TILE.0 - 16.0) / normal.width * self.scale;
        if self.previews.is_empty() || self.preview_key != key {
            self.previews.clear();
            let mut state = info.state.clone();
            if state.title.is_empty() {
                state.connected = true;
                state.title = "Song title".to_owned();
                state.artist = "Artist".to_owned();
            }
            for (_, style) in STYLES {
                let options = Options {
                    kind: Kind::Popup,
                    style,
                    bar: info.settings.bar,
                    long: false,
                };
                let layout = Layout::new(options, normal);
                let mut picture = Picture::new(painter, &layout, scale)?;
                let frame = Frame {
                    layout: &layout,
                    state: &state,
                    bar: info.settings.bar,
                    dragging: Some((Control::Seek, 0.4)),
                    show_volume: false,
                    phase: 0.0,
                    swell: 1.0,
                    spin: 0.0,
                    blurred: false,
                    only_moving: false,
                    growing: false,
                };
                picture.draw(painter, &frame)?;
                self.previews.push(picture);
            }
            self.preview_key = key;
        }
        for (picture, item) in self.previews.iter().zip(items) {
            let area = canvas.pixels(&item.area);
            let SIZE { cx, cy } = picture.canvas.size;
            let left = (area.left + area.right - cx) / 2;
            let top = (area.top + area.bottom - cy) / 2;
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            unsafe {
                AlphaBlend(
                    canvas.surface.dc,
                    left,
                    top,
                    cx,
                    cy,
                    picture.canvas.surface.dc,
                    0,
                    0,
                    cx,
                    cy,
                    blend,
                )
                .ok()?;
            }
        }
        Ok(())
    }
}

/// Opens the window on the screen with this point. Call it outside of `with_app`.
pub fn open(near: POINT, dpi_scale: f32, icon: HICON) -> Result<Panel> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("TacetSettings");
        // Registering it again fails, and that is fine.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: icon,
            lpszClassName: class,
            ..Default::default()
        });
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(
            MonitorFromPoint(near, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        let work = monitor.rcWork;
        // On small screens everything gets a bit smaller, so nothing is cut off.
        let scale = dpi_scale.min((work.bottom - work.top - 60) as f32 / HEIGHT);
        let mut area = RECT {
            left: 0,
            top: 0,
            right: (WIDTH * scale).round() as i32,
            bottom: (HEIGHT * scale).round() as i32,
        };
        let dpi = (dpi_scale * 96.0).round() as u32;
        AdjustWindowRectExForDpi(&mut area, STYLE_BITS, false, WINDOW_EX_STYLE(0), dpi)?;
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("Tacet settings"),
            STYLE_BITS,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )?;
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of::<BOOL>() as u32,
        );
        for size in [ICON_SMALL, ICON_BIG] {
            SendMessageW(
                window,
                WM_SETICON,
                Some(WPARAM(size as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }
        Ok(Panel {
            window,
            scale,
            canvas: None,
            previews: Vec::new(),
            preview_key: (0, Bar::Wave),
            hovered: None,
            focused: None,
            capturing: None,
            note: None,
            active: false,
        })
    }
}

pub fn show(window: HWND) {
    unsafe {
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
    }
}

pub fn redraw(window: HWND) {
    let _ = unsafe { InvalidateRect(Some(window), None, false) };
}

fn pressed_modifiers() -> HOT_KEY_MODIFIERS {
    let mut modifiers = HOT_KEY_MODIFIERS(0);
    for (key, modifier) in [
        (VK_CONTROL, MOD_CONTROL),
        (VK_MENU, MOD_ALT),
        (VK_SHIFT, MOD_SHIFT),
    ] {
        if unsafe { GetKeyState(i32::from(key.0)) } < 0 {
            modifiers |= modifier;
        }
    }
    modifiers
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let default = || unsafe { DefWindowProcW(window, message, wparam, lparam) };
    let press = match message {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            unsafe {
                let screen = BeginPaint(window, &mut paint);
                crate::with_app(|app| {
                    let _ =
                        app.with_panel(|panel, painter, info| panel.paint(painter, info, screen));
                });
                let _ = EndPaint(window, &paint);
            }
            return LRESULT(0);
        }
        // `paint` covers everything.
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            let mut leave = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                ..Default::default()
            };
            let _ = unsafe { TrackMouseEvent(&mut leave) };
            let changed = crate::with_app(|app| {
                app.with_panel(|panel, _, info| panel.mouse_moved(info, lparam))
            });
            if changed.flatten() == Some(true) {
                redraw(window);
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            crate::with_app(|app| app.with_panel(|panel, _, _| panel.hovered = None));
            redraw(window);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            crate::with_app(|app| app.with_panel(|panel, _, info| panel.click(info, lparam)))
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let modifiers = pressed_modifiers();
            let handled = crate::with_app(|app| {
                app.with_panel(|panel, _, info| {
                    // Alt+F4, Alt+Space and so on must keep working.
                    let ours = message == WM_KEYDOWN || panel.capturing();
                    ours.then(|| panel.key(info, wparam.0 as u32, modifiers))
                })
            });
            match handled.flatten() {
                Some(Some(press)) => Some(Some(press)),
                _ => return default(),
            }
        }
        // Letting go of Alt would open the window menu.
        WM_SYSKEYUP => return LRESULT(0),
        WM_KILLFOCUS => Some(Some(Some(Press::StopCapture))),
        WM_ACTIVATE => {
            crate::panel_activated(wparam.0 & 0xffff != 0);
            return default();
        }
        WM_DPICHANGED => {
            let area = unsafe { &*(lparam.0 as *const RECT) };
            let scale = (wparam.0 & 0xffff) as f32 / 96.0;
            crate::with_app(|app| app.with_panel(|panel, _, _| panel.scale = scale));
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            unsafe {
                let _ = SetWindowPos(window, None, area.left, area.top, width, height, flags);
            }
            redraw(window);
            return LRESULT(0);
        }
        WM_DESTROY => {
            crate::panel_closed();
            return LRESULT(0);
        }
        _ => return default(),
    };
    if let Some(press) = press.flatten().flatten() {
        if press == Press::Close {
            let _ = unsafe { DestroyWindow(window) };
            return LRESULT(0);
        }
        crate::panel_pressed(press);
    }
    redraw(window);
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_stay_apart_and_inside() {
        let settings = Settings {
            style: Style::Glass,
            ..Settings::default()
        };
        let info = Info {
            settings: &settings,
            state: &State::default(),
            taken: &[false; ACTIONS.len()],
            blurred: false,
            save_problem: None,
        };
        let items = items(&info, None);
        for (index, Item { area, .. }) in items.iter().enumerate() {
            assert!(area.left >= EDGE && area.right <= WIDTH - EDGE + 0.1);
            assert!(area.top >= 0.0 && area.bottom <= HEIGHT);
            for Item { area: other, .. } in &items[index + 1..] {
                assert!(
                    area.right <= other.left + 0.1
                        || other.right <= area.left + 0.1
                        || area.bottom <= other.top
                        || other.bottom <= area.top,
                    "{area:?} over {other:?}"
                );
            }
        }
    }
}
