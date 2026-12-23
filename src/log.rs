//! A small file that says when Tacet started and why it closed. It never leaves this PC.
//! Keep song names and other personal things out of it.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic;
use std::path::PathBuf;

use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::settings;

/// In bytes. A longer file loses its oldest half at the next start.
const LONGEST: usize = 100_000;

const CLOSED: &str = "Closed: ";
const CRASHED: &str = "Crashed: ";

fn path() -> Option<PathBuf> {
    Some(settings::folder().ok()?.join("log.txt"))
}

/// Call it once, when it is clear that no other copy is running.
pub fn start() {
    if let Some(path) = path()
        && let Ok(text) = fs::read(&path)
    {
        let text = String::from_utf8_lossy(&text);
        if text.len() > LONGEST {
            let _ = fs::write(&path, newest_half(&text));
        }
        if !says_why(&text) {
            write("The last run ended without a reason. It was ended from outside, or it crashed.");
        }
    }
    write(concat!("Started version ", env!("CARGO_PKG_VERSION")));

    let show = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        write(&format!("{CRASHED}{info}"));
        show(info);
    }));
}

pub fn closed(why: &str) {
    write(&format!("{CLOSED}{why}"));
}

/// Tacet must keep working without a log, so problems are ignored.
pub fn write(text: &str) {
    let Some(path) = path() else { return };
    let time = unsafe { GetLocalTime() };
    // One line for each entry.
    let text = text.replace(['\r', '\n'], " ");
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}  {text}\r\n",
        time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond
    );
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

fn newest_half(text: &str) -> &str {
    let middle = text.ceil_char_boundary(text.len() / 2);
    text[middle..]
        .split_once('\n')
        .map_or("", |(_, newest)| newest)
}

/// Whether the last run wrote down why it ended.
fn says_why(text: &str) -> bool {
    text.lines()
        .next_back()
        .is_none_or(|line| line.contains(CLOSED) || line.contains(CRASHED))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_a_run_without_an_ending() {
        assert!(says_why(""));
        assert!(says_why(
            "10:00  Started version 1\r\n11:00  Closed: menu\r\n"
        ));
        assert!(says_why(
            "10:00  Started version 1\r\n11:00  Crashed: oh\r\n"
        ));
        assert!(!says_why(
            "10:00  Closed: menu\r\n11:00  Started version 1\r\n"
        ));
    }

    #[test]
    fn keeps_whole_lines_when_it_gets_long() {
        assert_eq!(
            newest_half("first é\nsecond\nthird\nfourth\n"),
            "third\nfourth\n"
        );
        assert_eq!(newest_half("one long line"), "");
    }
}
