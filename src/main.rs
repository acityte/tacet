// Release builds run without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cover;
mod glass;
mod layout;
mod log;
mod motion;
mod paint;
mod panel;
mod place;
mod player;
mod settings;
mod style;
mod tray;
mod view;
mod volume;

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_NOREPEAT, RegisterHotKey, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, UnregisterHotKey,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, FindWindowW, GetCursorInfo, GetCursorPos, HICON, HTCLIENT, HWND_TOPMOST,
    IDC_ARROW, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, KillTimer, LoadCursorW,
    MA_NOACTIVATE, MB_ICONWARNING, MSG, MessageBoxW, PBT_APMRESUMEAUTOMATIC, PM_REMOVE,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SW_HIDE,
    SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetCursor,
    SetTimer, SetWindowPos, ShowWindow, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_HOTKEY, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_POWERBROADCAST, WM_QUIT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WaitMessage,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

use glass::Glass;
use layout::{Control, Kind, Layout, Options, SHAPES, Size};
use paint::Painter;
use panel::{Change, Info, Panel, Press as PanelPress};
use place::{Place, Screen};
use player::{Command, Player, SECOND, State, WM_PLAYER_CHANGED};
use settings::{ACTIONS, Action, BARS, KINDS, SWITCH, Settings};
use style::{STYLES, Style};
use tray::{Choice, WM_TRAY};
use view::{Frame, Spot, View, real_size};

const CLASS: PCWSTR = w!("TacetOverlay");
/// Sent by a second copy before it stops.
const WM_SHOW_OVERLAY: u32 = WM_APP + 3;

const VOLUME_STEP: f32 = 0.05;
/// Seconds.
const SEEK_STEP: i64 = 10;

const FRAME_TIMER: usize = 1;
/// How often the time label updates.
const CLOCK_STEP: Duration = Duration::from_millis(500);
const FADE_IN: Duration = Duration::from_millis(200);
const FADE_OUT: Duration = Duration::from_millis(280);
/// How long it takes to change size.
const GROW: Duration = Duration::from_millis(380);
/// How long the mouse has to stay on it before it grows. Passing over it does nothing.
const HOVER: Duration = Duration::from_millis(150);
/// How long the mouse has to be gone before it shrinks. It may slip off for a moment.
const LEAVE: Duration = Duration::from_millis(500);
/// How far the overlay slides while it fades in.
const SLIDE: f32 = 14.0;
/// Radians per second.
const WAVE_SPEED: f32 = 10.0;
/// The wave rises when a song starts, and goes flat when it pauses.
const RISE: Duration = Duration::from_millis(800);
const CALM: Duration = Duration::from_millis(550);
/// As fast as a record really turns.
const DISC_SPEED: f32 = TAU / 1.8;

/// How close to an edge or a corner the mouse has to be to resize.
const EDGE: f32 = 6.0;
const CORNER: f32 = 14.0;
/// A click may move the mouse this far.
const CLICK_SLACK: f32 = 4.0;

struct App {
    window: HWND,
    icon: HICON,
    player: Player,
    view: View,
    settings: Settings,
    /// Hotkeys that another program already has.
    taken: [bool; ACTIONS.len()],
    save_problem: Option<String>,
    panel: Option<Panel>,
    screen: Screen,
    /// Whether Windows can blur what is behind Glass.
    blurred: bool,
    /// Windows sends this when the taskbar has restarted.
    taskbar_created: u32,

    /// What the held mouse button is doing.
    press: Option<Press>,
    menu_open: bool,
    kind: Kind,
    /// Where the overlay is going. `opacity` follows it.
    shown: bool,
    opacity: f32,
    /// What it changes size from, and how far it is, from 0 to 1.
    growth: Option<(Layout, f32)>,
    /// The last layout on the screen.
    drawn: Option<Layout>,
    /// When the pop-up goes away by itself.
    hide_at: Option<Instant>,
    /// The mouse is on the overlay.
    over: Option<Over>,
    /// When the big size shrinks, after the mouse has left it.
    shrink_at: Option<Instant>,
    /// Until when the pop-up shows the volume. A pop-up that closes keeps showing it.
    show_volume: Option<Instant>,
    /// Title and artist, to notice a new song.
    song: (String, String),
    phase: f32,
    /// Height of the wave, from 0 to 1.
    swell: f32,
    spin: f32,
    spot: Spot,
    last_frame: Instant,
    /// It fades or changes size, so `main` draws a frame for every picture of the screen.
    animating: bool,
    /// The last frame that drew more than the moving parts.
    last_full_frame: Instant,
}

#[derive(Clone, Copy)]
struct Over {
    /// Where the mouse came in. The overlay can also appear under a mouse that lies still.
    from: (i32, i32),
    /// When it grows. `None` until the mouse moves, and after it has grown or was clicked.
    grow_at: Option<Instant>,
    waiting: bool,
}

#[derive(Clone, Copy)]
enum Press {
    Slider(Control, f32),
    Move {
        from: (i32, i32),
        /// Where in the overlay the mouse is, from 0 to 1.
        grab: (f32, f32),
        moved: bool,
    },
    Resize {
        edges: Edges,
        from: (i32, i32),
        /// The overlay at the start.
        area: RECT,
    },
}

/// -1 is left or top, 1 is right or bottom, and 0 is neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Edges {
    x: i32,
    y: i32,
}

impl Edges {
    fn at(size: Size, scale: f32, x: f32, y: f32) -> Option<Self> {
        let side = |position: f32, length: f32, reach: f32| {
            if position < reach {
                -1
            } else if position >= length - reach {
                1
            } else {
                0
            }
        };
        let edges = |reach| Self {
            x: side(x, size.width, reach),
            y: side(y, size.height, reach),
        };
        // Round corners are empty at the very end, so corners reach further in.
        let corner = edges(CORNER * scale.max(1.0));
        if corner.x != 0 && corner.y != 0 {
            return Some(corner);
        }
        let edge = edges(EDGE);
        (edge.x != 0 || edge.y != 0).then_some(edge)
    }

    fn cursor(self) -> PCWSTR {
        match self.x * self.y {
            1 => IDC_SIZENWSE,
            -1 => IDC_SIZENESW,
            _ if self.y == 0 => IDC_SIZEWE,
            _ => IDC_SIZENS,
        }
    }
}

/// What the windows have to do after a frame. `App` can't do it, see `with_app`.
struct Next {
    visible: bool,
    /// Whether to put the overlay back on top.
    raise: bool,
    /// The window it goes below. Usually none.
    below: Option<HWND>,
    /// Leave the order of the windows alone.
    keep_order: bool,
    /// Milliseconds.
    timer: Option<u32>,
    /// The blur behind it. Not used when only the moving parts were drawn.
    glass: Option<glass::Shape>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static GLASS: RefCell<Option<Glass>> = const { RefCell::new(None) };
}

/// Does nothing before the app has started.
/// Don't show, hide or destroy windows inside: they can call back here and get `None`.
fn with_app<T>(action: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|app| Some(action(app.try_borrow_mut().ok()?.as_mut()?)))
}

fn main() -> Result<()> {
    unsafe {
        // Windows frees this when the program ends. A second copy sees it and stops.
        let _mutex = CreateMutexW(None, false, w!("TacetSingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            show_first_copy();
            return Ok(());
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;

        let settings = settings::load();
        log::start();
        let window = create_window()?;
        let view = View::new(window)?;
        let icon = tray::icon(&view.painter, 32)?;
        let mut app = App {
            window,
            icon,
            player: Player::start(window),
            view,
            taken: [false; ACTIONS.len()],
            save_problem: None,
            panel: None,
            screen: settings
                .screen
                .as_deref()
                .map_or_else(Screen::main, Screen::named),
            blurred: glass::is_available(),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            settings,
            press: None,
            menu_open: false,
            kind: Kind::Popup,
            shown: false,
            opacity: 0.0,
            growth: None,
            drawn: None,
            hide_at: None,
            over: None,
            shrink_at: None,
            show_volume: None,
            song: Default::default(),
            phase: 0.0,
            swell: 0.0,
            spin: 0.0,
            spot: Spot {
                x: 0,
                y: 0,
                opacity: 0.0,
            },
            last_frame: Instant::now(),
            animating: false,
            last_full_frame: Instant::now(),
        };
        app.register_hotkeys();
        let mut problems = std::mem::take(&mut app.settings.problems);
        for (hotkey, taken) in app.settings.hotkeys.iter().zip(app.taken) {
            if let (Some(hotkey), true) = (hotkey, taken) {
                problems.push(format!("{hotkey} is already in use"));
            }
        }
        APP.set(Some(app));
        tray::add(window, icon);

        if !problems.is_empty() {
            let text = format!(
                "Some settings won't work:\n\n{}\n\nYou can change them in Tacet's settings.",
                problems.join("\n")
            );
            MessageBoxW(None, &HSTRING::from(text), w!("Tacet"), MB_ICONWARNING);
        }

        with_app(App::greet);
        update(window, true);

        let mut message = MSG::default();
        'running: loop {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    break 'running;
                }
                DispatchMessageW(&message);
            }
            if with_app(|app| app.animating) != Some(true) {
                let _ = WaitMessage();
                continue;
            }
            // Timers are too slow and uneven for this. While the screen is off, Windows may not
            // wait here.
            let before = Instant::now();
            if DwmFlush().is_err() || before.elapsed() < Duration::from_micros(500) {
                std::thread::sleep(Duration::from_millis(5));
            }
            update(window, false);
        }
        tray::remove(window);
        // Free the drawing objects now. Doing it while the thread shuts down can hang.
        drop(GLASS.take());
        drop(APP.take());
        let _ = DestroyIcon(icon);
    }
    Ok(())
}

/// The user opened Tacet while it was already running.
unsafe fn show_first_copy() {
    unsafe {
        if let Ok(window) = FindWindowW(CLASS, None) {
            let _ = PostMessageW(Some(window), WM_SHOW_OVERLAY, WPARAM(0), LPARAM(0));
        }
    }
}

/// Starts hidden. `update` sets its size and shows it.
unsafe fn create_window() -> Result<HWND> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&window_class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        // NOACTIVATE keeps focus in the game. TOOLWINDOW hides it from the taskbar and Alt+Tab.
        // LAYERED lets the game show through.
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            CLASS,
            w!("Tacet"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

impl App {
    fn register_hotkeys(&mut self) {
        self.unregister_hotkeys();
        for (id, hotkey) in self.settings.hotkeys.iter().enumerate() {
            self.taken[id] = hotkey.is_some_and(|hotkey| {
                let modifiers = hotkey.modifiers | MOD_NOREPEAT;
                unsafe {
                    RegisterHotKey(Some(self.window), id as i32, modifiers, hotkey.key).is_err()
                }
            });
        }
    }

    fn unregister_hotkeys(&self) {
        for id in 0..ACTIONS.len() {
            let _ = unsafe { UnregisterHotKey(Some(self.window), id as i32) };
        }
    }

    fn save(&mut self, values: &[(&str, String)]) {
        self.save_problem = settings::save(values)
            .err()
            .map(|error| format!("Couldn't save: {error}"));
    }

    fn size(&self, kind: Kind) -> Size {
        let size = match kind {
            Kind::Popup => self.settings.popup_size,
            Kind::Controls => self.settings.controls_size,
        };
        size.clamped(kind, self.settings.style)
    }

    fn set_size(&mut self, kind: Kind, size: Size) {
        match kind {
            Kind::Popup => self.settings.popup_size = size,
            Kind::Controls => self.settings.controls_size = size,
        }
    }

    fn save_size(&mut self, kind: Kind) {
        let name = match kind {
            Kind::Popup => "popup_size",
            Kind::Controls => "controls_size",
        };
        let Size { width, height } = self.size(kind);
        self.save(&[(name, format!("{width}x{height}"))]);
    }

    fn save_place(&mut self) {
        let Place { x, y } = self.settings.place;
        let screen = self.settings.screen.clone();
        self.save(&[
            ("position", format!("{x:.4}, {y:.4}")),
            ("screen", screen.unwrap_or_else(|| "main".to_owned())),
        ]);
    }

    fn layout(&self, state: &State) -> Layout {
        let options = Options {
            kind: self.kind,
            style: self.settings.style,
            bar: self.settings.bar,
            long: state.duration >= 3600 * SECOND,
        };
        Layout::new(options, self.size(self.kind))
    }

    /// Whether the overlay stays until the user closes it.
    fn stays_open(&self) -> bool {
        self.shown && self.hide_at.is_none()
    }

    /// Motion and live blur over a game can make Windows show the game's frames later.
    /// Competitive mode does without both.
    fn is_plain(&self) -> bool {
        self.settings.competitive && place::is_game_in_front()
    }

    /// Shows the small overlay for a moment. Leaves the controls alone if they are open.
    fn pop_up(&mut self) {
        let Some(seconds) = self.settings.popup_seconds else {
            return;
        };
        if self.stays_open() {
            return;
        }
        // While the controls fade out, let them finish instead of changing shape.
        if self.opacity == 0.0 {
            self.kind = Kind::Popup;
        }
        self.shown = true;
        self.hide_at = Some(Instant::now() + Duration::from_secs(seconds.into()));
    }

    /// Shows that Tacet has started, also when nothing is playing or pop-ups are off.
    fn greet(&mut self) {
        let seconds = self.settings.popup_seconds.unwrap_or(4);
        self.shown = true;
        self.hide_at = Some(Instant::now() + Duration::from_secs(seconds.into()));
    }

    /// Changes between the small and the big size.
    fn turn_into(&mut self, kind: Kind) {
        if self.opacity > 0.0 && self.settings.animations {
            self.growth = self.drawn.clone().map(|layout| (layout, 0.0));
        }
        self.kind = kind;
        self.shrink_at = None;
        // It only grows again after the mouse has left.
        if let Some(over) = &mut self.over {
            over.grow_at = None;
            over.waiting = false;
        }
    }

    /// Grows under the mouse and shrinks after it has left. Neither changes what the hotkey shows.
    /// Returns when to look again.
    fn resize_by_itself(&mut self, now: Instant) -> Option<Instant> {
        // In a game the mouse is often hidden, but still somewhere on the screen.
        let over = self.over.filter(|_| is_mouse_visible());
        let busy = self.press.is_some() || self.menu_open;
        if !self.shown {
            self.shrink_at = None;
            return None;
        }
        if busy {
            self.shrink_at = self.shrink_at.map(|_| now + LEAVE);
            return self.shrink_at;
        }
        match self.kind {
            Kind::Popup => {
                let grow_at = over.filter(|_| self.settings.grow_on_hover)?.grow_at?;
                if now < grow_at {
                    return Some(grow_at);
                }
                self.turn_into(Kind::Controls);
                self.show_volume = None;
                self.player.send(Command::Refresh);
                None
            }
            Kind::Controls => {
                if !self.settings.shrink_on_leave || over.is_some() {
                    self.shrink_at = None;
                    return None;
                }
                // The game took the mouse away.
                if self.over.is_some() {
                    self.shrink_at.get_or_insert(now + LEAVE);
                }
                let shrink_at = self.shrink_at?;
                if now < shrink_at {
                    return Some(shrink_at);
                }
                self.turn_into(Kind::Popup);
                None
            }
        }
    }

    fn open(&mut self, kind: Kind) {
        self.turn_into(kind);
        self.shown = true;
        self.hide_at = None;
        self.show_volume = None;
        // Volume changes in the Windows mixer don't notify us, so read it again.
        self.player.send(Command::Refresh);
    }

    fn toggle(&mut self) {
        if self.stays_open() {
            self.shown = false;
        } else {
            self.open(self.settings.opens);
        }
    }

    fn run(&mut self, action: Action) {
        let command = match action {
            Action::ToggleOverlay => return self.toggle(),
            Action::PlayPause => Command::PlayPause,
            Action::Next => Command::Next,
            Action::Previous => Command::Previous,
            Action::SeekForward => Command::SeekBy(SEEK_STEP),
            Action::SeekBack => Command::SeekBy(-SEEK_STEP),
            Action::VolumeUp => Command::ChangeVolume(VOLUME_STEP),
            Action::VolumeDown => Command::ChangeVolume(-VOLUME_STEP),
            Action::Shuffle => Command::ToggleShuffle,
            Action::Repeat => Command::CycleRepeat,
        };
        self.player.send(command);
        self.pop_up();
        let seconds = self.settings.popup_seconds.unwrap_or(4);
        self.show_volume = matches!(action, Action::VolumeUp | Action::VolumeDown)
            .then(|| Instant::now() + Duration::from_secs(seconds.into()));
    }

    fn player_changed(&mut self) {
        let state = self.player.state();
        let song = (state.title, state.artist);
        if song != self.song {
            let named = !song.0.is_empty();
            self.song = song;
            if named {
                self.show_volume = None;
                self.pop_up();
            }
        }
    }

    /// Moves the animations on and draws. `changed` means something other than time did.
    fn frame(&mut self, changed: bool) -> Next {
        let now = Instant::now();
        let elapsed = now - self.last_frame;
        self.last_frame = now;
        let hovered = self.settings.grow_on_hover && self.over.is_some() && is_mouse_visible();
        if self.press.is_some() || self.menu_open || hovered {
            self.stay_longer();
        }
        if self.hide_at.is_some_and(|time| now >= time) {
            self.shown = false;
            self.hide_at = None;
        }
        let old = self.kind;
        let look_again = self.resize_by_itself(now);
        let volume_over = self.show_volume.is_some_and(|time| now >= time);
        if volume_over && self.stays_open() {
            self.show_volume = None;
        }
        let changed = changed || volume_over || self.kind != old;

        // The first frame of an animation must not jump ahead.
        let longest = if self.animating { 33 } else { 6 };
        let step_time = elapsed.min(Duration::from_millis(longest)).as_secs_f32();
        let animate = self.settings.animations;
        let target = if self.shown { 1.0 } else { 0.0 };
        let fading = self.opacity != target;
        if animate {
            let time = if self.shown { FADE_IN } else { FADE_OUT };
            let step = step_time / time.as_secs_f32();
            self.opacity += (target - self.opacity).clamp(-step, step);
        } else {
            self.opacity = target;
        }
        if self.opacity == 0.0 && !self.shown {
            self.growth = None;
            self.show_volume = None;
            self.over = None;
            self.shrink_at = None;
            self.animating = false;
            return Next {
                visible: false,
                raise: false,
                below: None,
                keep_order: false,
                timer: None,
                glass: None,
            };
        }

        let state = self.player.state();
        let only_moving =
            !changed && !fading && self.growth.is_none() && now - self.last_full_frame < CLOCK_STEP;
        if !only_moving {
            self.last_full_frame = now;
        }
        let wanted = if state.playing { 1.0 } else { 0.0 };
        let plain = self.is_plain();
        let blurred = self.blurred && !plain;
        let moving = animate && !plain;
        if moving {
            let elapsed = elapsed.min(Duration::from_millis(33)).as_secs_f32();
            let time = if state.playing { RISE } else { CALM };
            let step = elapsed / time.as_secs_f32();
            self.swell += (wanted - self.swell).clamp(-step, step);
        } else {
            self.swell = wanted;
        }
        if moving && (state.playing || self.swell > 0.0) {
            let elapsed = elapsed.min(Duration::from_millis(100)).as_secs_f32();
            self.phase = (self.phase + elapsed * WAVE_SPEED) % TAU;
            self.spin = (self.spin + elapsed * DISC_SPEED) % TAU;
        }

        let mut layout = self.layout(&state);
        if let Some((from, share)) = &mut self.growth {
            *share += step_time / GROW.as_secs_f32();
            if *share < 1.0 {
                layout = Layout::between(from, &layout, spring(*share));
            } else {
                self.growth = None;
            }
        }
        let scale = self.screen.scale;
        let size = real_size(&layout, scale);
        let (x, y) = self.settings.place.corner(&self.screen, size);
        // Fast at first, then slower.
        let eased = 1.0 - (1.0 - self.opacity).powi(3);
        let slide = if self.shown { 1.0 - eased } else { 0.0 };
        // It comes from the nearest edge.
        let from = if self.settings.place.y > 0.5 {
            1.0
        } else {
            -1.0
        };
        self.spot = Spot {
            x,
            y: y + (from * slide * SLIDE * scale).round() as i32,
            opacity: eased,
        };
        let frame = Frame {
            layout: &layout,
            state: &state,
            bar: self.settings.bar,
            dragging: match self.press {
                Some(Press::Slider(control, value)) => Some((control, value)),
                _ => None,
            },
            show_volume: self.show_volume.is_some(),
            phase: self.phase,
            // Slow at both ends.
            swell: self.swell * self.swell * (3.0 - 2.0 * self.swell),
            spin: self.spin,
            blurred,
            only_moving,
            growing: self.growth.is_some(),
        };
        let moves = moving && (state.playing || self.swell > 0.0) && frame.moves();
        let _ = self.view.show(&frame, scale, self.spot);

        self.animating = self.opacity != target || self.growth.is_some();
        let timer = if self.animating || moves {
            // Windows rounds this up to about 60 frames per second. While `animating`, it only
            // matters when a menu is open and `main` can't draw.
            Some(10)
        } else if state.playing || self.settings.competitive {
            // Competitive mode also has to notice when a game comes to the front.
            Some(CLOCK_STEP.as_millis() as u32)
        } else {
            None
        };
        // Wake up in time to hide the pop-up or the volume in it, or to change size.
        let wake_in = [self.hide_at.or(self.show_volume), look_again]
            .into_iter()
            .flatten()
            .min()
            .map(|time| time.saturating_duration_since(now).as_millis() as u32 + 1);
        let glass = self.settings.style == Style::Glass && blurred;
        let glass = glass.then(|| {
            let radius = Style::Glass.look().panel_radius * layout.scale;
            glass::Shape {
                area: area_at((self.spot.x, self.spot.y), size),
                radius: radius.min(layout.size.height / 2.0) * scale,
                opacity: eased,
            }
        });
        self.drawn = Some(layout);
        Next {
            visible: true,
            raise: !only_moving,
            below: self
                .panel
                .as_ref()
                .filter(|panel| panel.active)
                .map(|panel| panel.window),
            keep_order: self.menu_open,
            timer: match (timer, wake_in) {
                (Some(timer), Some(wake_in)) => Some(timer.min(wake_in)),
                (timer, wake_in) => timer.or(wake_in),
            },
            glass,
        }
    }

    /// Mouse position on the screen, from a position in the window.
    fn on_screen(&self, lparam: LPARAM) -> (i32, i32) {
        let (x, y) = (lparam.0 as i16, (lparam.0 >> 16) as i16);
        (self.spot.x + i32::from(x), self.spot.y + i32::from(y))
    }

    /// Mouse position in the units of `Layout`.
    fn in_layout(&self, (x, y): (i32, i32)) -> (f32, f32) {
        (
            (x - self.spot.x) as f32 / self.screen.scale,
            (y - self.spot.y) as f32 / self.screen.scale,
        )
    }

    /// Returns true when a drag starts.
    fn mouse_down(&mut self, lparam: LPARAM) -> bool {
        // It must not grow right after a click or a drag.
        if let Some(over) = &mut self.over {
            over.waiting = false;
            over.grow_at = None;
        }
        let mouse = self.on_screen(lparam);
        let (x, y) = self.in_layout(mouse);
        let layout = self.layout(&self.player.state());
        let size = real_size(&layout, self.screen.scale);
        if let Some(edges) = self.edges(&layout, x, y) {
            self.press = Some(Press::Resize {
                edges,
                from: mouse,
                area: area_at((self.spot.x, self.spot.y), size),
            });
            return true;
        }
        let command = match layout.control_at(x, y) {
            Some(Control::Shuffle) => Command::ToggleShuffle,
            Some(Control::Previous) => Command::Previous,
            Some(Control::PlayPause) => Command::PlayPause,
            Some(Control::Next) => Command::Next,
            Some(Control::Repeat) => Command::CycleRepeat,
            Some(slider @ (Control::Seek | Control::Volume)) => {
                self.slide(&layout, slider, x);
                return true;
            }
            None => {
                self.press = Some(Press::Move {
                    from: mouse,
                    grab: (x / layout.size.width, y / layout.size.height),
                    moved: false,
                });
                return true;
            }
        };
        self.player.send(command);
        false
    }

    fn edges(&self, layout: &Layout, x: f32, y: f32) -> Option<Edges> {
        if self.settings.locked {
            return None;
        }
        Edges::at(layout.size, layout.scale, x, y)
    }

    fn slide(&mut self, layout: &Layout, slider: Control, x: f32) {
        let Some(value) = layout.slider_value(slider, x) else {
            return;
        };
        self.press = Some(Press::Slider(slider, value));
        // Volume follows the mouse. Seeking waits for the release, so the song doesn't stutter.
        if slider == Control::Volume {
            self.player.send(Command::SetVolume(value));
        }
    }

    /// Keeps the pop-up open while the mouse is on it.
    fn stay_longer(&mut self) {
        if let (Some(_), Some(seconds)) = (self.hide_at, self.settings.popup_seconds) {
            self.hide_at = Some(Instant::now() + Duration::from_secs(seconds.into()));
        }
    }

    /// Returns true if the overlay has to look at the mouse again soon.
    fn mouse_over(&mut self, mouse: (i32, i32)) -> bool {
        let came_in = self.over.is_none();
        let over = self.over.get_or_insert(Over {
            from: mouse,
            grow_at: None,
            waiting: true,
        });
        let moves = over.waiting && over.from != mouse;
        if moves {
            over.waiting = false;
            over.grow_at = Some(Instant::now() + HOVER);
        }
        (moves && self.settings.grow_on_hover) || (came_in && self.shrink_at.is_some())
    }

    fn mouse_moved(&mut self, lparam: LPARAM) {
        self.stay_longer();
        let mouse = self.on_screen(lparam);
        match self.press {
            None => {}
            Some(Press::Slider(slider, _)) => {
                let layout = self.layout(&self.player.state());
                self.slide(&layout, slider, self.in_layout(mouse).0);
            }
            Some(Press::Move { from, grab, moved }) => {
                let distance = (mouse.0 - from.0).abs().max((mouse.1 - from.1).abs());
                if !moved && distance as f32 <= CLICK_SLACK * self.screen.scale {
                    return;
                }
                self.press = Some(Press::Move {
                    from,
                    grab,
                    moved: true,
                });
                if !self.settings.locked {
                    self.move_to(mouse, grab);
                }
            }
            Some(Press::Resize { edges, from, area }) => {
                self.resize(edges, (mouse.0 - from.0, mouse.1 - from.1), area);
            }
        }
    }

    fn move_to(&mut self, mouse: (i32, i32), grab: (f32, f32)) {
        // Its size in real pixels depends on the screen it is on.
        self.screen = Screen::at(mouse.0, mouse.1);
        let layout = self.layout(&self.player.state());
        let size = real_size(&layout, self.screen.scale);
        let corner = (
            mouse.0 - (grab.0 * size.cx as f32).round() as i32,
            mouse.1 - (grab.1 * size.cy as f32).round() as i32,
        );
        self.settings.place =
            Place::from_corner(&self.screen, size, corner).snapped(&self.screen, size);
        let is_main = self.screen.name == Screen::main().name;
        self.settings.screen = (!is_main).then(|| self.screen.name.clone());
    }

    fn resize(&mut self, edges: Edges, moved: (i32, i32), area: RECT) {
        let scale = self.screen.scale;
        let length = |start: i32, end: i32, edge: i32, moved: i32| {
            (end - start + edge * moved).max(1) as f32 / scale
        };
        let size = Size {
            width: length(area.left, area.right, edges.x, moved.0),
            height: length(area.top, area.bottom, edges.y, moved.1),
        };
        let size = size.clamped(self.kind, self.settings.style);
        self.set_size(self.kind, size);
        // The opposite edge stays where it was.
        let real = real_size(&self.layout(&self.player.state()), scale);
        let corner = (
            if edges.x < 0 {
                area.right - real.cx
            } else {
                area.left
            },
            if edges.y < 0 {
                area.bottom - real.cy
            } else {
                area.top
            },
        );
        self.settings.place = Place::from_corner(&self.screen, real, corner);
    }

    /// Returns true when a drag ends.
    fn release(&mut self) -> bool {
        let Some(press) = self.press.take() else {
            return false;
        };
        match press {
            Press::Slider(Control::Seek, value) => self.player.send(Command::SeekTo(value)),
            Press::Slider(..) => {}
            Press::Move { moved: true, .. } => self.save_place(),
            Press::Move { grab, .. } => {
                let layout = self.layout(&self.player.state());
                let (x, y) = (grab.0 * layout.size.width, grab.1 * layout.size.height);
                if !layout.near_control(x, y) {
                    self.open_and_remember(match self.kind {
                        Kind::Popup => Kind::Controls,
                        Kind::Controls => Kind::Popup,
                    });
                }
            }
            Press::Resize { .. } => {
                self.save_size(self.kind);
                self.save_place();
            }
        }
        true
    }

    /// The pointer for the edge under the mouse.
    fn cursor(&self) -> PCWSTR {
        let mut mouse = POINT::default();
        let _ = unsafe { GetCursorPos(&mut mouse) };
        let (x, y) = self.in_layout((mouse.x, mouse.y));
        let layout = self.layout(&self.player.state());
        self.edges(&layout, x, y).map_or(IDC_ARROW, Edges::cursor)
    }

    fn with_panel<T>(
        &mut self,
        action: impl FnOnce(&mut Panel, &Painter, &Info) -> T,
    ) -> Option<T> {
        let state = self.player.state();
        let info = Info {
            settings: &self.settings,
            state: &state,
            taken: &self.taken,
            blurred: self.blurred,
            save_problem: self.save_problem.as_deref(),
        };
        Some(action(self.panel.as_mut()?, &self.view.painter, &info))
    }

    fn apply(&mut self, change: Change) {
        match change {
            Change::Style(style) => {
                let old = std::mem::replace(&mut self.settings.style, style);
                self.save(&[("style", settings::name_in(&STYLES, style))]);
                // Some styles have their own normal sizes.
                for kind in [Kind::Popup, Kind::Controls] {
                    let size = match kind {
                        Kind::Popup => self.settings.popup_size,
                        Kind::Controls => self.settings.controls_size,
                    };
                    let normal = SHAPES.iter().find(|(_, shape)| shape.size(old) == size);
                    if let Some((_, shape)) = normal
                        && shape.size(style) != size
                    {
                        self.set_size(kind, shape.size(style));
                        self.save_size(kind);
                    }
                }
            }
            Change::Size(kind, shape) => {
                self.set_size(kind, shape.size(self.settings.style));
                self.save_size(kind);
                // Show the one that changed, now and with the hotkey.
                self.open_and_remember(kind);
            }
            Change::Bar(bar) => {
                self.settings.bar = bar;
                self.save(&[("bar", settings::name_in(&BARS, bar))]);
            }
            Change::Seconds(step) => {
                let seconds = self.settings.popup_seconds.unwrap_or(0) as i32 + step;
                let seconds = seconds.clamp(0, 60) as u32;
                self.settings.popup_seconds = (seconds > 0).then_some(seconds);
                let text = match self.settings.popup_seconds {
                    Some(seconds) => seconds.to_string(),
                    None => "none".to_owned(),
                };
                self.save(&[("popup_seconds", text)]);
            }
            Change::GrowOnHover => {
                self.settings.grow_on_hover ^= true;
                let text = settings::name_in(&SWITCH, self.settings.grow_on_hover);
                self.save(&[("grow_on_hover", text)]);
            }
            Change::ShrinkOnLeave => {
                self.settings.shrink_on_leave ^= true;
                let text = settings::name_in(&SWITCH, self.settings.shrink_on_leave);
                self.save(&[("shrink_on_leave", text)]);
            }
            Change::Animations => {
                self.settings.animations ^= true;
                let text = settings::name_in(&SWITCH, self.settings.animations);
                self.save(&[("animations", text)]);
            }
            Change::Place(place) => {
                self.settings.place = place;
                self.save_place();
            }
            Change::Locked => {
                self.settings.locked ^= true;
                let text = settings::name_in(&SWITCH, self.settings.locked);
                self.save(&[("locked", text)]);
            }
            Change::Competitive => {
                self.settings.competitive ^= true;
                let text = settings::name_in(&SWITCH, self.settings.competitive);
                self.save(&[("competitive", text)]);
            }
            Change::Hotkey(index, hotkey) => {
                self.settings.hotkeys[index] = hotkey;
                let text = hotkey.map_or("none".to_owned(), |hotkey| hotkey.to_string());
                self.save(&[(ACTIONS[index].0, text)]);
                self.stop_capture();
            }
        }
    }

    fn open_and_remember(&mut self, kind: Kind) {
        self.settings.opens = kind;
        self.save(&[("opens", settings::name_in(&KINDS, kind))]);
        self.open(kind);
    }

    fn stop_capture(&mut self) {
        if let Some(panel) = &mut self.panel
            && panel.capturing()
        {
            panel.capture(None);
            self.register_hotkeys();
        }
    }
}

fn area_at((x, y): (i32, i32), size: SIZE) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + size.cx,
        bottom: y + size.cy,
    }
}

/// Draws the next frame, and sets the timer for the one after it.
fn update(window: HWND, changed: bool) {
    let Some(next) = with_app(|app| app.frame(changed)) else {
        return;
    };
    unsafe {
        if next.raise {
            // Also puts the overlay back on top, in case the game went over it.
            let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            if next.keep_order {
                flags |= SWP_NOZORDER;
            }
            let above = next.below.unwrap_or(HWND_TOPMOST);
            let _ = SetWindowPos(window, Some(above), 0, 0, 0, 0, flags);
        } else if !next.visible {
            let _ = ShowWindow(window, SW_HIDE);
        }
        if next.raise || !next.visible {
            update_glass(window, next.glass);
        }
        match next.timer {
            Some(time) => {
                SetTimer(Some(window), FRAME_TIMER, time, None);
            }
            None => {
                let _ = KillTimer(Some(window), FRAME_TIMER);
            }
        }
    }
}

fn update_glass(window: HWND, shape: Option<glass::Shape>) {
    GLASS.with_borrow_mut(|glass| {
        let Some(shape) = shape else {
            if let Some(glass) = glass {
                glass.hide();
            }
            return;
        };
        if glass.is_none() {
            *glass = Glass::new().ok();
        }
        let shown = glass
            .as_ref()
            .is_some_and(|glass| glass.show(window, &shape).is_ok());
        if !shown {
            // The next full frame draws Glass without blur.
            with_app(|app| app.blurred = false);
        }
    });
}

fn open_settings(window: HWND) {
    let Some((open, scale, icon, spot)) = with_app(|app| {
        app.open(app.settings.opens);
        let open = app.panel.as_ref().map(|panel| panel.window);
        (open, app.screen.scale, app.icon, app.spot)
    }) else {
        return;
    };
    update(window, true);
    if let Some(open) = open {
        return panel::show(open);
    }
    let near = POINT {
        x: spot.x,
        y: spot.y,
    };
    if let Ok(panel) = panel::open(near, scale, icon) {
        let window = panel.window;
        with_app(|app| app.panel = Some(panel));
        panel::show(window);
    }
}

fn panel_closed() {
    let window = with_app(|app| {
        app.stop_capture();
        app.panel = None;
        app.window
    });
    if let Some(window) = window {
        update(window, true);
    }
}

fn panel_activated(active: bool) {
    let window = with_app(|app| {
        if let Some(panel) = &mut app.panel {
            panel.active = active;
        }
        app.window
    });
    if let Some(window) = window {
        update(window, true);
    }
}

fn panel_pressed(press: PanelPress) {
    if press == PanelPress::PickPlace {
        let list = with_app(|app| app.with_panel(|panel, _, info| panel.place_list(info.settings)));
        if let Some((window, scale, selected)) = list.flatten()
            && let Some(place) = Panel::pick_place(window, scale, selected)
        {
            panel_pressed(PanelPress::Change(Change::Place(place)));
        }
        return;
    }
    let Some(window) = with_app(|app| {
        match press {
            PanelPress::Change(change) => app.apply(change),
            PanelPress::Capture(index) => {
                app.unregister_hotkeys();
                if let Some(panel) = &mut app.panel {
                    panel.capture(Some(index));
                }
            }
            PanelPress::StopCapture => app.stop_capture(),
            _ => {}
        }
        app.window
    }) else {
        return;
    };
    match press {
        PanelPress::Quit => quit(window, "the Quit button in the settings"),
        PanelPress::WindowsColors => unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                w!("ms-settings:colors"),
                None,
                None,
                SW_SHOWNORMAL,
            );
        },
        _ => update(window, true),
    }
}

fn open_menu(window: HWND) {
    let Some((shown, locked, competitive)) = with_app(|app| {
        app.menu_open = true;
        (
            app.stays_open(),
            app.settings.locked,
            app.settings.competitive,
        )
    }) else {
        return;
    };
    let choice = tray::menu(window, shown, locked, competitive);
    with_app(|app| app.menu_open = false);
    match choice {
        Some(Choice::Toggle) => {
            with_app(App::toggle);
            update(window, true);
        }
        Some(Choice::Lock) => {
            with_app(|app| app.apply(Change::Locked));
            redraw_panel();
        }
        Some(Choice::Competitive) => {
            with_app(|app| app.apply(Change::Competitive));
            update(window, true);
            redraw_panel();
        }
        Some(Choice::Settings) => open_settings(window),
        Some(Choice::Quit) => quit(window, "Quit in the menu"),
        None => {}
    }
}

fn is_mouse_visible() -> bool {
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags.0 & CURSOR_SHOWING.0 != 0
}

fn quit(window: HWND, why: &str) {
    log::closed(why);
    let _ = unsafe { DestroyWindow(window) };
}

/// Starts softly, moves quickly and slows down for a long time, like a spring that doesn't bounce.
/// From 0 to 1.
fn spring(time: f32) -> f32 {
    const STIFFNESS: f32 = 9.0;
    let at = |time: f32| 1.0 - (1.0 + STIFFNESS * time) * (-STIFFNESS * time).exp();
    at(time) / at(1.0)
}

fn redraw_panel() {
    let panel = with_app(|app| app.panel.as_ref().map(|panel| panel.window));
    if let Some(panel) = panel.flatten() {
        panel::redraw(panel);
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TIMER => {
            let drawn = with_app(|app| {
                app.animating && app.last_frame.elapsed() < Duration::from_millis(12)
            });
            if drawn == Some(true) {
                return LRESULT(0);
            }
        }
        WM_PLAYER_CHANGED => {
            with_app(App::player_changed);
            redraw_panel();
        }
        WM_HOTKEY => {
            with_app(|app| {
                if let Some((.., action)) = ACTIONS.get(wparam.0) {
                    app.run(*action);
                }
            });
        }
        // A click must not take focus from the game.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            if with_app(|app| app.mouse_down(lparam)) == Some(true) {
                // Keeps the drag going when the mouse leaves the overlay.
                unsafe { SetCapture(window) };
            }
        }
        WM_MOUSEMOVE => {
            let mut leave = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                ..Default::default()
            };
            let _ = unsafe { TrackMouseEvent(&mut leave) };
            let matters = with_app(|app| {
                app.mouse_moved(lparam);
                let mouse = app.on_screen(lparam);
                app.mouse_over(mouse) || app.press.is_some()
            });
            // Nothing looks different when the mouse only passes over it.
            if matters != Some(true) {
                return LRESULT(0);
            }
        }
        WM_MOUSELEAVE => {
            with_app(|app| {
                // The pop-up gets its full time from here.
                app.stay_longer();
                app.over = None;
                app.shrink_at = Some(Instant::now() + LEAVE);
            });
        }
        WM_LBUTTONUP => {
            if with_app(App::release) == Some(true) {
                let _ = unsafe { ReleaseCapture() };
                redraw_panel();
            }
        }
        // Another window took the mouse, so the drag is over.
        WM_CAPTURECHANGED => {
            with_app(|app| app.press = None);
        }
        WM_SETCURSOR if lparam.0 as u32 & 0xffff == HTCLIENT => {
            let Some(cursor) = with_app(|app| app.cursor()) else {
                return LRESULT(0);
            };
            unsafe { SetCursor(LoadCursorW(None, cursor).ok()) };
            return LRESULT(1);
        }
        WM_RBUTTONUP => {
            open_menu(window);
            return LRESULT(0);
        }
        WM_TRAY => {
            match lparam.0 as u32 {
                WM_LBUTTONUP => open_settings(window),
                WM_RBUTTONUP => open_menu(window),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_SHOW_OVERLAY => {
            with_app(|app| {
                if !app.stays_open() {
                    app.open(app.settings.opens);
                }
            });
        }
        // Another resolution or display scaling, or a screen was plugged in or out.
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with_app(|app| {
                app.screen = app
                    .settings
                    .screen
                    .as_deref()
                    .map_or_else(Screen::main, Screen::named);
            });
        }
        WM_SETTINGCHANGE => {
            let changed = with_app(|app| {
                let blurred = glass::is_available();
                std::mem::replace(&mut app.blurred, blurred) != blurred
            });
            if changed != Some(true) {
                return LRESULT(0);
            }
            redraw_panel();
        }
        WM_POWERBROADCAST => {
            if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC {
                log::write("The PC woke up");
                with_app(|app| app.player.send(Command::SessionsChanged));
            }
            return LRESULT(1);
        }
        WM_CLOSE => {
            quit(window, "Windows or another program asked for it");
            return LRESULT(0);
        }
        WM_ENDSESSION => {
            // Windows ends the program right after this.
            if wparam.0 != 0 {
                log::closed("Windows is shutting down or signing out");
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {
            if with_app(|app| app.taskbar_created == message) == Some(true) {
                if let Some(icon) = with_app(|app| app.icon) {
                    tray::add(window, icon);
                }
                return LRESULT(0);
            }
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
    }
    update(window, message != WM_TIMER);
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_from_0_to_1() {
        assert_eq!((spring(0.0), spring(1.0)), (0.0, 1.0));
        assert!((0..100).all(|at| spring(at as f32 / 100.0) < spring((at + 1) as f32 / 100.0)));
    }

    #[test]
    fn finds_edges_and_corners() {
        let size = Size {
            width: 200.0,
            height: 100.0,
        };
        let edges = |x, y| Edges::at(size, 1.0, x, y).map(|edges| (edges.x, edges.y));
        assert_eq!(edges(100.0, 50.0), None);
        assert_eq!(edges(2.0, 50.0), Some((-1, 0)));
        assert_eq!(edges(198.0, 90.0), Some((1, 1)));
        assert_eq!(edges(190.0, 90.0), Some((1, 1)));
        assert_eq!(edges(100.0, 1.0), Some((0, -1)));
        assert_eq!(edges(10.0, 1.0), Some((-1, -1)));
        assert_eq!(edges(10.0, 50.0), None);
    }
}
