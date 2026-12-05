**Tempo 0.1.14** keeps Tempo within Spotify's daily allowance, adds profile pictures to Listen together and a light Liquid Glass theme. If you have 0.1.8 or later, it installs from inside Tempo.

## Install

**Windows:** download **`Tempo_0.1.14_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.14_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.14_universal.dmg`**, open it and drag Tempo to Applications (or use Homebrew: `brew tap benlite0/tempo` then `brew install --cask tempo`). The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.14_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.14_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's new in 0.1.14

- **No more day-long Spotify lockouts from background work.** Spotify gives apps like Tempo a daily allowance of requests (unpublished, and shared by all the developer apps on your Spotify account); using it up locks Tempo out for about a day. Background work (Release Radar, genre pictures) now makes at most 100 Spotify requests a day and pauses once Tempo has made 500, so the rest is left for what you do. If you follow many artists, Release Radar's first check is spread over a few days. **Settings → Spotify** shows how many requests Tempo made in the last 24 hours.
- **Profile pictures in Listen together.** **Choose a picture** in the Listen together panel or Settings; it shows beside your name in the session. Tempo shrinks it to a small square first. Your relay needs to run this version too (Render redeploys it from the repository).
- **Liquid Glass light**, beside the dark one in **Settings → Appearance**.
- The heart icon is symmetrical.

Earlier updates: [0.1.13](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.13) (media keys), [0.1.12](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.12) (Liquid Glass theme, like any song, artists' likes and reposts), [0.1.11](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.11) (own title bar, size setting, Blend tastes), [0.1.10](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.10) (portable self-update, title bar colours), [0.1.9](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.9) (colour themes, Discord status check, fixes), [0.1.8](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.8) (in-app updates, Spotify rate-limit fix), [0.1.7](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.7) (Release Radar, Genres page, Discord status), [0.1.6](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.6) (picking up where you left off, following artists, genre tags, tidier sidebar), [0.1.5](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.5) (same song from your other service, DRM songs via Spotify, Listen together matching, listening time), [0.1.4](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.4) (Spotify "too many requests" fix), [0.1.3](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.3) (artist pages), [0.1.2](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.2) (macOS Keychain, Homebrew, SoundCloud Loud and Fine-tune) and [0.1.1](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.1) (volume normalization, likes, History, Listen together controls).

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- macOS and Linux are newer than the Windows version and less tested; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
