**Tempo 0.1.19** reworks Release Radar and cuts Spotify requests to avoid Spotify's day-long lockouts. If you have 0.1.8 or later, it installs from inside Tempo.

## Install

**Windows:** download **`Tempo_0.1.19_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.19_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.19_universal.dmg`**, open it and drag Tempo to Applications (or use Homebrew: `brew tap benlite0/tempo` then `brew install --cask tempo`). The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.19_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.19_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's new in 0.1.19

- **Release Radar without the lockouts.** Both recent Spotify lockouts came right after Release Radar had asked about ~110 artists, so artist pages seem to have a small allowance of their own. **Out now** now also comes from ListenBrainz (MusicBrainz data, no Spotify requests, purple dot), and Spotify is asked artist by artist only when you press **Check Spotify** (at most 50 requests a day; press again later to carry on). To have it check Spotify by itself as before, turn on **Settings → Spotify → Release Radar checks Spotify by itself**.
- **If Spotify refuses artist pages, only those wait.** Playing, search and likes carry on (if Spotify refuses those too, everything waits as before). A lockout from 0.1.17 that came from Release Radar is switched to this when you update.
- **About half the Spotify requests otherwise:** one look as a song ends instead of several, one lookup per song for "play Spotify's copy" (remembered for weeks), and Liked Songs, playlists, artist and album pages kept instead of loaded again.
- **Listen together:** the session panel is now just the lobby; what's playing, Up next and **Wrong song?** are in the queue panel.

Also in this update, if you're coming from 0.1.17 (from [0.1.18](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.18)): Recently added sorting, adding songs to your Spotify and SoundCloud playlists (sign in to Spotify again for this), Add to queue for albums and playlists, resizable side panels, volume on the scroll wheel, and listeners reordering the queue and seeing who added each song.

Earlier updates: [0.1.18](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.18) (Recently added, add to your playlists, resizable panels), [0.1.17](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.17) (SoundCloud covers open their album), [0.1.16](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.16) (far fewer Spotify requests, Release Radar fix, album from cover art), [0.1.15](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.15) (All likes, Listen along on Discord), [0.1.14](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.14) (Spotify daily cap, profile pictures, Liquid Glass light), [0.1.13](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.13) (media keys), [0.1.12](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.12) (Liquid Glass theme, like any song, artists' likes and reposts), [0.1.11](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.11) (own title bar, size setting, Blend tastes), [0.1.10](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.10) (portable self-update, title bar colours), [0.1.9](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.9) (colour themes, Discord status check, fixes), [0.1.8](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.8) (in-app updates, Spotify rate-limit fix), [0.1.7](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.7) (Release Radar, Genres page, Discord status), [0.1.6](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.6) (picking up where you left off, following artists, genre tags, tidier sidebar), [0.1.5](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.5) (same song from your other service, DRM songs via Spotify, Listen together matching, listening time), [0.1.4](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.4) (Spotify "too many requests" fix), [0.1.3](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.3) (artist pages), [0.1.2](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.2) (macOS Keychain, Homebrew, SoundCloud Loud and Fine-tune) and [0.1.1](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.1) (volume normalization, likes, History, Listen together controls).

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- macOS and Linux are newer than the Windows version and less tested; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
