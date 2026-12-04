**Tempo 0.1.12** adds a Liquid Glass theme, likes from any song list, and what artists like and repost on SoundCloud. If you have 0.1.8 or later, it installs from inside Tempo.

## Install

**Windows:** download **`Tempo_0.1.12_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.12_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.12_universal.dmg`**, open it and drag Tempo to Applications (or use Homebrew: `brew tap benlite0/tempo` then `brew install --cask tempo`). The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.12_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.12_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's new in 0.1.12

- **Liquid Glass theme.** Inspired by macOS: the blurred artwork of what's playing fills the window, and the sidebar, side panels, player and cards float over it as frosted glass, with lists scrolling on under the player. **Settings → Appearance → Liquid Glass.**
- **Like any song.** Every song in a list (search, artist pages, playlists, albums, mixes) has a ♡ beside its time, so you can like it without playing it. It shows when you hover a row and stays filled once the song is liked.
- **What artists like.** SoundCloud artist pages have **Likes** and **Reposts** tabs: the songs that artist has liked and reposted, a great way into underground music. Friends on an invite need your relay to run this version too (Render redeploys it from the repository).

Earlier updates: [0.1.11](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.11) (own title bar, size setting, Blend tastes), [0.1.10](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.10) (portable self-update, title bar colours), [0.1.9](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.9) (colour themes, Discord status check, fixes), [0.1.8](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.8) (in-app updates, Spotify rate-limit fix), [0.1.7](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.7) (Release Radar, Genres page, Discord status), [0.1.6](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.6) (picking up where you left off, following artists, genre tags, tidier sidebar), [0.1.5](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.5) (same song from your other service, DRM songs via Spotify, Listen together matching, listening time), [0.1.4](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.4) (Spotify "too many requests" fix), [0.1.3](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.3) (artist pages), [0.1.2](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.2) (macOS Keychain, Homebrew, SoundCloud Loud and Fine-tune) and [0.1.1](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.1) (volume normalization, likes, History, Listen together controls).

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- macOS and Linux are newer than the Windows version and less tested; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
