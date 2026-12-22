//! The icon next to the clock, and the menu that it and the overlay share.

use windows::Win32::Foundation::{HWND, POINT, SIZE};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIcon, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, MF_SEPARATOR,
    MF_STRING, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP,
};
use windows::core::{Result, w};

use crate::layout::rect;
use crate::motion::{Piece, Wave, WaveLook};
use crate::paint::{Canvas, Painter};
use crate::style::{hex, white};

/// Sent to the window for mouse clicks on the icon.
pub const WM_TRAY: u32 = WM_APP + 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Controls,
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
pub fn menu(window: HWND) -> Option<Choice> {
    let choices = [Choice::Controls, Choice::Settings, Choice::Quit];
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("Show or hide controls"));
        let _ = AppendMenuW(menu, MF_STRING, 2, w!("Settings"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, 3, w!("Quit Tacet"));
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
