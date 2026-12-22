//! The live blur behind a Glass overlay.
//!
//! Windows only blurs what is behind a window it draws itself. So this is a second,
//! empty window that stays right below the overlay.

use windows::System::DispatcherQueueController;
use windows::UI::Composition::Compositor;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionRoundedRectangleGeometry, SpriteVisual};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SW_HIDE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetWindowPos, ShowWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, Interface, Result, w};
use windows_numerics::Vector2;

/// With transparency effects turned off, Windows draws a black box instead of blur.
pub fn is_available() -> bool {
    let mut enabled = 0u32;
    let mut size = size_of::<u32>() as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut enabled).cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && enabled == 1
}

/// All in real pixels.
#[derive(Clone, Copy)]
pub struct Shape {
    pub area: RECT,
    pub radius: f32,
    /// From 0 to 1.
    pub opacity: f32,
}

pub struct Glass {
    window: HWND,
    visual: SpriteVisual,
    outline: CompositionRoundedRectangleGeometry,
    _target: DesktopWindowTarget,
    _queue: DispatcherQueueController,
}

impl Glass {
    pub fn new() -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = w!("TacetGlass");
            // Registering it again fails, and that is fine.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            });
            let window = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOREDIRECTIONBITMAP
                    // Together these let clicks through.
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                class,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?;
            Self::fill(window).inspect_err(|_| {
                let _ = DestroyWindow(window);
            })
        }
    }

    unsafe fn fill(window: HWND) -> Result<Self> {
        unsafe {
            let enabled = BOOL(1);
            DwmSetWindowAttribute(
                window,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const enabled).cast(),
                size_of::<BOOL>() as u32,
            )?;
            let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?;
            let compositor = Compositor::new()?;
            let target = compositor
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(window, false)?;
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
            let outline = compositor.CreateRoundedRectangleGeometry()?;
            visual.SetClip(&compositor.CreateGeometricClipWithGeometry(&outline)?)?;
            target.SetRoot(&visual)?;
            Ok(Self {
                window,
                visual,
                outline,
                _target: target,
                _queue: queue,
            })
        }
    }

    /// Puts the blur right below `overlay`.
    pub fn show(&self, overlay: HWND, shape: &Shape) -> Result<()> {
        let area = &shape.area;
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let size = Vector2::new(width as f32, height as f32);
        self.visual.SetSize(size)?;
        self.visual.SetOpacity(shape.opacity)?;
        self.outline.SetSize(size)?;
        self.outline
            .SetCornerRadius(Vector2::new(shape.radius, shape.radius))?;
        unsafe {
            SetWindowPos(
                self.window,
                Some(overlay),
                area.left,
                area.top,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
    }

    pub fn hide(&self) {
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
    }
}

impl Drop for Glass {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
