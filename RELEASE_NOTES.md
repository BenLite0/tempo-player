**Tempo 0.1.8** updates itself from now on, and fixes Spotify "too many requests" lockouts caused by Release Radar in 0.1.7.

## Install

**Windows:** download **`Tempo_0.1.8_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.8_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.8_universal.dmg`**, open it and drag Tempo to Applications (or use Homebrew: `brew tap benlite0/tempo` then `brew install --cask tempo`). The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.8_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.8_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's new in 0.1.8

- **In-app updates.** From now on Tempo tells you when a new version is out and installs it with **Update and restart**, reopening where you left off. **Settings → Updates** has a **Check for updates** button and can turn the automatic check off. Works with the Windows installer, the macOS app and the Linux AppImage, .deb and .rpm; the portable Windows copy links to the new zip instead. Install this version by hand once; later versions arrive in the app.
- **Fixed: Spotify "too many requests, wait 24 hours".** Release Radar's first check in 0.1.7 asked Spotify about every artist you follow too quickly and used up Spotify's limit for apps like Tempo. Background work (Release Radar and genre page pictures) now asks Spotify at most once every 12 seconds and stops completely while Spotify has asked Tempo to wait, each artist is checked every other day, and a wait Spotify asked for is remembered when you restart Tempo. If Spotify already locked Tempo out, that wait still has to run out.
- **Genres:** a genre's Songs tab finds its songs more gently (one every 2 seconds, up to 40 songs), and artist pictures come from SoundCloud when available.

Earlier updates: [0.1.7](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.7) (Release Radar, Genres page, Discord status), [0.1.6](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.6) (picking up where you left off, following artists, genre tags, tidier sidebar), [0.1.5](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.5) (same song from your other service, DRM songs via Spotify, Listen together matching, listening time), [0.1.4](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.4) (Spotify "too many requests" fix), [0.1.3](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.3) (artist pages), [0.1.2](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.2) (macOS Keychain, Homebrew, SoundCloud Loud and Fine-tune) and [0.1.1](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.1) (volume normalization, likes, History, Listen together controls).

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- macOS and Linux are newer than the Windows version and less tested; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
