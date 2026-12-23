# Tacet

A small Spotify overlay for Windows that sits on top of your game. I wanted to skip songs without tabbing out, and I never liked how the Xbox Game Bar one looks, so I made my own.

![The eight styles of Tacet: Tint, Glass, Split, Bare, Receiver, Terminal, Record and Pixel](docs/styles.png)

It pops up for a few seconds when a new song starts, then fades away. If you want the controls, press `Alt+P`. From there you can play, skip, seek, shuffle, repeat and change the volume, and that volume is only Spotify's, so your game stays as loud as it was.

There are eight styles, and several of them pick up their colors from the album cover. You can drag the overlay anywhere, pull its edges to resize it, and lock it once it's where you want it.

You don't have to log in to anything. Tacet talks to the Spotify desktop app through Windows and never goes online itself. It usually takes 15 to 25 MB of memory. While it's hidden it uses almost no CPU, and with the wave moving it's around 2 to 5% of one core at normal sizes.

## Install

Grab `TacetSetup` from the [latest release](https://github.com/acityte/tacet/releases/latest) and run it. It doesn't need admin rights.

Windows will probably warn you that it "protected your PC", because I haven't signed the installer yet. Click **More info**, then **Run anyway**. If you have Smart App Control turned on, it may block Tacet completely, and there's no button to get past that. The SHA-256 hash is on the release page if you want to check your download.

You need 64-bit Windows and the Spotify desktop app. I've only tested it on Windows 11. The installer will also run on Windows 10 (1809 or newer), but I don't know how well Tacet works there.

## Using it

New songs show up in the small size. Click the overlay to make it big, and click again to shrink it.

![Tacet as a strip, compact, standard and as a card](docs/sizes.png)

If you'd rather not click, turn on "Grow on hover" and "Shrink on leave" in the settings. Then it opens when you point at it and closes half a second after your mouse leaves.

To get to the settings, right-click the overlay or click the icon near the clock.

![The settings window, with styles, sizes, song bars, position and hotkeys](docs/settings.png)

These are the default hotkeys. You can change all of them.

| Action | Default |
| --- | --- |
| Show or hide | `Alt+P` |
| Play or pause | `Alt+O` |
| Next song | `Alt+.` |
| Previous song | `Alt+,` |
| Volume up | `Alt++` |
| Volume down | `Alt+-` |
| Seek, shuffle, repeat | Off |

## Does it slow down my game?

A little, if it's moving or blurring on top of the game. Windows can then show the game's frames a few milliseconds late. If you play something where that matters, turn on Competitive mode in the settings or the right-click menu. Tacet then stops moving and drops the blur whenever a game fills the screen.

I measured how long a frame takes to reach the screen with PresentMon, on my laptop (RTX 4070, Windows 11). These are medians:

| | Tacet hidden | Shown | Shown in Competitive mode |
| --- | --- | --- | --- |
| Minecraft with shaders, Tint | 18.4 ms | 24.1 ms | 18.6 ms |
| Rainbow Six Siege, Glass | 6.3 ms | 7.0 ms | 6.2 ms |

The Siege median hides the worst of it. With live blur, the slowest 1% of frames went from 8 ms to 16 ms. Competitive mode brought that back to 8 ms.

## Things to know

Run your game in borderless or windowed mode. Tacet can't draw over exclusive fullscreen.

Tacet is a normal window that stays on top. It doesn't inject anything into your game or read its data. Every anti-cheat has its own rules though, so check them if you're worried.

The Glass style needs transparency effects turned on in Windows. Without them you get plain dark glass with no blur.

It won't update itself, so check the release page now and then.

Your settings are in `%APPDATA%\Tacet\settings.txt`. There's also a `log.txt` that notes when Tacet started and why it closed, and it stays on your PC. Uninstalling leaves that folder behind, so delete it too if you want everything gone.

This is still early and you'll probably run into something broken. If you do, [open an issue](https://github.com/acityte/tacet/issues).

## Building it yourself

You need [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```
git clone https://github.com/acityte/tacet
cd tacet
cargo build --release
```

That gives you `target\release\tacet.exe`. If you want the installer too, get [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run `installer\build.ps1` in PowerShell 7.

## License

[MIT](LICENSE). The fonts in `fonts/` are under the [SIL Open Font License](fonts/licenses).

Tacet isn't made or endorsed by Spotify, and Spotify is a trademark of Spotify AB. I made up the song and cover in the pictures.
