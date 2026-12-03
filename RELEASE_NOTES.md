**Tempo 0.1.7** adds Release Radar, a Genres page for browsing artists, albums and songs, and your Discord status.

## Install

**Windows:** download **`Tempo_0.1.7_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.7_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.7_universal.dmg`**, open it and drag Tempo to Applications (or use Homebrew: `brew tap benlite0/tempo` then `brew install --cask tempo`). The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.7_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.7_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's new in 0.1.7

- **Release Radar** (Discover → Release Radar). New releases from the artists you follow on Spotify and new uploads from the people you follow on SoundCloud, from the last 8 weeks, grouped by week. Above them, **Coming soon** shows upcoming albums, EPs and singles with a countdown, from ListenBrainz/MusicBrainz (not every album is listed ahead of time; everything appears once it's out). **New** marks what you haven't played, albums say how many of their songs are new and which earlier singles they include, and singles play straight from their card. Filter by Albums or Singles, or turn on **Include features**. Tempo checks once a day in the background without slowing playback; the first check can take a few minutes. Spotify logins from before 0.1.6 need one reconnect (Settings → Spotify) to see who you follow.
- **Genres page** (Discover → Genres). The genres of the artists you follow, well-known genres, and a search box for any genre. Each genre now has **Artists**, **Albums** and **Songs** tabs: albums tagged with the genre (most listened first, opening on Spotify), and its artists' top songs followed by songs tagged with it, found on your Spotify, SoundCloud or own music.
- **Discord status.** With the Discord app running, your Discord profile shows what you're playing in Tempo: the song, artist, album art, a progress bar and an Open on Spotify/SoundCloud button, plus your total listening time when people hover the Tempo logo. Turn it off or adjust it in **Settings → Discord**.

Earlier updates: [0.1.6](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.6) (picking up where you left off, following artists, genre tags, tidier sidebar), [0.1.5](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.5) (same song from your other service, DRM songs via Spotify, Listen together matching, listening time), [0.1.4](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.4) (Spotify "too many requests" fix), [0.1.3](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.3) (artist pages), [0.1.2](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.2) (macOS Keychain, Homebrew, SoundCloud Loud and Fine-tune) and [0.1.1](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.1) (volume normalization, likes, History, Listen together controls).

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- macOS and Linux are newer than the Windows version and less tested; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
