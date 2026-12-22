# Tacet

A small, good-looking Spotify overlay for Windows. It sits on top of your game, so you can skip a song without tabbing out.

![The eight styles of Tacet: Tint, Glass, Split, Bare, Receiver, Terminal, Record and Pixel](docs/styles.png)

When a new song starts, Tacet pops up for a few seconds and fades away. Press `Alt+P` to bring it up with all the controls.

- **Eight styles.** Several take their colors from the album cover.
- **Hotkeys and buttons.** Play, skip, seek, shuffle, repeat and volume, without leaving the game.
- **Its own volume.** Turns Spotify up or down and leaves the game alone.
- **Any size, any spot.** Drag it to move it, drag its edges to resize it, then lock it in place.
- **Light.** About 10 to 13 MB of memory. Close to no CPU while hidden, and 2 to 5% of one core while the wave moves at normal sizes.
- **No login.** It talks to the Spotify desktop app through Windows, so it needs no account access.

## Sizes

New songs pop up small. Click the overlay to switch between small and big.

![Tacet as a strip, compact, standard and as a card](docs/sizes.png)

## Settings

Right-click the overlay or use the icon near the clock. Changes show right away.

![The settings window, with styles, sizes, song bars, position and hotkeys](docs/settings.png)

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

There is no download yet. To build it yourself, install [Rust](https://rustup.rs) and run:

```
git clone https://github.com/acityte/tacet
cd tacet
cargo build --release
```

Then open `target\release\tacet.exe`.

You need Windows and the Spotify desktop app. Tacet is developed and tested on Windows 11.

## Good to know

- **Use borderless or windowed mode.** Tacet can't show over a game in exclusive fullscreen.
- **It stays out of your game.** Tacet is a normal window on top. It doesn't inject code or read game data. Anti-cheat rules differ per game, so check them if you're unsure.
- **Glass needs transparency effects** turned on in Windows for its blur. Without them, it draws a clear dark glass.
- Settings are saved in `%APPDATA%\Tacet\settings.txt`.

Tacet is still in development, so expect rough edges.

## License

[MIT](LICENSE). The fonts in `fonts/` have their own license, the [SIL Open Font License](fonts/licenses).

Tacet is not made or endorsed by Spotify. Spotify is a trademark of Spotify AB. The song and cover in the pictures are made up.
