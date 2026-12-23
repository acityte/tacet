//! The icon next to the clock, and the menu that it and the overlay share.

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::PtInRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, IMAGE_ICON, LR_DEFAULTCOLOR,
    LoadImageW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PM_REMOVE, PeekMessageW,
    SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_VERTICAL, TPMPARAMS, TrackPopupMenu,
    TrackPopupMenuEx, WM_APP, WM_LBUTTONDOWN,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

/// Sent to the window for mouse clicks on the icon.
pub const WM_TRAY: u32 = WM_APP + 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Toggle,
    Lock,
    Competitive,
    Settings,
    Quit,
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

pub fn add(window: HWND, icon: HICON) {
    let mut data = NOTIFYICONDATAW {
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        ..data(window)
    };
    for (unit, letter) in data.szTip.iter_mut().zip("Tacet".encode_utf16()) {
        *unit = letter;
    }
    let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
}

pub fn remove(window: HWND) {
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data(window)) };
}

/// Opens the menu at the mouse and waits for a choice.
pub fn menu(window: HWND, shown: bool, locked: bool, competitive: bool) -> Option<Choice> {
    let choices = [
        Choice::Toggle,
        Choice::Lock,
        Choice::Competitive,
        Choice::Settings,
        Choice::Quit,
    ];
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            1,
            if shown { w!("Hide") } else { w!("Show") },
        );
        let lock = if locked {
            w!("Unlock position")
        } else {
            w!("Lock position")
        };
        let _ = AppendMenuW(menu, MF_STRING, 2, lock);
        let checked = if competitive { MF_CHECKED } else { MF_STRING };
        let _ = AppendMenuW(menu, checked, 3, w!("Competitive mode"));
        let _ = AppendMenuW(menu, MF_STRING, 4, w!("Settings"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, 5, w!("Quit Tacet"));
        let mut mouse = POINT::default();
        let _ = GetCursorPos(&mut mouse);
        // Without this, the menu stays open when the user clicks somewhere else.
        let _ = SetForegroundWindow(window);
        let picked = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            mouse.x,
            mouse.y,
            None,
            window,
            None,
        );
        let _ = DestroyMenu(menu);
        choices.get((picked.0 as usize).checked_sub(1)?).copied()
    }
}

/// Opens a list below `field` and waits for a choice. Returns its index.
pub fn list(window: HWND, names: &[&str], selected: Option<usize>, field: RECT) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (index, name) in names.iter().enumerate() {
            let mark = if selected == Some(index) {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, MF_STRING | mark, index + 1, &HSTRING::from(*name));
        }
        // If there is no room below, it goes above the field.
        let around = TPMPARAMS {
            cbSize: size_of::<TPMPARAMS>() as u32,
            rcExclude: field,
        };
        let picked = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_VERTICAL).0,
            field.left,
            field.bottom + 2,
            window,
            Some(&around),
        );
        let _ = DestroyMenu(menu);
        let picked = (picked.0 as usize).checked_sub(1);
        if picked.is_none() {
            // A click on the field closes the list. Without this it would open again.
            let mut mouse = POINT::default();
            let _ = GetCursorPos(&mut mouse);
            if PtInRect(&field, mouse).as_bool() {
                let mut click = MSG::default();
                let _ = PeekMessageW(
                    &mut click,
                    Some(window),
                    WM_LBUTTONDOWN,
                    WM_LBUTTONDOWN,
                    PM_REMOVE,
                );
            }
        }
        picked
    }
}

/// The icon of `tacet.exe`, see `build.rs`.
pub fn icon() -> Result<HICON> {
    unsafe {
        let program = GetModuleHandleW(None)?;
        // The build gives the icon the number 1.
        let icon = LoadImageW(
            Some(program.into()),
            PCWSTR(1 as _),
            IMAGE_ICON,
            32,
            32,
            LR_DEFAULTCOLOR,
        )?;
        Ok(HICON(icon.0))
    }
}
