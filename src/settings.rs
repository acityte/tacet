//! Hotkeys, read from `%APPDATA%\Tacet\settings.txt`.

use std::path::PathBuf;
use std::{env, fs, io};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT,
};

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

const ACTIONS: [(&str, Action); 10] = [
    ("toggle_overlay", Action::ToggleOverlay),
    ("play_pause", Action::PlayPause),
    ("next", Action::Next),
    ("previous", Action::Previous),
    ("seek_forward", Action::SeekForward),
    ("seek_back", Action::SeekBack),
    ("volume_up", Action::VolumeUp),
    ("volume_down", Action::VolumeDown),
    ("shuffle", Action::Shuffle),
    ("repeat", Action::Repeat),
];

const DEFAULTS: &str = "\
# Tacet hotkeys. Restart Tacet after you change this file.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: HOT_KEY_MODIFIERS,
    pub key: u32,
}

#[derive(Debug, Default)]
pub struct Settings {
    pub hotkeys: Vec<(Action, String, Hotkey)>,
    pub problems: Vec<String>,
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

fn read_or_create() -> io::Result<String> {
    let folder = env::var_os("APPDATA").ok_or(io::ErrorKind::NotFound)?;
    let folder = PathBuf::from(folder).join("Tacet");
    let path = folder.join("settings.txt");
    match fs::read_to_string(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(&folder)?;
            fs::write(&path, DEFAULTS)?;
            Ok(DEFAULTS.to_owned())
        }
        result => result,
    }
}

fn parse(text: &str) -> Settings {
    let mut settings = Settings::default();
    // Notepad can save a byte order mark at the start.
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            settings.problems.push(format!("Not understood: {line}"));
            continue;
        };
        let (name, value) = (name.trim(), value.trim());
        let Some(&(_, action)) = ACTIONS.iter().find(|(known, _)| *known == name) else {
            settings.problems.push(format!("Unknown setting: {name}"));
            continue;
        };
        if value.eq_ignore_ascii_case("none") {
            continue;
        }
        match parse_hotkey(value) {
            Ok(hotkey) => settings.hotkeys.push((action, value.to_owned(), hotkey)),
            Err(reason) => settings.problems.push(format!("{name}: {reason}")),
        }
    }
    settings
}

fn parse_hotkey(text: &str) -> Result<Hotkey, String> {
    let mut modifiers = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for part in text.split('+').map(|part| part.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "ctrl" => modifiers |= MOD_CONTROL,
            "alt" => modifiers |= MOD_ALT,
            "shift" => modifiers |= MOD_SHIFT,
            _ if key.is_some() => return Err(format!("{text} has more than one key")),
            name => key = Some(key_code(name).ok_or(format!("unknown key in {text}"))?),
        }
    }
    let key = key.ok_or(format!("{text} has no key"))?;

    // A bare typing key would stop working in every other program.
    let is_function_key = matches!(key, 0x70..=0x87);
    if !is_function_key && !modifiers.contains(MOD_CONTROL) && !modifiers.contains(MOD_ALT) {
        return Err(format!("{text} needs Ctrl or Alt"));
    }
    Ok(Hotkey { modifiers, key })
}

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
    Some(match name {
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "plus" => 0xBB,
        "comma" => 0xBC,
        "minus" => 0xBD,
        "period" => 0xBE,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_cover_every_action() {
        let settings = parse(DEFAULTS);
        assert!(settings.problems.is_empty(), "{:?}", settings.problems);
        assert_eq!(settings.hotkeys.len(), 6);
        for (name, _) in ACTIONS {
            assert!(DEFAULTS.contains(&format!("\n{name} = ")), "{name}");
        }
    }

    #[test]
    fn reads_modifiers_and_keys() {
        let hotkey = parse_hotkey("ctrl + Shift+F13").unwrap();
        assert_eq!(hotkey.modifiers, MOD_CONTROL | MOD_SHIFT);
        assert_eq!(hotkey.key, 0x7C);
        assert_eq!(parse_hotkey("Alt+Numpad9").unwrap().key, 0x69);
        assert!(parse_hotkey("F5").is_ok());
    }

    #[test]
    fn rejects_bad_hotkeys() {
        for text in [
            "P",
            "Shift+P",
            "Alt",
            "Alt+",
            "Alt+P+O",
            "Alt+F12",
            "Alt+F25",
            "Alt+Bogus",
        ] {
            assert!(parse_hotkey(text).is_err(), "{text}");
        }
    }

    #[test]
    fn one_bad_line_does_not_drop_the_others() {
        let settings = parse("\u{feff}next = Alt+N\nbogus = Alt+B\nprevious = B\nshuffle = none");
        assert_eq!(settings.hotkeys.len(), 1);
        assert_eq!(settings.hotkeys[0].0, Action::Next);
        assert_eq!(settings.problems.len(), 2);
    }
}
