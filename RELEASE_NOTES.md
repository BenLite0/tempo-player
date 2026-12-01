**Tempo 0.1.1** evens out SoundCloud's volume, adds a like button, listening history and shared controls in Listen together, and fixes text boxes you couldn't type in.

## Install

**Windows:** download **`Tempo_0.1.1_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.1_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.1_universal.dmg`**, open it and drag Tempo to Applications. The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.1_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.1_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's new in 0.1.1

**Playing**
- **SoundCloud volume normalization:** SoundCloud songs play at the same loudness as Spotify instead of ranging from too quiet to too loud. Choose Quiet, Normal (default) or Loud in **Settings → SoundCloud** to match Spotify's Volume level, or Off. Quiet songs are only turned up as far as they can go without distorting.
- **♡ Like** the playing song from the player bar: Spotify songs go to your Liked Songs, SoundCloud songs to your SoundCloud likes. *Spotify users: disconnect and reconnect Spotify once in Settings so Tempo is allowed to save to your library.*
- **Add to mix** button for the playing song in the player bar.
- **History:** every song you've listened to for 30 seconds or more, newest first, at the top of the sidebar.
- **Drag to reorder** songs in the queue.
- Long lists keep loading as you scroll, with no **Load more** button.
- SoundCloud songs show their **play count**. (Spotify doesn't give apps play counts.)

**Listen together**
- Hosts can **let listeners skip, go back, seek and reorder the queue** (a new tick in the session panel). Everyone sees who did what.
- Listeners' queue button now shows the **session's queue**.
- Needs the updated relay. Render redeploys it automatically; if yours doesn't, use **Manual Deploy → Deploy latest commit**.

**Fixes**
- Text boxes in pop-ups (your name when joining a session, naming a mix) wouldn't take typing.
- "Use the Spotify app" could send songs to Tempo's own in-app player after you'd switched away from it (seen on macOS). It now picks the Spotify app, and opens it if it isn't running.
- macOS: no empty strip at the top of the sidebar; Option+← works in text boxes and Cmd+[ goes back; Listen together keeps time when the window is hidden (macOS 14 and later).
- Linux: no blank window on NVIDIA graphics; the .deb and .rpm list the audio libraries they need.
- Tempo's settings and data folders on macOS and Linux are now private to your user account.

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- macOS and Linux are newer than the Windows version and less tested; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
