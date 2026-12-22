// Release builds run without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod player;
mod settings;
mod view;
mod volume;

use std::cell::RefCell;

use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_NOREPEAT, RegisterHotKey, ReleaseCapture, SetCapture,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, IDC_ARROW,
    IsWindowVisible, LoadCursorW, MA_NOACTIVATE, MB_ICONWARNING, MSG, MessageBoxW, PostQuitMessage,
    RegisterClassW, SPI_GETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetTimer, ShowWindow, SystemParametersInfoW,
    WM_CAPTURECHANGED, WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, Result, w};

use player::{Command, Player, WM_PLAYER_CHANGED};
use settings::Action;
use view::{Control, View};

/// Gap to the screen edges, in pixels at 100% display scaling.
const MARGIN: f32 = 16.0;
const VOLUME_STEP: f32 = 0.05;
/// Seconds.
const SEEK_STEP: i64 = 10;
const CLOCK_TIMER: usize = 1;

struct App {
    player: Player,
    view: View,
    scale: f32,
    /// Indexed by hotkey id.
    actions: Vec<Action>,
    /// The slider under the mouse button, and its value.
    dragging: Option<(Control, f32)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Does nothing before the app has started.
/// Don't call window functions inside: they can call back here and panic.
fn with_app<T>(action: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with_borrow_mut(|app| app.as_mut().map(action))
}

fn main() -> Result<()> {
    unsafe {
        // Windows frees this when the program ends. A second copy sees it and stops.
        let _mutex = CreateMutexW(None, false, w!("TacetSingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;

        let dpi = GetDpiForSystem() as f32;
        let window = create_window(dpi / 96.0)?;
        let mut settings = settings::load();
        let mut actions = Vec::new();
        for (action, name, hotkey) in &settings.hotkeys {
            let id = actions.len() as i32;
            let modifiers = hotkey.modifiers | MOD_NOREPEAT;
            if RegisterHotKey(Some(window), id, modifiers, hotkey.key).is_err() {
                settings.problems.push(format!("{name} is already in use"));
            }
            actions.push(*action);
        }
        APP.set(Some(App {
            player: Player::start(window),
            view: View::new(window, dpi)?,
            scale: dpi / 96.0,
            actions,
            dragging: None,
        }));

        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        // Moves the progress bar.
        SetTimer(Some(window), CLOCK_TIMER, 500, None);

        if !settings.problems.is_empty() {
            let text = format!(
                "Some hotkeys won't work:\n\n{}\n\nTo change them, edit %APPDATA%\\Tacet\\settings.txt and restart Tacet.",
                settings.problems.join("\n")
            );
            MessageBoxW(None, &HSTRING::from(text), w!("Tacet"), MB_ICONWARNING);
        }

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
        // Free the drawing objects now. Doing it while the thread shuts down can hang.
        drop(APP.take());
    }
    Ok(())
}

unsafe fn create_window(scale: f32) -> Result<HWND> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("TacetOverlay");
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&window_class) == 0 {
            return Err(windows::core::Error::from_thread());
        }

        // Top-right corner of the primary monitor, clear of the taskbar.
        let mut work_area = RECT::default();
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut work_area).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
        let pixels = |value: f32| (value * scale).round() as i32;

        // NOACTIVATE keeps focus in the game. TOOLWINDOW hides it from the taskbar and Alt+Tab.
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class,
            w!("Tacet"),
            WS_POPUP,
            work_area.right - pixels(view::WIDTH + MARGIN),
            work_area.top + pixels(MARGIN),
            pixels(view::WIDTH),
            pixels(view::HEIGHT),
            None,
            None,
            Some(instance),
            None,
        )?;

        // Rounded corners exist on Windows 11 only, so a failure is fine.
        let corners = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corners).cast(),
            size_of_val(&corners) as u32,
        );
        Ok(window)
    }
}

fn run_action(window: HWND, action: Action) {
    let command = match action {
        Action::ToggleOverlay => {
            toggle_overlay(window);
            return;
        }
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
    with_app(|app| app.player.send(command));
}

fn toggle_overlay(window: HWND) {
    unsafe {
        if IsWindowVisible(window).as_bool() {
            let _ = ShowWindow(window, SW_HIDE);
        } else {
            // Volume changes in the Windows mixer don't notify us, so read it again.
            with_app(|app| app.player.send(Command::Refresh));
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
    }
}

fn press(window: HWND, lparam: LPARAM) {
    let started_drag = with_app(|app| {
        let (x, y) = app.mouse(lparam);
        let command = match view::control_at(x, y) {
            None => return false,
            Some(Control::Shuffle) => Command::ToggleShuffle,
            Some(Control::Previous) => Command::Previous,
            Some(Control::PlayPause) => Command::PlayPause,
            Some(Control::Next) => Command::Next,
            Some(Control::Repeat) => Command::CycleRepeat,
            Some(slider @ (Control::Seek | Control::Volume)) => {
                app.drag(slider, x);
                return true;
            }
        };
        app.player.send(command);
        false
    });
    if started_drag == Some(true) {
        // Keeps the drag going when the mouse leaves the overlay.
        unsafe { SetCapture(window) };
        redraw(window);
    }
}

impl App {
    /// Mouse position in the units `view` uses.
    fn mouse(&self, lparam: LPARAM) -> (f32, f32) {
        let x = lparam.0 as i16;
        let y = (lparam.0 >> 16) as i16;
        (f32::from(x) / self.scale, f32::from(y) / self.scale)
    }

    fn drag(&mut self, slider: Control, x: f32) {
        let Some(value) = view::slider_value(slider, x) else {
            return;
        };
        self.dragging = Some((slider, value));
        // Volume follows the mouse. Seeking waits for the release, so the song doesn't stutter.
        if slider == Control::Volume {
            self.player.send(Command::SetVolume(value));
        }
    }
}

fn redraw(window: HWND) {
    let _ = unsafe { InvalidateRect(Some(window), None, false) };
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => {
            with_app(|app| {
                let state = app.player.state();
                let _ = app.view.draw(&state, app.dragging);
            });
            let _ = unsafe { ValidateRect(Some(window), None) };
        }
        // Drawing covers the whole window, so erasing first would only flicker.
        WM_ERASEBKGND => return LRESULT(1),
        WM_PLAYER_CHANGED => redraw(window),
        WM_TIMER => {
            let visible = unsafe { IsWindowVisible(window).as_bool() };
            if visible && with_app(|app| app.player.state().playing) == Some(true) {
                redraw(window);
            }
        }
        // A click must not take focus from the game.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => press(window, lparam),
        WM_MOUSEMOVE => {
            let dragging = with_app(|app| {
                if let Some((slider, _)) = app.dragging {
                    let (x, _) = app.mouse(lparam);
                    app.drag(slider, x);
                }
                app.dragging.is_some()
            });
            if dragging == Some(true) {
                redraw(window);
            }
        }
        WM_LBUTTONUP => {
            let released = with_app(|app| {
                let dragged = app.dragging.take();
                if let Some((Control::Seek, value)) = dragged {
                    app.player.send(Command::SeekTo(value));
                }
                dragged.is_some()
            });
            if released == Some(true) {
                let _ = unsafe { ReleaseCapture() };
            }
        }
        // Another window took the mouse, so the drag is over.
        WM_CAPTURECHANGED => {
            with_app(|app| app.dragging = None);
            redraw(window);
        }
        WM_HOTKEY => {
            let action = with_app(|app| app.actions.get(wparam.0).copied()).flatten();
            if let Some(action) = action {
                run_action(window, action);
            }
        }
        // Temporary way to quit until there is a tray icon or a close button.
        WM_RBUTTONUP => {
            let _ = unsafe { DestroyWindow(window) };
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}
