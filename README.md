# Tacet

A small, good-looking Spotify overlay for Windows. It sits on top of your game, so you can skip a song without tabbing out.

![The eight styles of Tacet: Tint, Glass, Split, Bare, Receiver, Terminal, Record and Pixel](docs/styles.png)

When a new song starts, Tacet pops up for a few seconds and fades away. Press `Alt+P` to bring it up with all the controls.

- **Eight styles.** Several take their colors from the album cover.
- **Hotkeys and buttons.** Play, skip, seek, shuffle, repeat and volume, without leaving the game.
- **Its own volume.** Turns Spotify up or down and leaves the game alone.
- **Any size, any spot.** Drag it to move it, drag its edges to resize it, then lock it in place.
- **Light.** Usually 15 to 25 MB of memory. Close to no CPU while hidden, and 2 to 5% of one core while the wave moves at normal sizes.
- **No login.** It talks to the Spotify desktop app through Windows, so it needs no account access.

## Sizes

New songs pop up small. Click the overlay to switch between small and big.

Don't want to click? Turn these on in the settings:

- **Grow on hover:** it grows when you point at it.
- **Shrink on leave:** it shrinks again half a second after the mouse leaves.

![Tacet as a strip, compact, standard and as a card](docs/sizes.png)

## Settings

Right-click the overlay or use the icon near the clock. Changes show right away.

![The settings window, with styles, sizes, song bars, position and hotkeys](docs/settings.png)

## Competitive mode

Motion and live blur on top of a game can make Windows show the game's frames a few milliseconds later. Turn on Competitive mode, in the settings or the right-click menu, and Tacet holds still and drops the blur while a game fills the screen.

Typical time until a frame shows, measured with PresentMon on one PC (RTX 4070 laptop, Windows 11):

| | Tacet hidden | Shown | Shown in Competitive mode |
| --- | --- | --- | --- |
| Minecraft with shaders, Tint | 18.4 ms | 24.1 ms | 18.6 ms |
| Rainbow Six Siege, Glass | 6.3 ms | 7.0 ms | 6.2 ms |

These are medians. In Siege, the slowest 1% of frames went from 8 ms to 16 ms with live blur, and back to 8 ms in Competitive mode.

## Hotkeys

| Action | Default |
| --- | --- |
| Show or hide | `Alt+P` |
| Play or pause | `Alt+O` |
| Next song | `Alt+.` |
| Previous song | `Alt+,` |
| Volume up | `Alt++` |
| Volume down | `Alt+-` |
| Seek, shuffle, repeat | Off |

You can change all of them in the settings.

## Install

1. Download `TacetSetup` from the [latest release](https://github.com/acityte/tacet/releases/latest).
2. Open it. It installs only for you and needs no administrator.

Tacet isn't signed yet, so Windows may say it "protected your PC". Click **More info**, then **Run anyway**. If Smart App Control is on, it can block Tacet without that choice. Each release lists a SHA-256 hash, so you can check your download.

You need 64-bit Windows and the Spotify desktop app. Tacet is developed and tested on Windows 11. The installer also runs on Windows 10 (1809 or newer), but nobody has tested Tacet there yet.

To remove it, uninstall Tacet in the Windows settings. Your own settings stay in `%APPDATA%\Tacet`; delete that folder too if you don't need them.

### Build it yourself

Install [Rust](https://rustup.rs) with the Visual Studio C++ build tools, and run:

```
git clone https://github.com/acityte/tacet
cd tacet
cargo build --release
```

Then open `target\release\tacet.exe`. To make the installer, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run `installer\build.ps1` in PowerShell 7.

## Good to know

- **Use borderless or windowed mode.** Tacet can't show over a game in exclusive fullscreen.
- **It stays out of your game.** Tacet is a normal window on top. It doesn't inject code or read game data. Anti-cheat rules differ per game, so check them if you're unsure.
- **Glass needs transparency effects** turned on in Windows for its blur. Without them, it draws a clear dark glass.
- **It stays offline.** Tacet never connects to the internet, and it doesn't update itself. New versions are on the release page.
- Settings are saved in `%APPDATA%\Tacet\settings.txt`. `log.txt` next to it says when Tacet started and why it closed. It never leaves your PC.

Tacet is still in development, so expect rough edges.

## License

[MIT](LICENSE). The fonts in `fonts/` have their own license, the [SIL Open Font License](fonts/licenses).

Tacet is not made or endorsed by Spotify. Spotify is a trademark of Spotify AB. The song and cover in the pictures are made up.
