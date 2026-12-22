//! Spotify's own volume in the Windows mixer. Other programs are not affected.

use std::ptr;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{Interface, PWSTR, Result};

/// `None` when Spotify has no audio session, for example before it first plays.
pub fn get() -> Option<f32> {
    let sessions = spotify_sessions().ok()?;
    unsafe { sessions.first()?.GetMasterVolume().ok() }
}

pub fn set(level: f32) -> Result<()> {
    for session in spotify_sessions()? {
        unsafe { session.SetMasterVolume(level.clamp(0.0, 1.0), ptr::null())? };
    }
    Ok(())
}

/// Spotify can play on any output device, so this checks all of them.
fn spotify_sessions() -> Result<Vec<ISimpleAudioVolume>> {
    let mut found = Vec::new();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for device in 0..devices.GetCount()? {
            let Ok(manager) = devices
                .Item(device)?
                .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
            else {
                continue;
            };
            let sessions = manager.GetSessionEnumerator()?;
            for index in 0..sessions.GetCount()? {
                let control: IAudioSessionControl2 = sessions.GetSession(index)?.cast()?;
                if control.GetProcessId().is_ok_and(is_spotify) {
                    found.push(control.cast()?);
                }
            }
        }
    }
    Ok(found)
}

fn is_spotify(process_id: u32) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) else {
            return false;
        };
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        result.is_ok()
            && String::from_utf16_lossy(&path[..length as usize])
                .to_ascii_lowercase()
                .ends_with("\\spotify.exe")
    }
}
