# Tacet

[![Latest release](https://img.shields.io/github/v/release/acityte/tacet)](https://github.com/acityte/tacet/releases/latest)
[![License: MIT](https://img.shields.io/github/license/acityte/tacet)](LICENSE)

Tacet is a lightweight Spotify overlay for Windows. It stays on top of borderless and windowed games, so you can control your music without switching windows.

![Tacet appears, grows when the mouse is over it, skips to the next song, then shrinks and fades out](docs/demo.gif)

The overlay appears for a few seconds when a new song starts, then fades out. Press `Alt+P` to open it with the full controls. The animation shows the optional **Grow on hover** and **Shrink on leave** settings turned on.

![The eight styles of Tacet: Tint, Glass, Split, Bare, Receiver, Terminal, Record and Pixel](docs/styles.png)

## Features

- Play, pause, skip, seek, shuffle and repeat, using on-screen buttons or global hotkeys
- Spotify volume control that does not affect the volume of your game
- Eight styles, several of which take their colors from the album cover
- Free positioning and resizing, with a lock to prevent accidental changes
- Competitive mode, which keeps added frame delay to a minimum by stopping motion and blur
- Works through the Spotify desktop app, with no login and no internet connection of its own

Tacet typically uses 15 to 25 MB of memory. CPU use is close to zero while the overlay is hidden, and 2 to 5% of one core while the song bar is animated at normal sizes.

## Installation

Download `TacetSetup` from the [latest release](https://github.com/acityte/tacet/releases/latest) and run it. Administrator rights are not required.

**Requirements:** 64-bit Windows and the Spotify desktop app. Tacet is developed and tested on Windows 11. The installer also supports Windows 10 version 1809 and later, but Tacet has not been tested there.

**Security warning:** the installer is not signed yet, so Windows may display "Windows protected your PC". Select **More info**, then **Run anyway**. Smart App Control may block Tacet entirely if it is turned on. The SHA-256 hash of the installer is listed with each release.

Tacet does not update itself. New versions are published on the [releases page](https://github.com/acityte/tacet/releases).

## Usage

New songs appear in the small size. Click the overlay to switch between the small and big sizes, drag it to move it, or drag its edges to resize it.

![Tacet as a strip, compact, standard and as a card](docs/sizes.png)

To open the settings, right-click the overlay or click the Tacet icon in the notification area. Changes apply immediately.

![The settings window, with styles, sizes, song bars, position and hotkeys](docs/settings.png)

Two optional settings change the size without a click. **Grow on hover** expands the overlay when the mouse is over it, and **Shrink on leave** returns it to the small size half a second after the mouse leaves.

### Hotkeys

All hotkeys can be changed in the settings.

| Action | Default |
| --- | --- |
| Show or hide | `Alt+P` |
| Play or pause | `Alt+O` |
| Next song | `Alt+.` |
| Previous song | `Alt+,` |
| Volume up | `Alt++` |
| Volume down | `Alt+-` |
| Seek, shuffle, repeat | Off |

### Files

Settings are stored in `%APPDATA%\Tacet\settings.txt`. The same folder contains `log.txt`, which records when Tacet started and why it closed. Both files stay on your PC. Uninstalling Tacet does not remove this folder.

## Performance in games

Motion or live blur on top of a game can cause Windows to display the game's frames a few milliseconds later. Competitive mode stops all motion and disables the blur while a game fills the screen. It can be turned on in the settings or in the right-click menu.

The table shows the median time until a frame is displayed, measured with PresentMon on a laptop with an RTX 4070 and Windows 11.

| Game and style | Hidden | Shown | Competitive mode |
| --- | --- | --- | --- |
| Minecraft with shaders, Tint | 18.4 ms | 24.1 ms | 18.6 ms |
| Rainbow Six Siege, Glass | 6.3 ms | 7.0 ms | 6.2 ms |

In Rainbow Six Siege, live blur also raised the slowest 1% of frames from 8 ms to 16 ms. With Competitive mode, they returned to 8 ms.

## Compatibility

- Games must run in borderless or windowed mode. Tacet cannot appear over exclusive fullscreen.
- Tacet is a separate window. It does not inject code into games or read their data. Anti-cheat policies vary, so check the rules of your game if you are unsure.
- The blur in the Glass style requires transparency effects to be turned on in Windows. Without them, Glass is drawn as dark glass without blur.

## Building from source

Building requires [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```
git clone https://github.com/acityte/tacet
cd tacet
cargo build --release
```

The program is written to `target\release\tacet.exe`. To build the installer, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run `installer\build.ps1` in PowerShell 7.

## Status

Tacet is in early development. Please report problems in the [issue tracker](https://github.com/acityte/tacet/issues).

## License

Tacet is released under the [MIT License](LICENSE). The fonts in `fonts/` are licensed under the [SIL Open Font License](fonts/licenses).

Tacet is not affiliated with or endorsed by Spotify. Spotify is a trademark of Spotify AB. The song and album cover in the screenshots are fictional. The covers in the animation are details of [Under the Wave off Kanagawa](https://www.artic.edu/artworks/24645) by Katsushika Hokusai and [Stacks of Wheat (End of Summer)](https://www.artic.edu/artworks/64818) by Claude Monet, both in the public domain.
