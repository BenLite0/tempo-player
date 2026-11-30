# Tempo

A Windows desktop music player, written in Rust, that puts **Spotify**, **SoundCloud** and **your own music files** into one library and one queue. You can build **mixes** that combine all three and shuffle across them, and use **Listen together** to send friends a link that keeps everyone's playback in sync.

Built with [Tauri 2](https://tauri.app): a Rust backend with a lightweight web UI. The installer is about 10 MB.

## Getting the installer

Every push to `main` builds the installer on GitHub Actions:

1. Open the repo's **Actions** tab, then click the latest **Build** run.
2. Under **Artifacts**, download **Tempo-Windows**. It contains `Tempo_x.y.z_x64-setup.exe` (recommended) and an `.msi`.

To publish a proper release, push a version tag (`git tag v0.1.0 && git push --tags`). The installers are attached to a GitHub Release automatically.

> Windows SmartScreen may warn that the installer is from an unknown publisher, because it isn't code-signed. Click **More info → Run anyway**.

## Quality: what "best available" means for each source

| Source | Best quality available | How Tempo plays it |
|---|---|---|
| **Spotify** | **Lossless FLAC up to 24-bit/44.1 kHz** (Premium) | Through **Spotify Connect**. Spotify's lossless stream is DRM-protected and only Spotify's own app can decode it, so Tempo acts as the remote: you browse, queue and shuffle in Tempo, and the Spotify app plays the audio. In the Spotify app, set **Settings → Audio quality → Lossless**. |
| **SoundCloud** | AAC ~160 kbps stream, or the **artist's original upload** when they've enabled downloads (often WAV/FLAC) | Tempo's own Rust engine plays the original whenever one is available, and the AAC stream otherwise. |
| **Your files** | Whatever the file is: FLAC, ALAC, WAV, AIFF at any resolution, plus MP3, AAC and Vorbis | Decoded by Tempo's Rust engine and sent to your DAC **bit-perfect** using WASAPI exclusive mode, at the file's native sample rate. |

When the output path is untouched, the player bar shows a **Bit-perfect · 96 kHz** badge. Keep Tempo's volume at 100% for bit-perfect playback and use your DAC or amp for volume.

## Mixes: one playlist across services

A **mix** is a Tempo playlist that can hold Spotify tracks, SoundCloud tracks and local files together.

- Click **+** next to **Mixes** in the sidebar to create one.
- Open any Spotify playlist, your Liked Songs, SoundCloud likes, or your own library, then click **Add all to mix**. Tempo fetches every page, not just the songs on screen.
- Or use the add-to-mix button on a single song.
- Press **Shuffle** on the mix. The queue moves between sources on its own: a Spotify song plays through the Spotify app, then a FLAC from your library plays through Tempo's engine, and so on.

Mixes are saved in `%APPDATA%\app.tempo.player\mixes.json`.

## Connecting Spotify

You already have a developer app. Spotify's rules for personal (Development Mode) apps changed in 2026:

- The **app owner needs Spotify Premium**. Playback control also requires Premium for whoever is listening.
- A Development Mode app allows **5 users**. Anyone other than you must be added under **User Management** in the dashboard, using their Spotify account email.
- Search returns at most 10 results per page.

Setup:

1. At <https://developer.spotify.com/dashboard>, open your app → **Settings**. Under **APIs used**, tick **Web API**.
2. Add this Redirect URI exactly: `http://127.0.0.1:43117/spotify/callback`
3. In Tempo, go to **Settings**, paste the **Client ID**, and click **Connect Spotify**. Sign-in happens in your normal browser.
4. Keep the Spotify desktop app open with **Audio quality → Lossless**. It's the device that plays Spotify tracks. You can pick a different Spotify device from the speaker menu in the player bar.

Tokens are stored in Windows Credential Manager.

## Connecting SoundCloud (later)

The SoundCloud integration is already built in. It's ready whenever you have keys.

1. SoundCloud only issues API keys to **Artist Pro** accounts. Registration is self-service at <https://developers.soundcloud.com/docs/api/register-app>.
2. Add the Redirect URI `http://127.0.0.1:43117/soundcloud/callback`.
3. Paste the **Client ID** and **Client Secret** into Tempo → Settings, then click **Connect SoundCloud**.

## Listen together

Click the people icon in the player bar, then **Start session**, and send the invite link. Friends click it, Tempo opens, and they hear what you're playing at the same moment you do. You stay in control. They can add songs to your queue unless you turn that off.

**How the sync works.** Everyone connects to a small *relay* server. You (the host) publish what's playing, whether it's paused, and the position, all stamped with the relay's clock. Each listener measures their offset from that clock (ping/pong, keeping the fastest round trip), works out where you are *right now*, starts the same song from that point, and keeps correcting drift. Local files and SoundCloud stay within about 0.35 s. Spotify, which is slower to control, stays within about 1.5 s.

**What each listener plays.** Every listener plays on their own accounts. Nobody's audio is streamed to anyone else.

| You're playing | Your friend hears it from |
|---|---|
| A Spotify song | Their Spotify (they need Premium and must connect Spotify in Tempo) |
| A SoundCloud song | Their Tempo, through SoundCloud, if they've connected it; otherwise a Spotify match |
| One of your local files | Their own copy if their library has the same song; otherwise a Spotify (then SoundCloud) match |

**Spotify for your friends.** Because of the 2026 rules, each friend either uses **your** Client ID (add their Spotify email under User Management in your dashboard; Tempo shows them a one-click **Use host's app ID** button), or creates their own developer app.

### Where the session runs

You have two options:

**A. A relay server (works for friends anywhere).** This repo includes the relay (`relay/`, a few hundred lines of Rust). Deploy it once, free:

1. Go to [Render](https://render.com) → **New → Blueprint**, and pick this repository. `render.yaml` sets everything up.
2. Copy the service URL (e.g. `https://tempo-relay.onrender.com`) into Tempo → **Settings → Listen together → Relay server**.

The free Render tier sleeps after 15 minutes of inactivity, so the first connection of the day takes about a minute. Any host that runs Docker also works: `docker build -t tempo-relay relay/ && docker run -p 8080:8080 tempo-relay` (put HTTPS in front of it). Invite links look like `https://your-relay/join/K7Q2MX`. That page opens Tempo through a `tempo://` link, or offers the download if your friend doesn't have it yet.

**B. This computer (no server).** Tempo runs the relay itself on port 43118. The link works for people on your Wi-Fi. For friends elsewhere, forward TCP port 43118 on your router to your PC and replace the local IP in the link with your public IP. Windows Firewall asks for permission the first time.

## Build from source

Prerequisites: [Rust](https://rustup.rs) (stable, 1.90+), Node.js 18+ (only for the Tauri CLI), and the Microsoft C++ Build Tools.

```bash
npm install
npm run dev      # run in development
npm run build    # installer → src-tauri/target/release/bundle/{nsis,msi}/
```

Tests: `cd src-tauri && cargo test` (audio PCM encoding, HLS parsing, mixes) and `cd relay && cargo test` (session routing).

## Project layout

```
ui/                     Web UI (plain HTML/CSS/JS, no build step)
  app.js                Views, mixes, settings, player bar, Listen together panel
  player.js             Unified queue: Rust engine and Spotify Connect, with follow mode for guests
  group.js              Session client: relay clock sync, host publishing, guest drift correction
src-tauri/src/
  audio/                Bit-perfect engine: symphonia decode → ring buffer → WASAPI exclusive / cpal
  spotify.rs            Web API + Spotify Connect control (2026 Development Mode endpoints)
  soundcloud.rs, hls.rs SoundCloud API, original files, HLS streams
  mixes.rs              Cross-service playlists
  group.rs              tempo:// invite links, in-app relay
  library.rs            Local library: scanning, tags, cover art
relay/                  Listen together relay (axum WebSockets): standalone binary + library
render.yaml             One-click relay deploy
```

## Known limitations

- **Spotify** needs Premium (owner and listeners) and the Spotify app open on a device. It can't be bit-perfect *through Tempo*, because the Spotify app does the decoding.
- **Listen together** matches local files by title and artist. Unusual titles, or a different version of a song, can occasionally match wrong.
- The Windows exclusive-mode backend sits behind the `exclusive` cargo feature. If it ever fails to build after a dependency update, set `default = []` under `[features]` in `src-tauri/Cargo.toml` to fall back to shared mode with high-quality resampling.
- No gapless playback between tracks yet.
