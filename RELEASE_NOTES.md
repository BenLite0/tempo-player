**Tempo 0.1.20** fixes adding songs to SoundCloud playlists in website mode and spends Spotify's small artist-page allowance more carefully. If you have 0.1.8 or later, it installs from inside Tempo.

## Install

**Windows:** download **`Tempo_0.1.20_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.20_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.20_universal.dmg`**, open it and drag Tempo to Applications (or use Homebrew: `brew tap benlite0/tempo` then `brew install --cask tempo`). The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.20_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.20_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's new in 0.1.20

- **Adding to SoundCloud playlists works in website mode.** SoundCloud turned the change away ("SoundCloud refused that request"); Tempo now sends it from a hidden soundcloud.com page, as it already does for likes.
- **Artist pages open with 3 Spotify requests instead of up to 12.** They show the newest 10 albums and 10 singles; **More albums**, **More singles and EPs** and **Show compilations** load the rest when you want them. 0.1.19 confirmed that Spotify allows only about 110 artist and album requests a day, separately from everything else.
- **Those requests are counted on their own** (Settings → Spotify), and Release Radar's **Check Spotify** and genre pictures stop at 60 a day, so the rest are kept for the pages you open.

Earlier updates: [0.1.19](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.19) (Release Radar via ListenBrainz, Check Spotify, artist-only lockouts, half the Spotify requests), [0.1.18](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.18) (Recently added, add to your playlists, resizable panels), [0.1.17](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.17) (SoundCloud covers open their album), [0.1.16](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.16) (far fewer Spotify requests, Release Radar fix, album from cover art), [0.1.15](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.15) (All likes, Listen along on Discord), [0.1.14](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.14) (Spotify daily cap, profile pictures, Liquid Glass light), [0.1.13](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.13) (media keys), [0.1.12](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.12) (Liquid Glass theme, like any song, artists' likes and reposts), [0.1.11](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.11) (own title bar, size setting, Blend tastes), [0.1.10](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.10) (portable self-update, title bar colours), [0.1.9](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.9) (colour themes, Discord status check, fixes), [0.1.8](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.8) (in-app updates, Spotify rate-limit fix), [0.1.7](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.7) (Release Radar, Genres page, Discord status), [0.1.6](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.6) (picking up where you left off, following artists, genre tags, tidier sidebar), [0.1.5](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.5) (same song from your other service, DRM songs via Spotify, Listen together matching, listening time), [0.1.4](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.4) (Spotify "too many requests" fix), [0.1.3](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.3) (artist pages), [0.1.2](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.2) (macOS Keychain, Homebrew, SoundCloud Loud and Fine-tune) and [0.1.1](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.1) (volume normalization, likes, History, Listen together controls).

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- macOS and Linux are newer than the Windows version and less tested; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
