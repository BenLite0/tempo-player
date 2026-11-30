# Tempo

A Windows desktop music player, written in Rust, that puts **Spotify**, **SoundCloud** and **your own music files** into one library and one queue. You can build **mixes** that combine all three and shuffle across them, and use **Listen together** to send friends a link that keeps everyone's playback in sync.

Built with [Tauri 2](https://tauri.app): a Rust backend with a lightweight web UI. The installer is about 10 MB.

## Getting the installer

Every push to `main` builds the installer on GitHub Actions:

1. Open the repo's **Actions** tab, then click the latest **Build** run.
2. Under **Artifacts**, download **Tempo-Windows**. It contains `Tempo_x.y.z_x64-setup.exe` (recommended), an `.msi`, and `Tempo_x.y.z_x64_portable.zip` (no install, see below).

To publish a proper release, push a version tag (`git tag v0.1.0 && git push --tags`) or publish a release on GitHub. The installers and the portable zip are attached to the release automatically.

> Windows SmartScreen may warn that the installer is from an unknown publisher, because it isn't code-signed. Click **More info → Run anyway**.

## Portable version

`Tempo_x.y.z_x64_portable.zip` runs without installing. Unzip it anywhere (a USB stick works) and run `TempoPlayer.exe`.

The zip includes a file named `portable` next to the exe. When that file is there, Tempo keeps everything in a `TempoData` folder beside the exe instead of the user profile: settings, library list, mixes, cover art, cache, the embedded browser's profile (in-app Spotify, SoundCloud sign-in) and a `Library` folder for imported music. Logins are kept in `TempoData\data\login-*.bin`, encrypted with Windows DPAPI. They never touch the Windows Credential Manager.

- **Moving it:** if the folder lands on a different drive letter or path, Tempo updates the saved library, watched folders and mixes on the next start. Tracks inside the portable folder keep the same identity, so mixes stay intact.
- **Another PC or Windows account:** everything comes along except the logins. DPAPI ties them to the account that saved them, so you just sign in again. This is deliberate: a copied folder can't be used to get into your accounts.
- **Outside the folder:** Tempo still registers itself for `tempo://` invite links, which then open the copy that ran most recently.
- Delete the `portable` file to switch that copy to normal per-user storage. Only one copy of Tempo runs at a time.

Any build turns portable when you put an empty `portable` file next to `TempoPlayer.exe`, including the one in `src-tauri/target/release`.

## Browsing artists and albums

Artist and album names are links everywhere: in song lists, on album pages and in the player bar.
- **Spotify artist:** popular songs plus their albums, singles and compilations. Spotify removed "top tracks" for apps like Tempo in 2026, so Popular comes from Spotify's search, which ranks by popularity. **Spotify album:** every track, playable and mixable.
- **SoundCloud artist:** their uploads (newest first), albums and playlists; in website mode also a **Popular** tab.
- **Your music:** an artist's songs and albums from your library, and full album track lists in disc/track order.

**Back** (top left, Alt+← or the mouse's back button) returns to where you were.

## Autoplay

With **∞** on (player bar, on by default), Tempo adds up to 20 similar songs when the last song in the queue starts, so the music carries on. Songs added this way are tagged *Autoplay* in the queue.
- **SoundCloud:** SoundCloud's related tracks.
- **Spotify:** Spotify removed recommendations for apps like Tempo, so autoplay uses the current artists' popular songs plus a random slice of songs in their genres (via search).
- **Your music:** more by the same artists, plus a few others from your library.

It skips songs you've recently played and is off while you're listening along to someone else (the host's queue decides).

## Quality: what "best available" means for each source

| Source | Best quality available | How Tempo plays it |
|---|---|---|
| **Spotify** | **Lossless FLAC up to 24-bit/44.1 kHz** (Premium) | Your choice in **Settings → Spotify playback**. **Use the Spotify app** (default, lossless): Spotify's lossless stream is DRM-protected and only Spotify's own app can decode it, so Tempo is the remote and the Spotify app plays the audio; set its **Audio quality → Lossless**. **Play inside Tempo**: Tempo becomes a Spotify device itself through Spotify's Web Playback SDK, so the Spotify app isn't needed, at Spotify's web quality (not lossless). |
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

Spotify only lets a personal (Development Mode) developer app sign in **5 accounts**, and the app owner needs **Premium**. So **everyone connects with their own free developer app**. Tempo has a step-by-step guide for it: **Settings → Spotify → Set up step by step** (also offered when you click *Connect Spotify* in the sidebar, and to friends who join a Listen together session without Spotify). It takes about 2 minutes:

1. Open <https://developer.spotify.com/dashboard> and click **Create app**.
2. Name it anything, add the Redirect URI `http://127.0.0.1:43117/spotify/callback`, tick **Web API** and **Web Playback SDK**, and save. The guide has copy buttons for each field.
3. Copy the app's **Client ID** into Tempo, then click **Connect** and approve in your browser.

If you'd rather share one app, the owner can add up to 5 friends' Spotify emails under **User Management**; friends in a session see a *Use host's app ID* button for that.

**Spotify playback** (Settings → Spotify):
- **Use the Spotify app**: lossless. Keep the Spotify desktop app open with **Audio quality → Lossless**. Any Spotify Connect device (phone, speaker) works too; pick it from the speaker menu in the player bar.
- **Play inside Tempo**: no Spotify app needed; Spotify's web quality. It relies on the Widevine DRM that ships with Windows' WebView2 (Edge). Spotify doesn't officially list desktop apps as supported, so if your PC can't play protected audio, Tempo tells you and you can switch back. If you connected Spotify with an older version of Tempo, reconnect once to grant the extra permission.

Premium is required either way: Spotify only allows playback control and in-app playback for Premium accounts.

Tokens are stored in Windows Credential Manager.

### Playlists you follow

Spotify only lets apps like Tempo see the songs in playlists **you own or collaborate on**. Playlists you follow (someone else's, or Spotify's own like Discover Weekly) show **Play on Spotify** and **Shuffle** instead of a song list: Spotify plays the playlist and Tempo follows along (now playing, skip, seek, Listen together). To use their songs in a mix, copy the playlist in the Spotify app (**⋯ → Add to other playlist → New playlist**); the copy is yours, so Tempo can list it.

## Connecting SoundCloud

SoundCloud only issues API keys to **Artist Pro** accounts, so **one** person (you) makes an app and everyone else uses it through your relay. Friends never see your keys.

**You (the app owner):**
1. Register an app at <https://developers.soundcloud.com/docs/api/register-app> with the Redirect URI `http://127.0.0.1:43117/soundcloud/callback`.
2. Put its keys on your relay as `SOUNDCLOUD_CLIENT_ID` and `SOUNDCLOUD_CLIENT_SECRET` (Render asks for them when you deploy; see *Where the session runs*).
3. In Tempo, open **Settings → SoundCloud → Your own SoundCloud app**, paste the same keys, and click **Connect SoundCloud** to see your own likes and playlists.

**Your friends:** in Tempo, open **Settings → SoundCloud → Share SoundCloud with friends**, paste your relay's `ADMIN_KEY` (Render generates it; find it in the service's **Environment** tab), type a friend's name and click **Create invite**. Send them the link. When they open it, Tempo:
- can **search and play** SoundCloud right away, with no sign-in, and
- offers **Sign in to your SoundCloud** so they see their own likes and playlists. Their login goes through SoundCloud's normal page; your relay only adds the app secret to finish it.

How it works: SoundCloud's keys identify the *app*, not the listener. Your relay holds them, checks the friend's invite, and answers on its behalf; the audio itself downloads straight from SoundCloud. Each invite is limited to `KEY_DAILY_LIMIT` plays a day (default 1000) so nobody can use up the app's shared allowance of 15,000 plays a day. To cancel an invite, add its id (shown when you create it) to `REVOKED_KEYS` on the relay; to cancel all of them, change `ADMIN_KEY`.

In a **Listen together** session, everyone can play and search SoundCloud through the relay even without an invite.

### Website mode (unofficial, opt-in)

**Settings → SoundCloud → How Tempo connects → Website mode** lets anyone use SoundCloud in Tempo with just their SoundCloud login: no keys, no invite, no relay. Tempo then talks to SoundCloud the way the soundcloud.com website does:

- it uses the website's own public Client ID, read from soundcloud.com's script files (and re-read automatically when SoundCloud changes it);
- **Sign in with SoundCloud** opens SoundCloud's normal sign-in page in a Tempo window. You sign in there; Tempo saves the site's login in Windows Credential Manager and renews it quietly when it expires. If the window doesn't work, you can paste the `oauth_token` cookie from soundcloud.com instead.
- You get your likes, uploads, playlists (including SoundCloud's mixes made for you) and search. Streams are AAC (160 kbps when your account gets it); copy-protected label releases are marked and only play on soundcloud.com; Go+ previews are marked.

**Be aware:** this is against SoundCloud's API terms. It can stop working whenever SoundCloud changes their website, and SoundCloud could act on accounts that use it. Each person chooses it for themselves; it's off unless turned on. Streams are never saved. The approach follows [Cumulus](https://github.com/Pvff13/cumulus) (MIT), a SoundCloud player that works this way.

Website mode works with Listen together too: friends using it hear SoundCloud songs through their own sign-in.

## Listen together

Click the people icon in the player bar, then **Start session**, and send the invite link. Friends click it, Tempo opens, and they hear what you're playing at the same moment you do. You stay in control. They can add songs to your queue unless you turn that off.

**How the sync works.** Everyone connects to a small *relay* server. You (the host) publish what's playing, whether it's paused, and the position, all stamped with the relay's clock. Each listener measures their offset from that clock (ping/pong, keeping the fastest round trip), works out where you are *right now*, starts the same song from that point, and keeps correcting drift. Local files and SoundCloud stay within about 0.35 s. Spotify, which is slower to control, stays within about 1.5 s.

**What each listener plays.** Every listener plays on their own accounts. Nobody's audio is streamed to anyone else.

| You're playing | Your friend hears it from |
|---|---|
| A Spotify song | Their Spotify, in their Spotify app or inside their Tempo (they need Premium and their own Spotify connection; the guide walks them through it) |
| A SoundCloud song | Their Tempo, through your relay's SoundCloud (nothing for them to set up) |
| One of your local files | Their own copy if their library has the same song; otherwise a Spotify, then SoundCloud, match |

Anyone in the session can search Spotify (if they've connected it) and SoundCloud (through the relay) and add songs to the shared queue, and the queue mixes both freely. A friend without Spotify still hears Spotify songs when the same song is on SoundCloud: Tempo matches it there.

**Spotify for your friends.** Each friend connects their own Spotify through the setup guide (it opens from the Listen together panel when they join). That avoids the 5-account limit entirely. Alternatively they can use your Client ID if you add their Spotify email under User Management.

### Where the session runs

You have two options:

**A. A relay server (works for friends anywhere).** This repo includes the relay (`relay/`, a few hundred lines of Rust). Deploy it once, free:

1. Go to [Render](https://render.com) → **New → Blueprint**, and pick this repository. `render.yaml` sets everything up.
2. When Render asks for `SOUNDCLOUD_CLIENT_ID` and `SOUNDCLOUD_CLIENT_SECRET`, paste your SoundCloud app's keys (or leave them empty for now and add them later under the service's **Environment** tab). The relay only lets people who are currently in a session use them, and only for search and playback.
3. Copy the service URL (e.g. `https://tempo-relay.onrender.com`) into Tempo → **Settings → Listen together → Relay server**.

The free Render tier sleeps after 15 minutes of inactivity, so the first connection of the day takes about a minute. Any host that runs Docker also works: `docker build -t tempo-relay relay/ && docker run -p 8080:8080 tempo-relay` (put HTTPS in front of it). Invite links look like `https://your-relay/join/K7Q2MX`. That page opens Tempo through a `tempo://` link, or offers the download if your friend doesn't have it yet.

**B. This computer (no server).** Tempo runs the relay itself on port 43118, and lends guests the SoundCloud keys from your Settings the same way. The link works for people on your Wi-Fi. For friends elsewhere, forward TCP port 43118 on your router to your PC and replace the local IP in the link with your public IP. Windows Firewall asks for permission the first time.

## Build from source

Prerequisites: [Rust](https://rustup.rs) (stable, 1.90+), Node.js 18+ (only for the Tauri CLI), and the Microsoft C++ Build Tools.

```bash
npm install
npm run dev      # run in development
npm run build    # installer → src-tauri/target/release/bundle/{nsis,msi}/
```

Tests: `cd src-tauri && cargo test` (audio PCM encoding, HLS parsing, mixes, portable paths and encrypted logins) and `cd relay && cargo test` (session routing).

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
  portable.rs           Portable mode: TempoData folder, moved-folder fix-up, DPAPI-encrypted logins
packaging/              Readme shipped in the portable zip
relay/                  Listen together relay (axum WebSockets): standalone binary + library
render.yaml             One-click relay deploy
```

## Known limitations

- **Spotify** needs Premium (owner and listeners) and the Spotify app open on a device. It can't be bit-perfect *through Tempo*, because the Spotify app does the decoding.
- **Listen together** matches local files by title and artist. Unusual titles, or a different version of a song, can occasionally match wrong.
- The Windows exclusive-mode backend sits behind the `exclusive` cargo feature. If it ever fails to build after a dependency update, set `default = []` under `[features]` in `src-tauri/Cargo.toml` to fall back to shared mode with high-quality resampling.
- No gapless playback between tracks yet.
