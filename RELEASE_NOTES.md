The first release of **Tempo**: one player for Spotify, SoundCloud and your own music files, with mixes that combine them and Listen together sessions with friends.

## Install

**Windows:** download **`Tempo_0.1.0_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.0_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.0_universal.dmg`**, open it and drag Tempo to Applications. The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.0_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.0_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's in 0.1.0

**One library, one queue**
- Spotify, SoundCloud and your own files side by side, in one queue you can shuffle across.
- **Mixes:** playlists that hold songs from all three. **Add all to mix** works on any playlist or list.
- Artist and album pages for every source, with a **Back** button (also Alt+← and the mouse's back button).
- **Autoplay** (∞): similar songs keep playing when the queue runs out.

**Spotify**
- Step-by-step setup: each person connects with their own free Spotify developer app (needs Premium).
- Plays through the Spotify app (**lossless** when the app's Audio quality is set to Lossless), or **inside Tempo** without the Spotify app at Spotify's web quality.
- Followed playlists play as a whole; Spotify only lets apps list the songs of playlists you own.

**SoundCloud**
- **Official:** your own API keys, or a friend's invite through their relay (no keys needed).
- **Website mode (unofficial, opt-in):** sign in with any SoundCloud account. It's against SoundCloud's API terms; Tempo explains the risk before you turn it on.
- Plays artists' original files (often WAV/FLAC) when they allow downloads.

**Your files**
- FLAC, ALAC, WAV, AIFF, MP3, AAC and more, with **bit-perfect** output for lossless files (WASAPI exclusive). Compressed audio always shares the speakers with other apps.

**Listen together**
- Start a session, send the link: friends hear the same thing at the same moment on their own accounts, and can add songs to your queue.
- Runs through a small relay you can deploy free (see the README), or from your own PC for friends on your network.

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- **macOS and Linux are new in this release** and haven’t been tried on a real Mac or Linux desktop yet; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
