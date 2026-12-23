//! Spotify's own volume in the Windows mixer. Other programs are not affected.

use std::ptr;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{Interface, PWSTR, Result};

/// `None` when Spotify has no audio session, for example before it first plays.
/// Muted in the mixer counts as 0.
pub fn get() -> Option<f32> {
    let (level, muted) = read(spotify_sessions().ok()?.first()?).ok()?;
    Some(if muted { 0.0 } else { level })
}

/// Also turns the sound on again if it was muted.
pub fn set(level: f32) -> Result<()> {
    for session in spotify_sessions()? {
        unsafe {
            session.SetMasterVolume(level.clamp(0.0, 1.0), ptr::null())?;
            session.SetMute(false, ptr::null())?;
        }
    }
    Ok(())
}

pub fn change(by: f32) -> Result<()> {
    let sessions = spotify_sessions()?;
    let Some(session) = sessions.first() else {
        return Ok(());
    };
    let (level, muted) = read(session)?;
    if muted && by < 0.0 {
        return Ok(());
    }
    set(level + by)
}

/// The level, and whether it is muted.
fn read(session: &ISimpleAudioVolume) -> Result<(f32, bool)> {
    unsafe { Ok((session.GetMasterVolume()?, session.GetMute()?.as_bool())) }
}

/// Spotify can play on any output device, so this checks all of them.
fn spotify_sessions() -> Result<Vec<ISimpleAudioVolume>> {
    let mut found = Vec::new();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for index in 0..devices.GetCount()? {
            // A headset can be unplugged at any moment. That must not hide the other devices.
            let _ = devices
                .Item(index)
                .and_then(|device| add_spotify_sessions(&device, &mut found));
        }
    }
    Ok(found)
}

fn add_spotify_sessions(device: &IMMDevice, found: &mut Vec<ISimpleAudioVolume>) -> Result<()> {
    unsafe {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for index in 0..sessions.GetCount()? {
            let control: IAudioSessionControl2 = sessions.GetSession(index)?.cast()?;
            if control.GetProcessId().is_ok_and(is_spotify) {
                found.push(control.cast()?);
            }
        }
    }
    Ok(())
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
