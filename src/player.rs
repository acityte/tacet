//! Controls Spotify from a worker thread, so a slow answer never freezes the overlay.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::Result;

use crate::cover::Cover;
use crate::volume;

/// Sent to the window when the state has changed.
pub const WM_PLAYER_CHANGED: u32 = WM_APP + 1;

/// Windows counts media time in units of 100 ns.
pub const SECOND: i64 = 10_000_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Refresh,
    SongChanged,
    SessionsChanged,
    PlayPause,
    Next,
    Previous,
    /// Position in the song, from 0 to 1.
    SeekTo(f32),
    /// Relative, in seconds.
    SeekBy(i64),
    SetVolume(f32),
    ChangeVolume(f32),
    ToggleShuffle,
    CycleRepeat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub connected: bool,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub volume: Option<f32>,
    pub cover: Option<Arc<Cover>>,
    pub duration: i64,
    position: i64,
    /// When Spotify reported `position`.
    measured_at: i64,
}

impl State {
    /// Spotify reports the position only now and then, so this fills the gaps.
    pub fn position(&self) -> i64 {
        self.position_at(now())
    }

    fn position_at(&self, now: i64) -> i64 {
        let elapsed = if self.playing {
            (now - self.measured_at).max(0)
        } else {
            0
        };
        (self.position + elapsed).clamp(0, self.duration.max(0))
    }
}

/// Current time as Windows counts it: 100 ns units since 1601.
fn now() -> i64 {
    const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
    let since_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    UNIX_EPOCH_TICKS + (since_unix.as_nanos() / 100) as i64
}

pub struct Player {
    commands: Sender<Command>,
    state: Arc<Mutex<State>>,
}

impl Player {
    pub fn start(window: HWND) -> Self {
        let (commands, receiver) = mpsc::channel();
        let state = Arc::new(Mutex::new(State::default()));
        let worker = Worker {
            window: window.0 as isize,
            commands: commands.clone(),
            state: Arc::clone(&state),
            session: None,
            cover: None,
        };
        thread::spawn(move || worker.run(receiver));
        Self { commands, state }
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }
}

struct Worker {
    window: isize,
    commands: Sender<Command>,
    state: Arc<Mutex<State>>,
    session: Option<Subscription>,
    cover: Option<Arc<Cover>>,
}

impl Worker {
    fn run(mut self, receiver: Receiver<Command>) {
        let Ok(manager) = connect() else { return };
        let commands = self.commands.clone();
        let _ = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = commands.send(Command::SessionsChanged);
            Ok(())
        }));

        self.find_session(&manager);
        self.publish();
        while let Ok(first) = receiver.recv() {
            // Dragging a slider or changing song sends bursts. Publish once per burst.
            let mut burst = vec![first];
            burst.extend(receiver.try_iter());
            for (index, command) in burst.iter().enumerate() {
                let replaced = matches!(command, Command::SetVolume(_))
                    && matches!(burst.get(index + 1), Some(Command::SetVolume(_)));
                if replaced {
                    continue;
                }
                match command {
                    Command::SessionsChanged => self.find_session(&manager),
                    // One new song sends this several times. The art is read once, below.
                    Command::SongChanged => {}
                    _ => {
                        let _ = self.execute(*command);
                    }
                }
            }
            if burst.contains(&Command::SongChanged) {
                self.load_cover();
            }
            self.publish();
        }
    }

    fn find_session(&mut self, manager: &SessionManager) {
        self.session = spotify_session(manager)
            .and_then(|session| Subscription::new(session, &self.commands).ok());
        self.load_cover();
    }

    fn load_cover(&mut self) {
        self.cover = self
            .session
            .as_ref()
            .and_then(|subscription| read_cover(&subscription.session).ok())
            .map(Arc::new);
    }

    fn execute(&self, command: Command) -> Result<()> {
        // Volume works through the mixer, with or without a media session.
        match command {
            Command::SetVolume(level) => return volume::set(level),
            Command::ChangeVolume(change) => {
                return volume::get().map_or(Ok(()), |level| volume::set(level + change));
            }
            _ => {}
        }
        let Some(Subscription { session, .. }) = &self.session else {
            return Ok(());
        };
        let state = self.state.lock().unwrap().clone();
        let accepted = match command {
            Command::PlayPause => session.TryTogglePlayPauseAsync()?,
            Command::Next => session.TrySkipNextAsync()?,
            Command::Previous => session.TrySkipPreviousAsync()?,
            Command::SeekTo(fraction) => {
                let target = (state.duration as f64 * f64::from(fraction)) as i64;
                session.TryChangePlaybackPositionAsync(target)?
            }
            Command::SeekBy(seconds) => {
                let target = (state.position() + seconds * SECOND).clamp(0, state.duration.max(0));
                session.TryChangePlaybackPositionAsync(target)?
            }
            Command::ToggleShuffle => session.TryChangeShuffleActiveAsync(!state.shuffle)?,
            Command::CycleRepeat => session.TryChangeAutoRepeatModeAsync(match state.repeat {
                Repeat::Off => MediaPlaybackAutoRepeatMode::List,
                Repeat::All => MediaPlaybackAutoRepeatMode::Track,
                Repeat::One => MediaPlaybackAutoRepeatMode::None,
            })?,
            _ => return Ok(()),
        };
        accepted.join().map(|_| ())
    }

    fn publish(&self) {
        let mut state = self
            .session
            .as_ref()
            .and_then(|subscription| read(&subscription.session).ok())
            .unwrap_or_default();
        state.volume = volume::get();
        state.cover = self.cover.clone();
        *self.state.lock().unwrap() = state;
        let window = HWND(self.window as *mut _);
        let _ = unsafe { PostMessageW(Some(window), WM_PLAYER_CHANGED, WPARAM(0), LPARAM(0)) };
    }
}

fn connect() -> Result<SessionManager> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    SessionManager::RequestAsync()?.join()
}

fn spotify_session(manager: &SessionManager) -> Option<Session> {
    manager.GetSessions().ok()?.into_iter().find(|session| {
        session
            .SourceAppUserModelId()
            .is_ok_and(|id| id.to_string_lossy().contains("Spotify"))
    })
}

fn read(session: &Session) -> Result<State> {
    let playback = session.GetPlaybackInfo()?;
    let timeline = session.GetTimelineProperties()?;
    let song = session.TryGetMediaPropertiesAsync()?.join()?;
    // Shuffle and repeat are optional in Windows. A missing value counts as off.
    let repeat = playback.AutoRepeatMode().and_then(|mode| mode.Value());
    Ok(State {
        connected: true,
        title: song.Title()?.to_string_lossy(),
        artist: song.Artist()?.to_string_lossy(),
        playing: playback.PlaybackStatus()? == PlaybackStatus::Playing,
        shuffle: playback
            .IsShuffleActive()
            .and_then(|shuffle| shuffle.Value())
            .unwrap_or(false),
        repeat: match repeat {
            Ok(MediaPlaybackAutoRepeatMode::List) => Repeat::All,
            Ok(MediaPlaybackAutoRepeatMode::Track) => Repeat::One,
            _ => Repeat::Off,
        },
        volume: None,
        cover: None,
        duration: timeline.EndTime()?.duration,
        position: timeline.Position()?.duration,
        measured_at: timeline.LastUpdatedTime()?.universal_time,
    })
}

fn read_cover(session: &Session) -> Result<Cover> {
    let song = session.TryGetMediaPropertiesAsync()?.join()?;
    Cover::decode(&song.Thumbnail()?.OpenReadAsync()?.join()?)
}

/// A Spotify session that asks for a refresh when something changes.
struct Subscription {
    session: Session,
    playback: i64,
    song: i64,
    timeline: i64,
}

impl Subscription {
    fn new(session: Session, commands: &Sender<Command>) -> Result<Self> {
        let notify = |command: Command| {
            let commands = commands.clone();
            move || {
                let _ = commands.send(command);
                Ok(())
            }
        };
        let (on_playback, on_song, on_timeline) = (
            notify(Command::Refresh),
            notify(Command::SongChanged),
            notify(Command::Refresh),
        );
        Ok(Self {
            playback: session
                .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| on_playback()))?,
            song: session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| on_song()))?,
            timeline: session
                .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| on_timeline()))?,
            session,
        })
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.playback);
        let _ = self.session.RemoveMediaPropertiesChanged(self.song);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.timeline);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_moves_only_while_playing_and_stops_at_the_end() {
        let mut state = State {
            position: 10 * SECOND,
            duration: 60 * SECOND,
            ..State::default()
        };
        assert_eq!(state.position_at(5 * SECOND), 10 * SECOND);
        state.playing = true;
        assert_eq!(state.position_at(5 * SECOND), 15 * SECOND);
        assert_eq!(state.position_at(500 * SECOND), 60 * SECOND);
    }
}
