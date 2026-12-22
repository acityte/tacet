// Release builds run without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_NOREPEAT, RegisterHotKey, VK_P};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, IDC_ARROW,
    IsWindowVisible, LoadCursorW, MA_NOACTIVATE, MSG, PostQuitMessage, RegisterClassW,
    SPI_GETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ShowWindow,
    SystemParametersInfoW, WM_DESTROY, WM_HOTKEY, WM_MOUSEACTIVATE, WM_RBUTTONUP, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Result, w};

// Sizes in pixels at 100% display scaling.
const WIDTH: i32 = 320;
const HEIGHT: i32 = 88;
const MARGIN: i32 = 16;

// COLORREF is 0x00BBGGRR.
const BACKGROUND: COLORREF = COLORREF(0x0018_1614);

const HOTKEY_TOGGLE: i32 = 1;

fn main() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;

        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("TacetOverlay");
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: CreateSolidBrush(BACKGROUND),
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
        let dpi = GetDpiForSystem() as i32;
        let scale = |value: i32| value * dpi / 96;

        // NOACTIVATE keeps focus in the game. TOOLWINDOW hides it from the taskbar and Alt+Tab.
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class,
            w!("Tacet"),
            WS_POPUP,
            work_area.right - scale(WIDTH + MARGIN),
            work_area.top + scale(MARGIN),
            scale(WIDTH),
            scale(HEIGHT),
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

        // Alt+P shows or hides the overlay. Fixed until hotkeys are rebindable.
        RegisterHotKey(
            Some(window),
            HOTKEY_TOGGLE,
            MOD_ALT | MOD_NOREPEAT,
            VK_P.0.into(),
        )?;

        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // A click must not take focus from the game.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_HOTKEY if wparam.0 == HOTKEY_TOGGLE as usize => {
            unsafe {
                let command = if IsWindowVisible(window).as_bool() {
                    SW_HIDE
                } else {
                    SW_SHOWNOACTIVATE
                };
                let _ = ShowWindow(window, command);
            }
            LRESULT(0)
        }
        // Temporary way to quit until there is a tray icon or a close button.
        WM_RBUTTONUP => {
            let _ = unsafe { DestroyWindow(window) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
