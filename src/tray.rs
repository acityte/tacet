//! The icon next to the clock, and the menu that it and the overlay share.

use windows::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::PtInRect;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIcon, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PM_REMOVE, PeekMessageW, SetForegroundWindow,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_VERTICAL, TPMPARAMS, TrackPopupMenu, TrackPopupMenuEx,
    WM_APP, WM_LBUTTONDOWN,
};
use windows::core::{HSTRING, Result, w};

use crate::layout::rect;
use crate::motion::{Piece, Wave, WaveLook};
use crate::paint::{Canvas, Painter};
use crate::style::{hex, white};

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

/// A white wave on a dark square.
pub fn icon(painter: &Painter, side: i32) -> Result<HICON> {
    let scale = side as f32 / 32.0;
    let mut canvas = Canvas::new(painter, SIZE { cx: side, cy: side }, scale)?;
    canvas.draw(&white(0.0), || {
        canvas.fill(&rect(0.0, 0.0, 32.0, 32.0), 7.0, &hex(0x17181b));
        Ok(())
    })?;
    let wave = Wave {
        look: WaveLook::Line,
        phase: 0.0,
        swell: 1.0,
        scale: scale * 1.6,
    };
    // Leave room at the sides.
    let edge = (4.0 * scale).round() as usize;
    let side = side as usize;
    let width = side - 2 * edge;
    let mut middle: Vec<_> = (0..side)
        .flat_map(|row| row * side + edge..row * side + edge + width)
        .map(|at| canvas.surface.pixels()[at])
        .collect();
    let mut piece = Piece {
        pixels: &mut middle,
        width,
    };
    wave.draw(&mut piece, 1.0, &white(1.0), &white(1.0));
    let pixels = canvas.surface.pixels();
    for (row, new) in middle.chunks_exact(width).enumerate() {
        pixels[row * side + edge..][..width].copy_from_slice(new);
    }
    let mask = vec![0u8; side * side.div_ceil(8) * 2];
    unsafe {
        CreateIcon(
            None,
            side as i32,
            side as i32,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr().cast(),
        )
    }
}
