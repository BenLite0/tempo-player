**Tempo 0.1.2** stops the stream of Keychain prompts on macOS, and Mac users can now install with Homebrew.

## Install

**Windows:** download **`Tempo_0.1.2_x64-setup.exe`** below and run it. It installs just for you, with no admin password needed. Windows may say "Windows protected your PC" because the app isn't code-signed; click **More info → Run anyway**. (The `.msi` is the same app for people who prefer MSI installers.)

**Windows, no install:** download **`Tempo_0.1.2_x64_portable.zip`**, unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`. It keeps its settings, library and encrypted logins in a `TempoData` folder beside it.

**macOS 11 or later (Apple Silicon and Intel):** download **`Tempo_0.1.2_universal.dmg`**, open it and drag Tempo to Applications (or use Homebrew: `brew tap benlite0/tempo` then `brew install --cask tempo`). The app isn't notarized by Apple yet, so the first time macOS says it can't verify Tempo: click **Done**, then go to **System Settings → Privacy & Security** and click **Open Anyway**. (`Tempo_0.1.2_universal_macOS.zip` is the same app without the disk image.)

**Linux (x86-64):** **`Tempo_0.1.2_amd64.AppImage`** runs on most distros: make it executable (`chmod +x`) and run it. Or install the **`.deb`** (Debian, Ubuntu, Mint) or **`.rpm`** (Fedora, openSUSE).

Then open **Settings** to connect your accounts. The README has the details.

## What's new in 0.1.2

- **macOS: no more repeated Keychain prompts.** Tempo used to read your logins from the Keychain on every request, and macOS asked permission each time. It now reads them once when it starts. After updating, macOS asks once per connected service: click **Always Allow** and it won't ask again until the next update.
- **SoundCloud volume is louder:** in 0.1.1 even SoundCloud's Loud sounded quieter than Spotify's Normal. All three levels are now 4 dB louder, so each one sounds like the matching Spotify level. **Loud** also works like Spotify's Loud: quiet songs are turned all the way up, with a limiter so nothing distorts. A new **Fine-tune** slider (−6 to +6 dB) in Settings → SoundCloud lets you match it to Spotify by ear.
- **SoundCloud likes** in website mode: SoundCloud turned likes away ("won't play this track here"). Tempo now sends them the way soundcloud.com does when that happens.
- Choosing a volume level in Settings no longer shifts the whole window up, leaving a grey band under the player.
- **Homebrew:** `brew tap benlite0/tempo` then `brew install --cask tempo`, and `brew upgrade` for new versions.

Everything from 0.1.1 (SoundCloud volume normalization, the like button, History, shared controls in Listen together and more) is in the [0.1.1 release notes](https://github.com/BenLite0/tempo-player/releases/tag/v0.1.1).

## Known limitations
- Not code-signed yet, hence the warnings on first launch.
- macOS and Linux are newer than the Windows version and less tested; feedback welcome. Bit-perfect output uses each system's own method (exclusive mode is Windows-only). "Play Spotify inside Tempo" is experimental on macOS and not available on Linux; the Spotify app option works everywhere.
- Listen together needs every listener to have Tempo, and Spotify songs need each listener's own Spotify Premium.
- Spotify's 2026 rules for developer apps limit each app to 5 accounts, which is why everyone uses their own.
