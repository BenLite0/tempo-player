# Tempo

A desktop music player for Windows, macOS and Linux, written in Rust, that puts **Spotify**, **SoundCloud** and **your own music files** into one library and one queue. You can build **mixes** that combine all three and shuffle across them, and use **Listen together** to send friends a link that keeps everyone's playback in sync.

Built with [Tauri 2](https://tauri.app): a Rust backend with a lightweight web UI. The installer is about 10 MB.

## Downloads

Every push to `main` builds all three platforms on GitHub Actions. Open the repo's **Actions** tab, click the latest **Build** run, and download from **Artifacts**:

| Artifact | Files | Use |
|---|---|---|
| **Tempo-Windows** | `Tempo_x.y.z_x64-setup.exe` | Installer (recommended). `.msi` is the same app for MSI deployments. |
| | `Tempo_x.y.z_x64_portable.zip` | No install, see [Portable version](#portable-version). |
| **Tempo-macOS** | `Tempo_x.y.z_universal.dmg` | Open, drag Tempo to Applications. One app for Apple Silicon and Intel, macOS 11+. |
| | `Tempo_x.y.z_universal_macOS.zip` | The same app zipped, if you'd rather not use the disk image. |
| **Tempo-Linux** | `Tempo_x.y.z_amd64.AppImage` | Runs on most distros without installing: `chmod +x` it, then run it. |
| | `Tempo_x.y.z_amd64.deb` | Debian, Ubuntu, Mint, Pop!_OS: `sudo apt install ./Tempo_*.deb` |
| | `Tempo-x.y.z-1.x86_64.rpm` | Fedora, openSUSE: `sudo dnf install ./Tempo-*.rpm` |

**Releases publish themselves.** Bump the version (in `src-tauri/tauri.conf.json`, `package.json` and both `Cargo.toml` files), update `RELEASE_NOTES.md`, and push to `main`. Once every platform has built, the **Publish the release** job creates the `v<version>` tag and release with this build's files and `RELEASE_NOTES.md` as the description, and updates the Homebrew tap. Pushes that keep the same version are just builds. Drafting a release by hand on GitHub still works too: a small job then attaches the files from the latest build of that commit without rebuilding (build files are kept for 14 days).

**Homebrew (macOS):** `brew tap benlite0/tempo` then `brew install --cask tempo` installs the same universal app from the [tap](https://github.com/BenLite0/homebrew-tempo); `brew upgrade` picks up new releases. The tap updates itself when a release is published (the release job needs a `HOMEBREW_TAP_TOKEN` secret that can push to `homebrew-tempo`).

None of the builds are code-signed yet, so each system warns the first time:

- **Windows:** SmartScreen says the publisher is unknown. Click **More info → Run anyway**.
- **macOS:** "Apple could not verify Tempo is free of malware." Click **Done**, then open **System Settings → Privacy & Security**, scroll down and click **Open Anyway** next to Tempo. (Or in Terminal: `xattr -dr com.apple.quarantine /Applications/Tempo.app`.) Removing the warning for good needs an Apple Developer account ($99/year) to notarize the app.
- **Linux:** no warning. For the AppImage, some distros need `libfuse2` (`sudo apt install libfuse2`).

### What differs between platforms

| | Windows | macOS | Linux |
|---|---|---|---|
| Bit-perfect lossless | WASAPI exclusive | Switches the device to each track's sample rate | Native rate; choose a `hw:` device for a mixer-free path |
| Spotify: use the Spotify app | ✓ | ✓ | ✓ |
| Spotify: play inside Tempo | ✓ | Experimental | Not available (no Widevine in WebKitGTK) |
| Logins stored in | Credential Manager | Keychain | Secret Service keyring (GNOME Keyring, KWallet) |
| Portable version | ✓ | Not needed: the app is self-contained | AppImage |

Everything else, including SoundCloud, mixes, local files, autoplay and Listen together, works the same on all three, and people on different systems can listen together.

## Media keys

Tempo shows up in the system's media controls: Windows' volume pop-up and lock screen, macOS's Now Playing, and MPRIS on Linux. The play/pause, next and previous keys work like other players. On Windows the keys go to whichever player Windows picks, usually the last one that played. **Settings → Playback → Media keys always control Tempo** makes Tempo take them while it's open, so browsers and other apps don't get them.

## Colour themes

**Settings → Appearance** switches between six themes: **Ember dark** (the original), **Ember light**, **Blossom light** and **Blossom dark** (from the [d8e2dc · ffffff · ffcad4 · f4acb7 · 9d8189](https://coolors.co/palette/d8e2dc-ffffff-ffcad4-f4acb7-9d8189) palette), and **Liquid Glass** in dark and light versions, inspired by macOS: the blurred artwork of what's playing fills the window, and the sidebar, side panels, player and cards float over it as frosted glass, with lists scrolling on under the player. The change applies right away.

Tempo draws its own title bar in the theme's colours, with minimize, maximize and close on Windows and Linux (drag it to move the window, double-click it to maximize); on macOS the usual traffic lights sit on it. **Use the system's title bar** in the same section switches back to the system's own after a restart, for example on Linux tiling window managers.

Drag the inner edge of the sidebar, or of the queue, history or Listen together panel (they share one width), to make it wider or narrower; double-click the edge for the usual width. Tempo remembers the widths, and always leaves the song list enough room for its columns.

## Updates

Tempo checks for a new version a little after it starts and every few hours (turn this off in **Settings → Updates**, which also has a **Check for updates** button). When there is one, a card shows what's new with **Update and restart**: Tempo downloads the new version, installs it and reopens where you were. **Later** hides it until the next version.

This works for the Windows installer and MSI, the macOS app (including Homebrew installs), and the Linux AppImage, .deb and .rpm (the .deb and .rpm ask for your password, as installing a package does). The portable Windows copy updates itself too: it downloads the new portable zip, checks its signature, swaps in the new `TempoPlayer.exe` and restarts, leaving `TempoData` as it is. (Versions before 0.1.10 can't do this yet; update those by unzipping the new zip over the old folder.)

Updates come from this repository's newest release (`latest.json`), and Tempo only installs files signed with the project's update key, so nobody else can push an update to your copy. Releases are signed in CI with the `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` secrets; the matching public key is in `src-tauri/tauri.conf.json`. Builds without those secrets (forks, pull requests) work but can't be offered as updates.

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
- **Spotify artist:** popular songs plus their newest 10 albums and 10 singles; **More albums**, **More singles and EPs** and **Show compilations** load further ones (Spotify allows only about 110 artist and album requests a day, so the page opens with three). Spotify removed "top tracks" for apps like Tempo in 2026, so Popular comes from Spotify's search, which ranks by popularity. **Spotify album:** every track, playable and mixable.
- **SoundCloud artist:** their uploads (newest first), albums and playlists; in website mode also a **Popular** tab. **Likes** and **Reposts** show the songs the artist has liked and reposted (both are public on SoundCloud), one of the best ways into underground music.
- **Your music:** an artist's songs and albums from your library, and full album track lists in disc/track order.

**Back** (top left, Alt+← or the mouse's back button) returns to where you were.

## Autoplay

With **∞** on (player bar, on by default), Tempo adds up to 20 similar songs when the last song in the queue starts, so the music carries on. Songs added this way are tagged *Autoplay* in the queue.
- **SoundCloud:** SoundCloud's related tracks.
- **Spotify:** Spotify removed recommendations for apps like Tempo, so autoplay uses the current artists' popular songs plus a random slice of songs in their genres (via search).
- **Your music:** more by the same artists, plus a few others from your library.

It skips songs you've recently played and is off while you're listening along to someone else (the host's queue decides).

## The queue

The queue button (bottom right) shows what's playing and what's next. Drag songs by their row to reorder them, the bin icon removes one, double-click plays one now, and **Clear** empties what's coming up. In Listen together, listeners see the session's queue here instead.

## Listening time

The bottom of **Settings** shows how long you've listened on this computer: total minutes, then Spotify, SoundCloud and your own files, with a bar for the split. Only time actually playing counts (not paused or loading), including what you hear in Listen together. It's kept in `stats.json` in Tempo's data folder; **Reset** starts it again from zero.

## Same song, other service

If you've connected both Spotify and SoundCloud, Tempo can treat them as backups for each other (**Settings → Playback**):

- **If a song won't play, play it from your other service** (on by default). When Spotify can't play a song (the app is closed, it's rate-limited) or a SoundCloud stream fails, Tempo plays the same recording from the other service, from where it stopped, and says so. Your own files that went missing work the same way.
- **DRM-protected SoundCloud songs** (label releases that only play on soundcloud.com) are marked **Via Spotify** and play from Spotify's copy of the same recording, if Spotify has it, while that first option is on. Otherwise Tempo says Spotify doesn't have that recording and moves on. Without Spotify connected, they stay greyed out.
- **Play SoundCloud songs from Spotify when it has the same recording** (off by default). Spotify's stream is better than SoundCloud's 160 kbps AAC, and lossless in the Spotify app. If the Spotify copy fails, Tempo goes back to SoundCloud.

Tempo switches only when it's certain it's the same recording, because a wrong version is worse than a skipped song. For a fallback, that means the same ISRC code (the ID labels give each recording), or the exact same title and artist, a length within 3 seconds, and no remix, sped-up, slowed, live, cover or other version in the title. Two different ISRCs never count as a match, even though they're sometimes the same audio, because remasters and clean edits get their own codes too. The quality switch is stricter: only matching ISRCs, which SoundCloud has for official label uploads. Remixes, edits and an artist's own lossless file always stay on SoundCloud. **Add to mix** adds the song you chose, not its stand-in.

## Play counts

SoundCloud songs show how many times they've been played on SoundCloud (▸ 1.2M) next to their quality. Spotify doesn't give apps play counts (its Web API never has), and since February 2026 it doesn't give new developer apps its popularity score either, so Spotify songs show none.

## Picking up where you left off

Close Tempo mid-song and it reopens with the same song, paused at the same spot (if the song was playing through the Spotify app, Tempo pauses it there as it closes), with the rest of your queue and your shuffle and repeat settings. Press play to continue. This is saved as you listen (`resume.json` in Tempo's data folder). Your own files that have since left your library are dropped from the queue. A Spotify playlist that was playing as a whole (one Tempo can't list) comes back as just the song that was on.

## Playlists

Your Spotify and SoundCloud playlists open from **Playlists** under each service in the sidebar, as a grid, so a long list of playlists no longer stretches the sidebar. Spotify's grid is split into your own playlists and ones saved from others (those play as a whole on Spotify, since Spotify doesn't share their song lists with apps).

**Playlist order / Recently added** at the top of a playlist or mix switches to newest additions first (Tempo loads the whole list first). Spotify says when each song was added and mixes remember it; SoundCloud doesn't share dates, but it adds songs to the end of a playlist, so its playlists go last song first. Songs added to a mix before Tempo 0.1.18 have no date and sit at the bottom, in reverse order.

**Adding to your playlists.** The add-to-mix button (on a song, in the player bar, and **Add all to mix**) also lists your own Spotify playlists (and ones you collaborate on) when there are Spotify songs to add, and your own SoundCloud playlists when there are SoundCloud songs. Only a service's own songs can go in its playlists, so a mixed selection adds the ones that fit and says how many it skipped. SoundCloud skips songs already in the playlist (and holds up to 500); Spotify adds them as asked, as its own app does. If you connected Spotify before Tempo 0.1.18, sign in again (**Settings → Spotify**) to let Tempo add to your playlists.

## Genres

**Discover → Genres** lists the genres of the artists you follow (how many of them have each; filled in as Release Radar looks them up in the background), then well-known genres, with a search box for MusicBrainz's ~2,000 genres (any tag works too). A genre's page has three tabs:

- **Artists**: described below.
- **Albums**: albums and EPs tagged with the genre on MusicBrainz, most listened first (ListenBrainz), or by best match. Cover art from the Cover Art Archive. Click one to open it on Spotify; if it isn't there, its artist opens on SoundCloud.
- **Songs**: the most played songs of the genre's best-matching artists (three each, ranked by ListenBrainz listens), then songs tagged with the genre. Each song is found on your Spotify, SoundCloud or own music the same way Listen together matches songs, one at a time; ones Tempo can't find are greyed out. For very prolific artists the top songs come from a sample of their recordings.

Albums and songs for a genre are saved for a week. Building a Songs tab the first time takes about ten seconds (MusicBrainz allows one request a second).

Artist pages show the artist's genres and tags as chips under their name, from [MusicBrainz](https://musicbrainz.org). Tempo finds the right artist there through the Spotify and SoundCloud links MusicBrainz keeps for artists, or an exact, unambiguous name. Click a tag to see artists with that tag:

- **Best match** (default): how many MusicBrainz users gave the artist that tag, so the artists most associated with the genre come first.
- **Most listeners**: ordered by ListenBrainz listener counts, fetched for the whole page in one request.
- **SoundCloud followers**: filled in slowly in the background.

Pictures (the artist's Spotify photo when MusicBrainz links them to Spotify, else their SoundCloud avatar) and SoundCloud follower counts are added in the background, one artist about every four seconds, pausing whenever SoundCloud asks Tempo to slow down so playback is never affected. Each artist is looked up once and remembered for a month.

Click an artist to open their Spotify page (or SoundCloud page if that's what you use). Artists who only exist on SoundCloud often aren't in MusicBrainz, so their pages may show no tags. Everything is cached in `genres.json`; MusicBrainz and ListenBrainz each get at most one request a second. Genres and tags are from MusicBrainz under CC BY-NC-SA 3.0.

## Discord status

With the Discord desktop app running on the same computer, Tempo shows what you're playing as your Discord status, the way Spotify does: the song and artist, album art, a progress bar, and an **Open on Spotify / SoundCloud** button. Pausing clears it. There's no Discord login: Tempo talks only to the Discord app on your computer, and starts showing your status when Discord starts, even if Tempo was opened first.

**Settings → Discord** turns it off, chooses whether your status line shows the song's title or "Listening to Tempo", shows your total listening time when people hover the Tempo logo, leaves Spotify songs to Spotify's own status (turn this on if your Spotify account is connected to Discord, so they don't show twice), and can leave your own files out.

While you're in a Listen together session, your status also has a **Listen along** button: friends click it on your Discord profile to open the session's invite page, which opens Tempo and joins (or offers the download). Anyone who can see your Discord status can use it. It needs a relay server, since links to a session on your own computer only work on your Wi-Fi, and Discord doesn't show you your own buttons. **Settings → Discord** turns it off.

## Release Radar

**Discover → Release Radar** shows what the artists you follow have put out lately, and what's coming:

- **Out now:** the last 8 weeks of releases, grouped by week, from three places:
  - **ListenBrainz** (purple dot): its list of fresh releases (MusicBrainz data, free, no account), matched to everyone you follow on Spotify and SoundCloud. It costs no Spotify requests, but volunteers add these, so it misses some, mostly singles from smaller artists. Clicking one finds it on Spotify (one search) or SoundCloud and opens it.
  - **Spotify** (green dot): albums, EPs and singles from the artists you follow, asked artist by artist. Only when you press **Check Spotify** (longest-unchecked artists first, about one request each, at most 50 a day; press it again later to carry on), or by itself in the background if you turn on **Settings → Spotify → Release Radar checks Spotify by itself**. Spotify has no "new from who I follow" list for apps like Tempo, and its artist and album requests have a small allowance of their own (about 110 a day; both Spotify lockouts came right after that many), so this used to be what locked Tempo out. Release Radar and genre pictures stop once Tempo has made 60 artist and album requests in a day, leaving the rest for the pages you open.
  - **SoundCloud** (orange dot): new uploads (songs, plus albums and EPs in website mode) from the people you follow. Reposts aren't included.

  A release more than one of them found shows once. **Include features** adds songs where the artists are featured and compilations they're on.
- **Coming soon:** upcoming albums, EPs and singles with a countdown, up to 90 days ahead, from ListenBrainz's list of fresh releases (MusicBrainz data, free, no account). Volunteers add these, so big announced albums usually show up and smaller artists often don't; everything appears under Out now once it's released. Once an upcoming album is out on Spotify or SoundCloud, its countdown card is replaced by the playable one.
- **New** marks what turned up since you last opened Release Radar. Tempo doesn't load the songs on Spotify releases (that's a request per release), so it can't tell which ones you've played; SoundCloud uploads say "Played" once you have. Click a SoundCloud upload to play it, or a release to open it.

Tempo checks ListenBrainz and SoundCloud in the background a few times a day. Checking Spotify (by the button, or by itself if you turned that on) looks at each artist's singles, and at their albums every five days, as albums are rarer and usually follow a single. Spotify gives development apps like Tempo a daily allowance of requests that it doesn't publish, shared by all the developer apps on your Spotify account, and using it up locks Tempo out for about a day. So all background Spotify requests (Release Radar and genre page pictures together) go out at most one every 12 seconds and at most 50 a day, pause once Tempo has made 250 requests in a day, and stop entirely while Spotify has asked Tempo to wait. Releases appear as they're found; **Check now** looks at ListenBrainz and SoundCloud again (and, with Spotify checking by itself on, starts a new round). Playing a song through the Spotify app costs a few requests too, since Tempo has to ask Spotify what it's doing: once as it starts, every 2 minutes while it plays, once just before it ends, and while paused a few times over 5 minutes before it stops asking (pressing play or coming back to Tempo's window asks again). Played inside Tempo, the player tells Tempo itself, so that costs nothing. Tempo also keeps what it has asked Spotify: artist and album pages for a few hours, Liked Songs and playlists (opening one again asks only for its first page, and reuses the rest if that's unchanged), the artists you follow, and which Spotify song has a recording's ISRC (for weeks). Spotify doesn't say how big its allowance is, and it isn't simply a number a day: one lockout came after about 1,270 requests, the next after about 400. Both came after about 110 artist and album requests, which have a small allowance of their own (0.1.19 confirmed it: with those refused, everything else kept working). **Settings → Spotify** counts them separately. when Spotify refuses one of them for a long while, only artist and album pages, Release Radar's Spotify check and genre pictures wait. Everything else carries on, and if Spotify refuses that too, everything waits. **Settings → Spotify** shows how many requests Tempo made in the last 24 hours, and `spotify-requests.log` in Tempo's cache folder lists them. Matching followed artists to upcoming releases looks each artist up on MusicBrainz once (saved for a month), in the same one-request-a-second queue as genre tags. Everything is saved in `radar.json`. Spotify's own countdown pages and pre-saves aren't available to apps like Tempo.

## Following artists

Artist pages have a **Follow** button for both Spotify and SoundCloud, and the sidebar lists who you follow under **Following**, for each service. Click an artist there to open their page. Spotify logins from before this feature need one reconnect (Settings → Spotify) so Tempo is allowed to follow for you.

## Liking songs

The **Add to mix** button next to the song in the player bar puts the playing song (from any source, your own files included) into a mix or a new one. The ♡ beside it saves the playing song to your account: **Liked Songs** for Spotify, your **likes** for SoundCloud. It fills in when the song is already liked; click again to remove it.

Every song in a list (search, artist pages, playlists, albums, mixes) has the same ♡ beside its time: hover a row to see it, and it stays filled once the song is liked. Songs in your Liked Songs and SoundCloud likes show filled; elsewhere Tempo only knows a song is liked once you've liked it in Tempo or played it, since checking every row would cost a request per song.

- **Spotify:** if you connected Spotify before this version, reconnect once (Settings → Spotify → Disconnect, then Connect) so Tempo is allowed to save to your library. Tempo uses Spotify's current library endpoints (`/me/library`).
- **SoundCloud:** needs you signed in to your own SoundCloud account (official sign-in or website mode). With only a friend's invite and no sign-in, there's no account to save to.
- Your own files have no heart; they're already yours.

With both Spotify and SoundCloud connected, **Your music → All likes** shows everything you've liked on both in one list, newest like first, with a song you've liked on both shown once. With SoundCloud's official sign-in, which doesn't say when you liked something, the two services take turns instead. Pages load from each service as you scroll, so it costs no more requests than opening both lists.

## Opening an album from its cover

Click a song's cover art in the player bar, the queue or History to open the album it's from: Spotify's album page, the album in your own music, or, for a SoundCloud song, the SoundCloud album it's on (remembered when you played it from that album; otherwise Tempo asks SoundCloud once). Covers that can do this light up when you point at them.

## History

**History** (the clock button next to the queue, bottom right) opens a panel listing every song you listened to for at least 30 seconds (or half of a very short song), from Spotify, SoundCloud and your own files, newest first, with when you played it. It counts what you hear in Listen together sessions too. Double-click a song to play from there; hover a song to add it to the queue or remove it; **Clear** empties it. The panel shows the latest 200. The last 1,000 plays are kept in `history.json` in Tempo's data folder (`TempoData\data` in the portable version).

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
- Or use the add-to-mix button on a single song. The same button also offers your Spotify and SoundCloud playlists (see [Playlists](#playlists)).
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
- **Play inside Tempo**: no Spotify app needed; Spotify's web quality. It relies on the Widevine DRM that ships with Windows' WebView2 (Edge). On macOS it's experimental (it depends on what Apple's WebKit allows), and on Linux it isn't offered. Spotify doesn't officially list desktop apps as supported, so if your PC can't play protected audio, Tempo tells you and you can switch back. If you connected Spotify with an older version of Tempo, reconnect once to grant the extra permission.

Premium is required either way: Spotify only allows playback control and in-app playback for Premium accounts.

Tokens are stored in the system's password store: Credential Manager on Windows, Keychain on macOS, the Secret Service keyring on Linux. (If no keyring is running on Linux, they go in a file only your user can read.)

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

### Volume normalization

Spotify evens out loudness on its own; SoundCloud doesn't, so uploads range from barely audible to clipping-loud. Tempo normalizes SoundCloud the way Spotify does, to the same levels (**Settings → SoundCloud → Volume normalization**): **Quiet** −19 LUFS, **Normal** −14 LUFS (default, Spotify's default too), **Loud** −11 LUFS, or **Off**. Pick the one that matches Spotify's *Settings → Playback → Volume level* and the two sources play at about the same volume.

- The first time a track plays, Tempo measures its opening seconds before it starts (a few hundredths of a second) and the whole track in the background (ITU-R BS.1770, the standard Spotify uses). The result is saved, so later plays start at the exact level right away.
- Loud tracks are turned down. On Quiet and Normal, quiet tracks are turned up only as far as their peaks allow (kept 1 dB below full scale). On **Loud**, like Spotify's Loud, they're turned all the way up and a limiter catches the peaks. Changes glide over about half a second rather than jumping.
- **Fine-tune** (−6 to +6 dB) moves the level if SoundCloud still sounds quieter or louder than Spotify to you; turning it up also switches the limiter on. If Spotify sounds much louder, check its **Normalize volume** setting: with it off, Spotify plays songs at their mastered loudness, which is often well above −14 LUFS.
- It applies to streams and to artists' original files. Normalized audio isn't bit-perfect, so originals lose the *Bit-perfect* badge while it's on; set it to **Off** if you'd rather have untouched originals. Your own files and Spotify are never changed.

### Website mode (unofficial, opt-in)

**Settings → SoundCloud → How Tempo connects → Website mode** lets anyone use SoundCloud in Tempo with just their SoundCloud login: no keys, no invite, no relay. Tempo then talks to SoundCloud the way the soundcloud.com website does:

- it uses the website's own public Client ID, read from soundcloud.com's script files (and re-read automatically when SoundCloud changes it);
- **Sign in with SoundCloud** opens SoundCloud's normal sign-in page in a Tempo window. You sign in there; Tempo saves the site's login in the system's password store and renews it quietly when it expires. If the window doesn't work, you can paste the `oauth_token` cookie from soundcloud.com instead.
- You get your likes, uploads, playlists (including SoundCloud's mixes made for you) and search. Streams are AAC (160 kbps when your account gets it); copy-protected label releases are marked and only play on soundcloud.com; Go+ previews are marked.

**Be aware:** this is against SoundCloud's API terms. It can stop working whenever SoundCloud changes their website, and SoundCloud could act on accounts that use it. Each person chooses it for themselves; it's off unless turned on. Streams are never saved. The approach follows [Cumulus](https://github.com/Pvff13/cumulus) (MIT), a SoundCloud player that works this way.

Website mode works with Listen together too: friends using it hear SoundCloud songs through their own sign-in.

## Listen together

Click the people icon in the player bar, then **Start session**, and send the invite link. Friends click it, Tempo opens, and they hear what you're playing at the same moment you do. You stay in control. They can add songs to your queue unless you turn that off.

- **Letting listeners reorder the queue.** On by default (**Let listeners drag songs to reorder the queue** in the session panel): listeners drag songs in the queue panel just like you, and everyone sees the new order. Listeners on Tempo 0.1.18 or later get this; with an older host, only full control below allows it.
- **Letting listeners skip and seek.** Turn on **Let listeners skip, go back and seek** in the session panel. Listeners' ⏮ ⏭ and seek bar then work for everyone (and they can reorder the queue even if that's off): the request goes to your Tempo, which does it, and everyone sees who did it ("Alex skipped"). Two people pressing skip at once skip one song. While it's off, those controls are dimmed for listeners. Play/pause stays yours. This needs the updated relay (see below).
- **The queue.** Listeners' queue button shows the session's queue (what's playing and the next 25). The session panel itself is the lobby: who's there, the invite and the settings. You can drag songs in your queue to reorder them (so can listeners, with the setting above), and everyone sees the new order right away. Each song shows who added it on the right: the listener who sent it, or you (autoplay's picks show no name). Listeners see the names once both of you are on Tempo 0.1.18 or later.

**How the sync works.** Everyone connects to a small *relay* server. You (the host) publish what's playing, whether it's paused, and the position, all stamped with the relay's clock. Each listener measures their offset from that clock (ping/pong, keeping the fastest round trip), works out where you are *right now*, starts the same song from that point, and keeps correcting drift. Local files and SoundCloud stay within about 0.35 s. Spotify, which is slower to control, stays within about 1.5 s.

**What each listener plays.** Every listener plays on their own accounts. Nobody's audio is streamed to anyone else.

| You're playing | Your friend hears it from |
|---|---|
| A Spotify song | Their Spotify, in their Spotify app or inside their Tempo (they need Premium and their own Spotify connection; the guide walks them through it) |
| A SoundCloud song | Their Tempo, through your relay's SoundCloud (nothing for them to set up) |
| One of your local files | Their own copy if their library has the same song; otherwise a Spotify, then SoundCloud, match |

Anyone in the session can search Spotify (if they've connected it) and SoundCloud (through the relay) and add songs to the shared queue, and the queue mixes both freely. A friend without Spotify still hears Spotify songs when the same song is on SoundCloud: Tempo matches it there, and the reverse for SoundCloud songs. Matching uses the recording's ISRC code when both services have it. Otherwise it compares title, artist and length, and passes over sped-up, slowed, nightcore, remix, cover and live uploads unless that's what's playing. If a song fails to start on one service (the Spotify app is closed, a rate limit, a SoundCloud track blocked in their country), Tempo switches to the match on the other. The queue panel shows where each song will play from, and **Wrong song?** under what's playing tries the next-best match.

**Spotify for your friends.** Each friend connects their own Spotify through the setup guide (it opens from the Listen together panel when they join). That avoids the 5-account limit entirely. Alternatively they can use your Client ID if you add their Spotify email under User Management.

### Your picture

**Choose a picture** (in the Listen together panel, or Settings → Listen together) puts a profile picture beside your name in the session's member list; without one, people see your initial. Tempo crops it to a square and shrinks it to a small 96 × 96 JPEG (a few KB) before saving or sending it; it goes only to the people in your sessions, through the relay, and isn't kept there after you leave. It needs a relay from Tempo 0.1.14 or later (older ones simply show initials).

### Blend tastes

In a session, **Blend tastes** (in the Listen together panel) asks everyone to blend. Each person who agrees shares a snapshot of their liked songs (a few pages from Spotify and SoundCloud) and most played songs (from History): titles, artists and ids only, never files. Every participant then gets a mix called "Blend · Ben + Sam": songs you have in common first, then each person's favourites by artists you share, then everyone's favourites taking turns, 50 songs in all, each marked with whose pick it is. Songs play from each person's own services (the same matching as the session); ones that aren't on yours are left out. Blending again replaces that mix. It needs a relay from Tempo 0.1.11 or later.

### Where the session runs

You have two options:

**A. A relay server (works for friends anywhere).** This repo includes the relay (`relay/`, a few hundred lines of Rust). Deploy it once, free:

1. Go to [Render](https://render.com) → **New → Blueprint**, and pick this repository. `render.yaml` sets everything up.
2. When Render asks for `SOUNDCLOUD_CLIENT_ID` and `SOUNDCLOUD_CLIENT_SECRET`, paste your SoundCloud app's keys (or leave them empty for now and add them later under the service's **Environment** tab). The relay only lets people who are currently in a session use them, and only for search and playback.
3. Copy the service URL (e.g. `https://tempo-relay.onrender.com`) into Tempo → **Settings → Listen together → Relay server**.

**Updating the relay.** Render redeploys the relay by itself when `relay/` changes on GitHub. If yours doesn't, open the service on Render → **Manual Deploy → Deploy latest commit**. An older relay still works for everything except features newer than it (it ignores their messages).

The free Render tier sleeps after 15 minutes of inactivity, so the first connection of the day takes about a minute. Any host that runs Docker also works: `docker build -t tempo-relay relay/ && docker run -p 8080:8080 tempo-relay` (put HTTPS in front of it). Invite links look like `https://your-relay/join/K7Q2MX`. That page opens Tempo through a `tempo://` link, or offers the download if your friend doesn't have it yet.

**B. This computer (no server).** Tempo runs the relay itself on port 43118, and lends guests the SoundCloud keys from your Settings the same way. The link works for people on your Wi-Fi. For friends elsewhere, forward TCP port 43118 on your router to your PC and replace the local IP in the link with your public IP. Windows Firewall (or the macOS firewall, if it's on) asks for permission the first time.

## Build from source

Prerequisites: [Rust](https://rustup.rs) (stable, 1.90+), Node.js 18+ (only for the Tauri CLI), plus per platform:

- **Windows:** the Microsoft C++ Build Tools.
- **macOS:** Xcode Command Line Tools (`xcode-select --install`). For a universal app: `rustup target add aarch64-apple-darwin x86_64-apple-darwin` and `npm run build -- --target universal-apple-darwin`.
- **Linux (Debian/Ubuntu):** `sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev libasound2-dev libdbus-1-dev pkg-config build-essential file`

```bash
npm install
npm run dev      # run in development
npm run build    # packages for this OS → src-tauri/target/release/bundle/
```

Tests: `cd src-tauri && cargo test` (audio PCM encoding, HLS parsing, mixes, portable paths and encrypted logins, loudness measurement, history) and `cd relay && cargo test` (session routing).

## Project layout

```
ui/                     Web UI (plain HTML/CSS/JS, no build step)
  app.js                Views, mixes, settings, player bar, Listen together panel
  player.js             Unified queue: Rust engine and Spotify Connect, with follow mode for guests
  group.js              Session client: relay clock sync, host publishing, guest drift correction
src-tauri/src/
  audio/                Bit-perfect engine: symphonia decode → ring buffer → WASAPI exclusive / cpal
    loudness.rs         SoundCloud volume normalization (BS.1770 loudness, Spotify's levels)
  spotify.rs            Web API + Spotify Connect control (2026 Development Mode endpoints)
  soundcloud.rs, hls.rs SoundCloud API, original files, HLS streams
  mixes.rs              Cross-service playlists
  history.rs            Listening history
  stats.rs              Listening time per source
  group.rs              tempo:// invite links, in-app relay
  library.rs            Local library: scanning, tags, cover art
  portable.rs           Portable mode: TempoData folder, moved-folder fix-up, DPAPI-encrypted logins
packaging/              Readme shipped in the portable zip
relay/                  Listen together relay (axum WebSockets): standalone binary + library
render.yaml             One-click relay deploy
```

## Known limitations

- **Spotify** needs Premium (owner and listeners), and the Spotify app open on a device unless you use in-app playback. It can't be bit-perfect *through Tempo*, because the Spotify app does the decoding.
- **Listen together** matches songs across services by ISRC, or else by title, artist and length. Unusual titles can occasionally match the wrong version; **Wrong song?** tries the next one.
- The macOS and Linux builds are compiled and packaged automatically but haven't been tried on a real Mac or Linux desktop yet.
- **macOS:** because the app is only ad-hoc signed, macOS asks once after each update whether Tempo can use its saved logins in the Keychain (once per connected service). Click **Always Allow**; choosing **Allow** means it asks again next launch. Bit-perfect playback leaves the output device at the last lossless track's sample rate; other apps are unaffected apart from macOS resampling them.
- **Linux:** logins go in the Secret Service keyring (GNOME Keyring, KWallet). Without one running, they're kept in a file only your user can read. If the AppImage opens a blank window or fails with an EGL error on a very new distro, use the `.deb` or `.rpm`, which use your system's own WebKitGTK.
- The Windows exclusive-mode backend sits behind the `exclusive` cargo feature. If it ever fails to build after a dependency update, set `default = []` under `[features]` in `src-tauri/Cargo.toml` to fall back to shared mode with high-quality resampling.
- No gapless playback between tracks yet.
