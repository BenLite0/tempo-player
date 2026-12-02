**Tempo 0.1.5** lets Spotify and SoundCloud stand in for each other: the same song from your other service when one can't play it, DRM-protected SoundCloud releases through Spotify, and better matching in Listen together.

## Install

**Windows:** download **`Tempo_0.1.5_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.5_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.5_universal.dmg`**, open it and drag Tempo to Applications (or use Homebrew: `brew tap benlite0/tempo` then `brew install --cask tempo`). The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.5_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.5_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's new in 0.1.5

- **Same song, other service** (Settings → Playback, for people with both Spotify and SoundCloud connected). If a song won't play, for example because the Spotify app is closed or rate-limited, or a SoundCloud stream fails, Tempo plays the same recording from your other service, from where it stopped. It only switches when it's certain it's the same recording: the same ISRC code, or the exact same title, artist and length with no remix, sped-up, live or other version. Otherwise the song is skipped as before.
- **DRM-protected SoundCloud songs** (label releases that only play on soundcloud.com) are no longer greyed out when Spotify is connected. They're marked **Via Spotify** and play Spotify's copy of the same recording.
- **Optional: play SoundCloud songs from Spotify** when Spotify has the identical recording (matched by ISRC), for higher quality. Off by default. Remixes, edits and artists' own lossless files stay on SoundCloud.
- **Listen together for friends with only one service** finds songs much more reliably on whatever they have. It skips sped-up, slowed, nightcore, remix and cover uploads, uses ISRC codes when available, switches service if a song fails to start, and looks up upcoming songs ahead of time. The session panel shows where each upcoming song will play from, and **Wrong song?** tries the next-best match.
- **Listening time** at the bottom of Settings: total minutes listened on this computer, split between Spotify, SoundCloud and your own files.

Earlier updates: [0.1.4](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.4) (Spotify "too many requests" fix), [0.1.3](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.3) (artist pages), [0.1.2](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.2) (macOS Keychain, Homebrew, SoundCloud Loud and Fine-tune) and [0.1.1](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.1) (volume normalization, likes, History, Listen together controls).

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- macOS and Linux are newer than the Windows version and less tested; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
