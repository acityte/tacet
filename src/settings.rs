//! Hotkeys and looks, kept in `%APPDATA%\Tacet\settings.txt`.

use std::fmt;
use std::path::PathBuf;
use std::{env, fs, io};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT,
};

use crate::layout::{Kind, Shape, Size};
use crate::place::Place;
use crate::style::{STYLES, Style};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ToggleOverlay,
    PlayPause,
    Next,
    Previous,
    SeekForward,
    SeekBack,
    VolumeUp,
    VolumeDown,
    Shuffle,
    Repeat,
}

/// Name in the file, name in the settings window, and the action.
pub const ACTIONS: [(&str, &str, Action); 10] = [
    ("toggle_overlay", "Show or hide", Action::ToggleOverlay),
    ("play_pause", "Play or pause", Action::PlayPause),
    ("next", "Next song", Action::Next),
    ("previous", "Previous song", Action::Previous),
    ("volume_up", "Volume up", Action::VolumeUp),
    ("volume_down", "Volume down", Action::VolumeDown),
    ("seek_forward", "Forward 10 seconds", Action::SeekForward),
    ("seek_back", "Back 10 seconds", Action::SeekBack),
    ("shuffle", "Shuffle", Action::Shuffle),
    ("repeat", "Repeat", Action::Repeat),
];

/// How the song position is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bar {
    #[default]
    Wave,
    Flat,
    Knob,
    Blocks,
    Hidden,
}

pub const BARS: [(&str, Bar); 5] = [
    ("Wave", Bar::Wave),
    ("Flat", Bar::Flat),
    ("Knob", Bar::Knob),
    ("Blocks", Bar::Blocks),
    ("Hidden", Bar::Hidden),
];

pub const KINDS: [(&str, Kind); 2] = [("Pop-up", Kind::Popup), ("Controls", Kind::Controls)];

const DEFAULTS: &str = "\
# Tacet settings. Restart Tacet after you change this file.
#
# Combine Ctrl, Alt or Shift with a key, or write none to turn a hotkey off.
# Keys: A-Z, 0-9, F1-F11, F13-F24, Numpad0-Numpad9, Comma, Period, Minus, Plus,
#       Left, Right, Up, Down, Home, End, PageUp, PageDown, Insert, Delete, Space
# Avoid Ctrl+Alt: many keyboard layouts use it to type special characters.

toggle_overlay = Alt+P
play_pause = Alt+O
next = Alt+Period
previous = Alt+Comma
volume_up = Alt+Plus
volume_down = Alt+Minus
seek_forward = none
seek_back = none
shuffle = none
repeat = none
";

/// Each one is added to files from before it existed.
const LOOK_DEFAULTS: [(&str, &str); 13] = [
    (
        "style",
        "
# tint, glass, split, bare, receiver, terminal, record or pixel
style = tint
",
    ),
    (
        "bar",
        "
# Song position: wave, flat, knob, blocks or hidden
bar = wave
",
    ),
    (
        "popup_size",
        "
# Width and height. Easier to change by dragging the edges of the overlay.
popup_size = 270x66
",
    ),
    ("controls_size", "controls_size = 340x116\n"),
    (
        "opens",
        "
# The size that toggle_overlay shows: pop-up (small) or controls (big).
# Tacet remembers the last one here.
opens = controls
",
    ),
    (
        "position",
        "
# Across and down the screen, from 0 to 1. Easier to change by dragging the overlay.
position = 1, 0
",
    ),
    ("screen", "screen = main\n"),
    (
        "locked",
        "
# Whether dragging is turned off: on or off
locked = off
",
    ),
    (
        "grow_on_hover",
        "
# Whether the small size grows when the mouse is on it: on or off
grow_on_hover = off
",
    ),
    (
        "shrink_on_leave",
        "
# Whether the big size shrinks when the mouse leaves it: on or off
shrink_on_leave = off
",
    ),
    (
        "popup_seconds",
        "
# Seconds the overlay stays up after a new song or a hotkey, from 1 to 60.
# Write none to only show it with toggle_overlay.
popup_seconds = 4
",
    ),
    (
        "animations",
        "
# Moving wave and fades: on or off
animations = on
",
    ),
    (
        "competitive",
        "
# No motion and no live blur while a game fills the screen: on or off
competitive = off
",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: HOT_KEY_MODIFIERS,
    pub key: u32,
}

impl Hotkey {
    /// Refuses keys that would get in the way of other programs.
    pub fn new(modifiers: HOT_KEY_MODIFIERS, key: u32) -> Result<Self, &'static str> {
        const F4: u32 = 0x73;
        let is_function_key = matches!(key, 0x70..=0x87);
        if key_name(key).is_none() {
            return Err("that key can't be a hotkey");
        }
        if !is_function_key && !modifiers.contains(MOD_CONTROL) && !modifiers.contains(MOD_ALT) {
            return Err("needs Ctrl or Alt");
        }
        if key == F4 && modifiers == MOD_ALT {
            return Err("Alt+F4 closes windows");
        }
        Ok(Self { modifiers, key })
    }

    fn parse(text: &str) -> Result<Self, String> {
        let mut modifiers = HOT_KEY_MODIFIERS(0);
        let mut key = None;
        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" => modifiers |= MOD_CONTROL,
                "alt" => modifiers |= MOD_ALT,
                "shift" => modifiers |= MOD_SHIFT,
                _ if key.is_some() => return Err(format!("{text} has more than one key")),
                name => key = Some(key_code(name).ok_or(format!("unknown key in {text}"))?),
            }
        }
        let key = key.ok_or(format!("{text} has no key"))?;
        Self::new(modifiers, key).map_err(|reason| format!("{text}: {reason}"))
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        for (modifier, name) in [
            (MOD_CONTROL, "Ctrl"),
            (MOD_ALT, "Alt"),
            (MOD_SHIFT, "Shift"),
        ] {
            if self.modifiers.contains(modifier) {
                write!(formatter, "{name}+")?;
            }
        }
        formatter.write_str(&key_name(self.key).unwrap_or_default())
    }
}

#[derive(Debug)]
pub struct Settings {
    pub style: Style,
    pub bar: Bar,
    pub popup_size: Size,
    pub controls_size: Size,
    /// What the hotkey shows: the one that was open last.
    pub opens: Kind,
    /// Dragging doesn't move or resize the overlay.
    pub locked: bool,
    pub grow_on_hover: bool,
    /// `None` keeps the big size until the user changes it.
    pub shrink_on_leave: bool,
    /// No motion and no live blur while a game is in front.
    pub competitive: bool,
    pub place: Place,
    /// `None` is the main screen.
    pub screen: Option<String>,
    /// `None` turns the pop-up off.
    pub popup_seconds: Option<u32>,
    pub animations: bool,
    /// In the order of `ACTIONS`.
    pub hotkeys: [Option<Hotkey>; ACTIONS.len()],
    pub problems: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            style: Style::default(),
            bar: Bar::default(),
            popup_size: Shape::Compact.size(Style::default()),
            controls_size: Shape::Standard.size(Style::default()),
            opens: Kind::Controls,
            locked: false,
            grow_on_hover: false,
            shrink_on_leave: false,
            competitive: false,
            place: Place::default(),
            screen: None,
            popup_seconds: Some(4),
            animations: true,
            hotkeys: [None; ACTIONS.len()],
            problems: Vec::new(),
        }
    }
}

/// Reads the settings file, and creates it on the first run.
pub fn load() -> Settings {
    match read_or_create() {
        Ok(text) => parse(&text),
        Err(error) => {
            let mut settings = parse(DEFAULTS);
            settings
                .problems
                .push(format!("Could not open the settings file: {error}"));
            settings
        }
    }
}

/// Changes these values in the file, and leaves everything else in it as it is.
pub fn save(values: &[(&str, String)]) -> io::Result<()> {
    let mut text = read_or_create()?;
    for (name, value) in values {
        text = with_value(&text, name, value);
    }
    fs::write(folder()?.join("settings.txt"), text)
}

/// Where Tacet keeps its files.
pub fn folder() -> io::Result<PathBuf> {
    let folder = env::var_os("APPDATA").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(folder).join("Tacet"))
}

fn read_or_create() -> io::Result<String> {
    let folder = folder()?;
    let path = folder.join("settings.txt");
    match fs::read_to_string(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(&folder)?;
            let text = format!("{DEFAULTS}{}", missing_look(""));
            fs::write(&path, &text)?;
            Ok(text)
        }
        Ok(text) if !missing_look(&text).is_empty() => {
            let text = format!("{}\n{}", text.trim_end(), missing_look(&text));
            fs::write(&path, &text)?;
            Ok(text)
        }
        result => result,
    }
}

/// The name in a `name = value` line.
fn name_of(line: &str) -> Option<&str> {
    let (name, _) = line.split_once('=')?;
    Some(name.trim_start_matches('\u{feff}').trim())
}

/// The look settings that `text` doesn't have yet.
fn missing_look(text: &str) -> String {
    LOOK_DEFAULTS
        .iter()
        .filter(|(name, _)| !text.lines().any(|line| name_of(line) == Some(name)))
        .map(|(_, lines)| *lines)
        .collect()
}

fn with_value(text: &str, name: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let new = format!("{name} = {value}");
    // If a name is there twice, the last one counts.
    match lines.iter().rposition(|line| name_of(line) == Some(name)) {
        Some(index) => lines[index] = new,
        None => lines.push(new),
    }
    lines.join("\n") + "\n"
}

fn parse(text: &str) -> Settings {
    let mut settings = Settings::default();
    // Notepad can save a byte order mark at the start.
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let result = match line.split_once('=') {
            Some((name, value)) => settings.set(name.trim(), value.trim()),
            None => Err(format!("Not understood: {line}")),
        };
        if let Err(problem) = result {
            settings.problems.push(problem);
        }
    }
    settings
}

impl Settings {
    fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let is_none = value.eq_ignore_ascii_case("none");
        let unknown = |wanted: &str| format!("{name}: {value} is not {wanted}");
        match name {
            "style" => self.style = named(&STYLES, value).ok_or(unknown("a style"))?,
            "bar" => self.bar = named(&BARS, value).ok_or(unknown("a type of bar"))?,
            "popup_size" => self.popup_size = parse_size(value).ok_or(unknown("a size"))?,
            "controls_size" => self.controls_size = parse_size(value).ok_or(unknown("a size"))?,
            "position" => {
                let (x, y) = parse_pair(value, ',').ok_or(unknown("a position"))?;
                self.place = Place { x, y };
            }
            "screen" => {
                self.screen = (!value.eq_ignore_ascii_case("main")).then(|| value.to_owned());
            }
            "popup_seconds" if is_none => self.popup_seconds = None,
            "popup_seconds" => {
                let seconds = value
                    .parse()
                    .ok()
                    .filter(|seconds| (1..=60).contains(seconds));
                self.popup_seconds = Some(seconds.ok_or(unknown("from 1 to 60"))?);
            }
            "shrink_on_leave" => {
                self.shrink_on_leave = named(&SWITCH, value).ok_or(unknown("on or off"))?;
            }
            "grow_on_hover" => {
                self.grow_on_hover = named(&SWITCH, value).ok_or(unknown("on or off"))?;
            }
            "opens" => self.opens = named(&KINDS, value).ok_or(unknown("pop-up or controls"))?,
            "animations" => {
                self.animations = named(&SWITCH, value).ok_or(unknown("on or off"))?;
            }
            "locked" => self.locked = named(&SWITCH, value).ok_or(unknown("on or off"))?,
            "competitive" => {
                self.competitive = named(&SWITCH, value).ok_or(unknown("on or off"))?
            }
            _ => {
                let index = ACTIONS
                    .iter()
                    .position(|(known, ..)| *known == name)
                    .ok_or(format!("Unknown setting: {name}"))?;
                self.hotkeys[index] = if is_none {
                    None
                } else {
                    Some(Hotkey::parse(value).map_err(|reason| format!("{name}: {reason}"))?)
                };
            }
        }
        Ok(())
    }
}

pub const SWITCH: [(&str, bool); 2] = [("on", true), ("off", false)];

fn named<T: Copy>(list: &[(&str, T)], wanted: &str) -> Option<T> {
    list.iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
        .map(|(_, value)| *value)
}

/// The name of a choice, as it goes in the file.
pub fn name_in<T: PartialEq>(list: &[(&str, T)], wanted: T) -> String {
    list.iter()
        .find(|(_, value)| *value == wanted)
        .map(|(name, _)| name.to_ascii_lowercase())
        .unwrap_or_default()
}

fn parse_pair(text: &str, between: char) -> Option<(f32, f32)> {
    let (first, second) = text.split_once(between)?;
    let number = |text: &str| {
        let number: f32 = text.trim().parse().ok()?;
        number.is_finite().then_some(number)
    };
    Some((number(first)?, number(second)?))
}

fn parse_size(text: &str) -> Option<Size> {
    let (width, height) = parse_pair(text, 'x')?;
    (width > 0.0 && height > 0.0).then_some(Size { width, height })
}

/// Names of keys that aren't a letter, a digit, an F key or on the numpad.
const NAMED_KEYS: [(&str, u32); 15] = [
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Plus", 0xBB),
    ("Comma", 0xBC),
    ("Minus", 0xBD),
    ("Period", 0xBE),
];

/// Windows virtual-key code for a lowercase key name.
fn key_code(name: &str) -> Option<u32> {
    if let [byte @ (b'a'..=b'z' | b'0'..=b'9')] = name.as_bytes() {
        return Some(byte.to_ascii_uppercase().into());
    }
    if let Some(digit) = name.strip_prefix("numpad") {
        let digit: u32 = digit.parse().ok()?;
        return (digit <= 9).then_some(0x60 + digit);
    }
    if let Some(number) = name.strip_prefix('f') {
        let number: u32 = number.parse().ok()?;
        // Windows reserves F12 for debuggers.
        return (matches!(number, 1..=24) && number != 12).then_some(0x6F + number);
    }
    named(&NAMED_KEYS, name)
}

fn key_name(key: u32) -> Option<String> {
    Some(match key {
        0x30..=0x39 | 0x41..=0x5A => char::from(key as u8).to_string(),
        0x60..=0x69 => format!("Numpad{}", key - 0x60),
        0x70..=0x87 if key != 0x7B => format!("F{}", key - 0x6F),
        _ => {
            let (name, _) = NAMED_KEYS.iter().find(|(_, code)| *code == key)?;
            (*name).to_owned()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(action: Action) -> usize {
        ACTIONS
            .iter()
            .position(|(.., other)| *other == action)
            .unwrap()
    }

    #[test]
    fn defaults_are_valid_and_cover_every_action() {
        let settings = parse(DEFAULTS);
        assert!(settings.problems.is_empty(), "{:?}", settings.problems);
        assert_eq!(settings.hotkeys.iter().flatten().count(), 6);
        for (name, ..) in ACTIONS {
            assert!(DEFAULTS.contains(&format!("\n{name} = ")), "{name}");
        }
    }

    #[test]
    fn reads_the_look() {
        let defaults = Settings::default();
        let settings = parse(&missing_look(""));
        assert!(settings.problems.is_empty(), "{:?}", settings.problems);
        assert_eq!(settings.style, defaults.style);
        assert_eq!(settings.bar, defaults.bar);
        assert_eq!(settings.popup_size, defaults.popup_size);
        assert_eq!(settings.controls_size, defaults.controls_size);
        assert_eq!(settings.place, defaults.place);
        assert_eq!(settings.screen, defaults.screen);
        assert_eq!(settings.popup_seconds, defaults.popup_seconds);
        assert_eq!(settings.animations, defaults.animations);
        assert_eq!(settings.opens, defaults.opens);
        assert_eq!(settings.locked, defaults.locked);
        assert_eq!(settings.grow_on_hover, defaults.grow_on_hover);
        assert_eq!(settings.shrink_on_leave, defaults.shrink_on_leave);
        assert_eq!(settings.competitive, defaults.competitive);

        let settings = parse(
            "style = Pixel\nbar = Blocks\npopup_size = 300 x 80\nposition = 0.5, 0.25\n\
             screen = \\\\.\\DISPLAY2\npopup_seconds = none\nanimations = Off\nopens = pop-up\nlocked = on\ncompetitive = on\ngrow_on_hover = on\nshrink_on_leave = on",
        );
        assert!(settings.problems.is_empty(), "{:?}", settings.problems);
        assert_eq!(settings.style, Style::Pixel);
        assert_eq!(settings.bar, Bar::Blocks);
        assert_eq!(settings.popup_size.width, 300.0);
        assert_eq!(settings.place, Place { x: 0.5, y: 0.25 });
        assert_eq!(settings.screen.as_deref(), Some("\\\\.\\DISPLAY2"));
        assert_eq!(settings.popup_seconds, None);
        assert!(!settings.animations && settings.locked && settings.competitive);
        assert_eq!(settings.opens, Kind::Popup);
        assert!(settings.grow_on_hover && settings.shrink_on_leave);

        let bad = "style = x\nbar = x\npopup_size = 0x9\nposition = NaN, 0\npopup_seconds = 0\nanimations = x\nopens = x\nlocked = x\ncompetitive = x\ngrow_on_hover = x\nshrink_on_leave = x";
        assert_eq!(parse(bad).problems.len(), 11);
    }

    #[test]
    fn only_missing_look_settings_are_added() {
        assert_eq!(missing_look(DEFAULTS), missing_look(""));
        assert_eq!(missing_look(&missing_look("")), "");
        let added = missing_look("bar = flat\npopup_seconds = 9");
        assert!(added.contains("animations = on") && !added.contains("bar ="));
    }

    #[test]
    fn saving_keeps_the_rest_of_the_file() {
        let text = "\u{feff}# next = Alt+X\r\nnext = Alt+N\r\nodd line\r\nnext = Alt+M\r\n";
        let text = with_value(text, "next", "none");
        assert_eq!(
            text,
            "\u{feff}# next = Alt+X\nnext = Alt+N\nodd line\nnext = none\n"
        );
        assert_eq!(parse(&text).hotkeys[index(Action::Next)], None);
        assert!(with_value(&text, "bar", "flat").ends_with("next = none\nbar = flat\n"));
    }

    #[test]
    fn reads_and_writes_hotkeys() {
        let hotkey = Hotkey::parse("ctrl + Shift+F13").unwrap();
        assert_eq!(hotkey.modifiers, MOD_CONTROL | MOD_SHIFT);
        assert_eq!(hotkey.key, 0x7C);
        for text in ["Ctrl+Shift+F13", "Alt+Numpad9", "F5", "Alt+Plus", "Alt+Q"] {
            assert_eq!(Hotkey::parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn rejects_bad_hotkeys() {
        for text in [
            "P",
            "Shift+P",
            "Alt",
            "Alt+",
            "Alt+P+O",
            "Alt+F4",
            "Alt+F12",
            "Alt+F25",
            "Alt+Bogus",
        ] {
            assert!(Hotkey::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn one_bad_line_does_not_drop_the_others() {
        let settings = parse("\u{feff}next = Alt+N\nbogus = Alt+B\nprevious = B\nshuffle = none");
        assert!(settings.hotkeys[index(Action::Next)].is_some());
        assert_eq!(settings.hotkeys.iter().flatten().count(), 1);
        assert_eq!(settings.problems.len(), 2);
    }
}
