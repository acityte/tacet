//! Controls Spotify from a worker thread, so a slow answer never freezes the overlay.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Foundation::{AsyncOperationCompletedHandler, IAsyncOperation, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Win32::Foundation::{ERROR_TIMEOUT, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{Error, Result, RuntimeType};

use crate::cover::Cover;
use crate::{log, volume};

/// Sent to the window when the state has changed.
pub const WM_PLAYER_CHANGED: u32 = WM_APP + 1;

/// Windows counts media time in units of 100 ns.
pub const SECOND: i64 = 10_000_000;

/// How long Spotify gets to answer. A frozen Spotify never does.
const PATIENCE: Duration = Duration::from_secs(2);
/// How long to wait before trying again when something doesn't answer.
const RETRY: Duration = Duration::from_secs(5);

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
            manager: None,
            session: None,
            cover: None,
            old_cover: false,
            frozen: false,
            unreachable: false,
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
    /// `None` until Windows' media controls answer.
    manager: Option<SessionManager>,
    session: Option<Subscription>,
    cover: Option<Arc<Cover>>,
    /// Spotify was too slow to give the new cover.
    old_cover: bool,
    /// Spotify is running but doesn't answer.
    frozen: bool,
    /// Windows' media controls didn't answer, and the log says so.
    unreachable: bool,
}

impl Worker {
    fn run(mut self, receiver: Receiver<Command>) {
        // Without this nothing below works, and trying again would not help.
        if let Err(error) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() } {
            return log::write(&format!("Can't control Spotify: {error}"));
        }
        self.find_session();
        self.publish();
        loop {
            let first = if self.manager.is_none() || self.frozen {
                match receiver.recv_timeout(RETRY) {
                    Err(RecvTimeoutError::Timeout) => Command::Refresh,
                    Err(RecvTimeoutError::Disconnected) => return,
                    Ok(command) => command,
                }
            } else {
                let Ok(command) = receiver.recv() else { return };
                command
            };
            // Dragging a slider or changing song sends bursts. Publish once per burst.
            let mut burst = vec![first];
            burst.extend(receiver.try_iter());
            if self.session.is_none() || burst.contains(&Command::SessionsChanged) {
                self.find_session();
            } else if burst.contains(&Command::SongChanged) {
                // One new song sends this several times. The art is read once.
                self.load_cover();
            }
            let mut answers = true;
            for (index, command) in burst.iter().enumerate() {
                let is_volume = matches!(command, Command::SetVolume(_) | Command::ChangeVolume(_));
                let replaced = matches!(command, Command::SetVolume(_))
                    && matches!(burst.get(index + 1), Some(Command::SetVolume(_)));
                // Don't wait again for each key press while Spotify is frozen.
                if replaced || !(answers || is_volume) {
                    continue;
                }
                if let Err(error) = self.execute(*command) {
                    answers = !is_timeout(&error);
                }
            }
            self.publish();
        }
    }

    /// Also connects to Windows' media controls, the first time and when they were restarted.
    fn find_session(&mut self) {
        self.session = None;
        let found = self.connect().and_then(|manager| spotify_session(&manager));
        match found {
            Ok(session) => {
                if std::mem::take(&mut self.unreachable) {
                    log::write("Windows' media controls answer again");
                }
                self.session =
                    session.and_then(|session| Subscription::new(session, &self.commands).ok());
            }
            Err(error) => {
                self.manager = None;
                if !std::mem::replace(&mut self.unreachable, true) {
                    log::write(&format!("Windows' media controls don't answer: {error}"));
                }
            }
        }
        self.load_cover();
    }

    fn connect(&mut self) -> Result<SessionManager> {
        if let Some(manager) = &self.manager {
            return Ok(manager.clone());
        }
        let manager = wait(SessionManager::RequestAsync()?)?;
        let commands = self.commands.clone();
        manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = commands.send(Command::SessionsChanged);
            Ok(())
        }))?;
        self.manager = Some(manager.clone());
        Ok(manager)
    }

    fn load_cover(&mut self) {
        let cover = self
            .session
            .as_ref()
            .map(|subscription| read_cover(&subscription.session));
        self.old_cover = matches!(&cover, Some(Err(error)) if is_timeout(error));
        if !self.old_cover {
            self.cover = cover.and_then(Result::ok).map(Arc::new);
        }
    }

    fn execute(&self, command: Command) -> Result<()> {
        // Volume works through the mixer, with or without a media session.
        match command {
            Command::SetVolume(level) => return volume::set(level),
            Command::ChangeVolume(change) => return volume::change(change),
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
        wait(accepted).map(|_| ())
    }

    fn publish(&mut self) {
        let read = self
            .session
            .as_ref()
            .map(|subscription| read(&subscription.session));
        let frozen = matches!(&read, Some(Err(error)) if is_timeout(error));
        if std::mem::replace(&mut self.frozen, frozen) != frozen {
            log::write(if frozen {
                "Spotify doesn't answer"
            } else {
                "Spotify answers again"
            });
        }
        let mut state = match read {
            Some(Ok(state)) => state,
            // Keep showing the song while Spotify is frozen.
            Some(Err(_)) if frozen => self.state.lock().unwrap().clone(),
            Some(Err(_)) => {
                // This session is gone. The next command looks for a new one.
                self.session = None;
                State::default()
            }
            None => State::default(),
        };
        if self.old_cover && !frozen {
            self.load_cover();
        }
        state.volume = volume::get();
        state.cover = self.cover.clone();
        *self.state.lock().unwrap() = state;
        let window = HWND(self.window as *mut _);
        let _ = unsafe { PostMessageW(Some(window), WM_PLAYER_CHANGED, WPARAM(0), LPARAM(0)) };
    }
}

/// Like `join`, but gives up after a while.
fn wait<T: RuntimeType + 'static>(operation: IAsyncOperation<T>) -> Result<T> {
    let (sender, receiver) = mpsc::channel();
    // `when` would read the result too, and some results can only be read once.
    operation.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
        let _ = sender.send(());
        Ok(())
    }))?;
    if receiver.recv_timeout(PATIENCE).is_err() {
        let _ = operation.Cancel();
        return Err(Error::from_hresult(ERROR_TIMEOUT.to_hresult()));
    }
    // It has finished, so this doesn't wait.
    operation.join()
}

fn is_timeout(error: &Error) -> bool {
    error.code() == ERROR_TIMEOUT.to_hresult()
}

fn spotify_session(manager: &SessionManager) -> Result<Option<Session>> {
    Ok(manager.GetSessions()?.into_iter().find(|session| {
        session
            .SourceAppUserModelId()
            .is_ok_and(|id| id.to_string_lossy().contains("Spotify"))
    }))
}

fn read(session: &Session) -> Result<State> {
    let playback = session.GetPlaybackInfo()?;
    let timeline = session.GetTimelineProperties()?;
    let song = wait(session.TryGetMediaPropertiesAsync()?)?;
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
    let song = wait(session.TryGetMediaPropertiesAsync()?)?;
    Cover::decode(&wait(song.Thumbnail()?.OpenReadAsync()?)?)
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
