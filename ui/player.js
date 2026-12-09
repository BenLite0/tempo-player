// One queue, two engines:
//  - 'engine'  : Tempo's Rust audio engine (local files + SoundCloud), bit-perfect where possible
//  - 'spotify' : Spotify Connect remote control (lossless is decided by the Spotify app/device)
import { api, listen } from './api.js';
import { IN_APP_NAME } from './spotify-sdk.js';

/**
 * The Spotify Connect device to play on in "Use the Spotify app" mode: the one picked in the
 * device menu if it's there, otherwise the Spotify app on a computer (preferring the active one).
 * Tempo's own in-app player is skipped: Spotify keeps listing it for a while after it's turned
 * off, and it often still counts as "active", which used to send songs to a player that was gone.
 */
export function pickSpotifyDevice(devices, preferredId) {
  const usable = (devices || []).filter((d) => d.id && !d.restricted && !isInAppDevice(d));
  return (
    usable.find((d) => d.id === preferredId) ||
    usable.find((d) => d.active && d.type === 'Computer') ||
    usable.find((d) => d.type === 'Computer') ||
    usable.find((d) => d.active) ||
    usable[0] ||
    null
  );
}
const isInAppDevice = (d) => d.name === IN_APP_NAME || d.name === 'Tempo'; // 'Tempo': older versions

export class Player extends EventTarget {
  constructor() {
    super();
    this.queue = [];
    this.index = -1;
    this.repeat = 'off'; // off | all | one
    this.shuffle = false;
    this.volume = 1;
    this.mode = null;
    this.playing = false;
    this.loading = false;
    this.position = 0;
    this.duration = 0;
    this.engineStatus = null;
    this.spotifyDeviceId = '';
    // 'app' = a Spotify Connect device such as the Spotify app; 'tempo' = Tempo's own in-app player
    this.spotifyMode = 'app';
    this.inApp = null; // InAppSpotify
    // Playing a whole Spotify playlist that Tempo can't list ({ uri, name }); Spotify owns the order.
    this.context = null;
    this.spotifyDeviceName = '';
    this._token = 0;
    this._errors = 0;
    this._sp = null;
    this._lastErr = '';
    this._clock = { pos: 0, at: performance.now() };
    // Group listening: a guest's player follows the host and ignores its own transport.
    this.locked = false;
    this._pendingSeek = null;
    // Set by the app. Both return the exact same recording on another service, or null:
    // findCopy(track) when a song won't play here; betterCopy(track) for a higher-quality copy.
    this.findCopy = null;
    this.betterCopy = null;

    listen('player://status', (st) => this._onEngine(st));
    listen('player://ended', (e) => {
      if (this.mode === 'engine' && e.trackId === this.current?.id) this.next(true);
    });
    listen('player://buffering', (e) => {
      if (e.id === this.current?.id) this.dispatchEvent(new CustomEvent('buffering', { detail: e.progress }));
    });

    // Smooth seek bar between engine/Spotify updates.
    const tick = () => {
      if (this.playing && !this.loading) {
        const pos = this._clock.pos + (performance.now() - this._clock.at) / 1000;
        this._emitTime(this.duration ? Math.min(pos, this.duration) : pos, this.duration);
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    this._setupMediaSession();
  }

  get current() {
    return this.queue[this.index] || null;
  }

  /** Current position in seconds, extrapolated from the last engine/Spotify update. */
  livePosition() {
    if (!this.playing || this.loading) return this.position;
    const p = this._clock.pos + (performance.now() - this._clock.at) / 1000;
    return this.duration ? Math.min(p, this.duration) : p;
  }

  /** The upcoming part of the queue (for sharing with a listening session). */
  upcoming(n = 25) {
    return this.queue.slice(this.index + 1, this.index + 1 + n);
  }

  // ---------- group listening (guest side) ----------
  /**
   * Play `track` starting at whatever `startSecFn()` returns at the moment playback can begin, so
   * the time spent loading is accounted for. Used by guests to follow the host.
   */
  follow(track, startSecFn, playing = true) {
    this.queue = [track];
    this._emit('queue');
    return this.playAt(0, { startSecFn, paused: !playing });
  }
  /** Set play/pause without going through the (locked) user toggle. */
  async setPlaying(want) {
    if (!this.current || this.playing === want) return;
    if (this.mode === 'spotify') {
      const dev = this._sp?.deviceId;
      await (want ? api.spotify.resume(dev) : api.spotify.pause(dev));
      this._setClock(this.position);
      this._setPlaying(want);
      this._spPoll(600);
    } else if (this.mode === 'engine') {
      await (want ? api.engine.resume() : api.engine.pause());
      this._setClock(this.position);
      this._setPlaying(want);
    }
  }
  /** Seek without the locked check (guests correcting drift). */
  syncSeek(sec) {
    this._seek(sec);
  }
  stopAll() {
    this._token++;
    if (this.mode === 'spotify') this._stopSpotify(true);
    else if (this.mode === 'engine') api.engine.stop().catch(() => {});
    this.mode = null;
    this.loading = false;
    this._setPlaying(false);
    this._emit('track');
  }

  // ---------- where you left off ----------
  /** What to save so the next start can pick up here (null in a listening session as a guest). */
  snapshot() {
    if (this.locked) return null;
    return {
      // A stand-in copy is saved as the song you chose; it's looked up again when it plays.
      queue: this.queue.map((t) => t._copyOf || t),
      index: this.index,
      position: Math.floor(this.livePosition()),
      shuffle: this.shuffle,
      repeat: this.repeat
    };
  }
  /** Puts back a saved queue, paused at the saved spot: press play to continue. */
  restore({ queue, index, position, shuffle, repeat }) {
    if (this.locked || this.current || !queue?.length) return;
    this.queue = queue;
    this.index = Math.min(Math.max(0, index), queue.length - 1);
    this.shuffle = !!shuffle;
    this.repeat = ['off', 'all', 'one'].includes(repeat) ? repeat : 'off';
    const t = this.current;
    this.duration = (t.durationMs || 0) / 1000;
    const pos = this.duration ? Math.min(position || 0, Math.max(0, this.duration - 5)) : position || 0;
    this._setClock(pos);
    this._emitTime(pos, this.duration);
    this._emit('queue');
    this._emit('modes');
    this._emit('track');
  }

  // ---------- queue ----------
  setQueue(tracks, start = 0) {
    if (this.locked) return;
    this.queue = tracks.slice();
    if (this.shuffle) {
      const [first] = this.queue.splice(start, 1);
      shuffleInPlace(this.queue);
      this.queue.unshift(first);
      start = 0;
    }
    this._emit('queue');
    return this.playAt(start);
  }
  /** Where songs you queue go: after your own, but ahead of any autoplay suggestions. */
  _manualEnd() {
    const i = this.queue.findIndex((x, k) => k > this.index && x.autoplay);
    return i === -1 ? this.queue.length : i;
  }
  addToQueue(t) {
    if (this.locked) return;
    const at = this._manualEnd();
    this.queue.splice(at, 0, t);
    this._emit('queue');
    if (this.index === -1) this.playAt(at);
  }
  /** Adds several songs at the end of the queue (a whole album, say); starts the first if nothing plays. */
  addAllToQueue(tracks) {
    if (this.locked || !tracks.length) return;
    const first = this._manualEnd();
    this.queue.splice(first, 0, ...tracks);
    this._emit('queue');
    if (this.index === -1) this.playAt(first);
  }
  /** Adds songs at the end (autoplay). Returns how many were added. */
  appendAuto(tracks) {
    if (this.locked || !tracks.length) return 0;
    this.queue.push(...tracks);
    this._emit('queue');
    return tracks.length;
  }

  playNext(t) {
    if (this.locked) return;
    this.queue.splice(this.index + 1, 0, t);
    this._emit('queue');
    if (this.index === -1) this.playAt(0);
  }
  removeAt(i) {
    if (i === this.index) return;
    this.queue.splice(i, 1);
    if (i < this.index) this.index--;
    this._emit('queue');
  }
  /** Moves a queued song from one position to another (the playing song stays playing). */
  move(from, to) {
    const n = this.queue.length;
    if (this.locked || from === to || from < 0 || to < 0 || from >= n || to >= n) return;
    const [t] = this.queue.splice(from, 1);
    this.queue.splice(to, 0, t);
    if (from === this.index) this.index = to;
    else if (from < this.index && to >= this.index) this.index--;
    else if (from > this.index && to <= this.index) this.index++;
    this._emit('queue');
  }
  clearUpcoming() {
    this.queue.splice(this.index + 1);
    this._emit('queue');
  }
  toggleShuffle() {
    this.shuffle = !this.shuffle;
    if (this.shuffle && this.index >= 0) this.queue.push(...shuffleInPlace(this.queue.splice(this.index + 1)));
    this._emit('queue');
    this._emit('modes');
  }
  cycleRepeat() {
    this.repeat = { off: 'all', all: 'one', one: 'off' }[this.repeat];
    this._emit('modes');
  }

  // ---------- transport ----------
  async playAt(i, opts = {}) {
    if (i < 0 || i >= this.queue.length) return;
    this.context = null;
    this._pendingSeek = opts.startSecFn ? { fn: opts.startSecFn, paused: !!opts.paused } : null;
    this.index = i;
    let t = this.queue[i];
    const token = ++this._token;
    this.loading = true;
    if (this.betterCopy && !this.locked && !t._copyOf && !t._noCopy) {
      let better = null;
      try {
        better = await this.betterCopy(t);
      } catch (e) {
        // Couldn't play it here at all, and there's no copy elsewhere: say why, then move on.
        if (e?.fatal && token === this._token) {
          this._emit('track');
          return this._fail(e.message);
        }
      }
      if (token !== this._token) return;
      if (better) {
        const why = better._why || 'quality';
        t = this.queue[i] = { ...better, _copyOf: t, _why: why };
        this._emit('queue');
        this.dispatchEvent(new CustomEvent('switched', { detail: { from: t._copyOf, to: t, why } }));
      }
    }
    this.engineStatus = null;
    this._lastErr = '';
    this._setClock(0);
    this._emitTime(0, (t.durationMs || 0) / 1000);
    this._emit('track');
    try {
      if (t.source === 'spotify') {
        if (this.mode === 'engine') await api.engine.stop();
        await this._playSpotify(t, token, opts.startSecFn, !!opts.paused);
      } else {
        if (this.mode === 'spotify') this._stopSpotify(true);
        this.mode = 'engine';
        await api.engine.play({
          id: t.id,
          source: t.source,
          path: t.path,
          urn: t.urn,
          originalFormat: t.originalFormat || '',
          originalPlayable: !!t.originalPlayable,
          originalLossless: !!t.originalLossless
        });
      }
      if (token === this._token) this._errors = 0;
    } catch (e) {
      if (token === this._token) this._fail(e.message);
    } finally {
      if (token === this._token && this.mode === 'spotify') {
        this.loading = false;
        this._emit('track');
      }
    }
  }

  toggle() {
    if (this.locked) return;
    if (!this.current) return this.queue.length && this.playAt(0);
    if (this.mode === 'spotify') {
      const dev = this._sp?.deviceId;
      const want = !this.playing;
      (want ? api.spotify.resume(dev) : api.spotify.pause(dev))
        .then(() => {
          this._setClock(this.position);
          this._setPlaying(want);
          this._spPoll(600);
        })
        .catch((e) => this._error(e.message));
    } else if (this.mode === 'engine') {
      if (this.engineStatus?.state === 'ended' || this.engineStatus?.state === 'error') return this.playAt(this.index);
      this.playing ? api.engine.pause() : api.engine.resume();
      this._setClock(this.position);
      this._setPlaying(!this.playing);
    } else {
      // Nothing loaded yet: a restored session picks up where it left off.
      const at = this.position;
      this.playAt(this.index, at > 1 ? { startSecFn: () => at } : {});
    }
  }

  next(auto = false) {
    if (this.locked) {
      if (auto) this._setPlaying(false);
      this.dispatchEvent(new CustomEvent('ended-locked'));
      return;
    }
    if (!this.queue.length) return;
    if (this.context && this._sp?.context) {
      if (auto) return; // Spotify moves through the playlist on its own
      return api.spotify.skip(true, this._sp.deviceId).then(() => this._spPoll(500)).catch((e) => this._error(e.message));
    }
    if (auto && this.repeat === 'one') return this.playAt(this.index);
    let i = this.index + 1;
    if (i >= this.queue.length) {
      if (this.repeat === 'all' || !auto) i = 0;
      else {
        this._setPlaying(false);
        return;
      }
    }
    return this.playAt(i);
  }

  prev() {
    if (this.locked) return;
    if (this.context && this._sp?.context && this.position <= 3) {
      return api.spotify.skip(false, this._sp.deviceId).then(() => this._spPoll(500)).catch((e) => this._error(e.message));
    }
    if (this.position > 3) return this.seek(0);
    return this.playAt(Math.max(0, this.index - 1));
  }

  seek(sec) {
    if (this.locked) return;
    this._seek(sec);
    this.dispatchEvent(new CustomEvent('seeked', { detail: sec }));
  }

  _seek(sec) {
    sec = Math.max(0, sec);
    if (this.mode === 'spotify') api.spotify.seek(sec * 1000, this._sp?.deviceId).catch((e) => this._error(e.message));
    else if (this.mode === 'engine') api.engine.seek(sec);
    this._setClock(sec);
    this._emitTime(sec, this.duration);
    // The next look at Spotify (and the end of the song) moved with the seek.
    if (this.mode === 'spotify' && this._sp?.saw && this.playing) {
      const d = this._spPollDelay(this._sp);
      if (d != null) this._spPoll(d);
    }
  }

  setVolume(v) {
    this.volume = v;
    clearTimeout(this._volTimer);
    // Through the Spotify app each change is a request to Spotify (which counts against its daily
    // allowance), so wait until the slider or scroll wheel has settled.
    const viaApp = this.mode === 'spotify' && this._sp && !this._inAppActive();
    this._volTimer = setTimeout(() => {
      if (this.mode === 'spotify' && this._inAppActive()) this.inApp.setVolume(v);
      else if (this.mode === 'spotify' && this._sp) this._spotifyVolume(this._sp.deviceId);
      else api.engine.volume(v).catch(() => {});
    }, viaApp ? 900 : 120);
    this._emit('volume');
  }

  // ---------- engine ----------
  _onEngine(st) {
    if (this.mode !== 'engine' || st.trackId !== this.current?.id) return;
    this.engineStatus = st;
    const wasLoading = this.loading;
    this.loading = st.state === 'loading';
    this._setPlaying(st.state === 'playing');
    this._setClock(st.position);
    this.duration = st.duration || (this.current?.durationMs || 0) / 1000;
    this._emitTime(st.position, this.duration);
    if (st.state === 'error' && st.error && st.error !== this._lastErr) {
      this._lastErr = st.error;
      this._fail(st.error);
    }
    const ps = this._pendingSeek;
    if (ps && st.state === 'playing') {
      this._pendingSeek = null;
      const target = ps.fn();
      if (target > 0.25) this._seek(target);
      if (ps.paused) this.setPlaying(false);
    }
    if (wasLoading !== this.loading || st.state !== this._lastState) this._emit('track');
    this._lastState = st.state;
  }

  // ---------- Spotify Connect ----------
  async _playSpotify(t, token, startSecFn, paused) {
    const dev = await this._spotifyDevice();
    if (token !== this._token) return;
    this.mode = 'spotify';
    this.spotifyDeviceName = dev.name;
    // Spotify takes a moment to start; aim a little ahead so we land in sync.
    const start = startSecFn ? Math.max(0, startSecFn() + 0.35) : 0;
    this._pendingSeek = null;
    try {
      await api.spotify.play(dev.id, [t.uri], Math.round(start * 1000));
    } catch (e) {
      this._devCache = null; // the device may be gone; look again next time
      throw e;
    }
    if (token !== this._token) return;
    this._sp = { deviceId: dev.id, uri: t.uri, saw: false, last: 0, misses: 0 };
    this.duration = (t.durationMs || 0) / 1000;
    this._setClock(start);
    this._setPlaying(true);
    if (paused) this.setPlaying(false).catch(() => {});
    if (this._inAppActive()) this.inApp.setVolume(this.volume);
    else this._spotifyVolume(dev.id);
    this._spPoll(1200);
  }

  async _spotifyDevice() {
    // Asking Spotify for the device list before every song adds up; reuse the answer for half an
    // hour (it's dropped at once if playing on that device fails, and looked up again).
    const c = this._devCache;
    if (c && Date.now() - c.at < 30 * 60_000 && c.mode === this.spotifyMode && c.pref === this.spotifyDeviceId) return c.dev;
    const dev = await this._findSpotifyDevice();
    this._devCache = { dev, at: Date.now(), mode: this.spotifyMode, pref: this.spotifyDeviceId };
    return dev;
  }

  /** Sets Spotify's volume, unless that device is already at it. */
  _spotifyVolume(devId) {
    const v = Math.round(this.volume * 100);
    if (this._spVol?.dev === devId && this._spVol.v === v) return;
    this._spVol = { dev: devId, v };
    api.spotify.volume(v, devId).catch(() => (this._spVol = null));
  }

  async _findSpotifyDevice() {
    if (this.spotifyMode === 'tempo' && this.inApp) {
      const id = await this.inApp.enable(this.volume);
      if (!id) throw new Error(this.inApp.error || 'Spotify’s in-app player isn’t available.');
      return { id, name: 'Tempo (in-app)' };
    }
    let dev = pickSpotifyDevice(await api.spotify.devices(), this.spotifyDeviceId);
    if (!dev && Date.now() - (this._launchedSpotify || 0) > 60_000) {
      // Start the Spotify app and wait for it to show up as a device.
      this._launchedSpotify = Date.now();
      await api.openUrl('spotify:').catch(() => {});
      for (let i = 0; i < 12 && !dev; i++) {
        await new Promise((r) => setTimeout(r, 1000));
        dev = pickSpotifyDevice(await api.spotify.devices().catch(() => []), this.spotifyDeviceId);
      }
    }
    if (!dev) throw new Error('No Spotify app found. Open the Spotify app on this computer (Settings → Audio quality → Lossless), or switch Settings → Spotify playback to “Play inside Tempo”.');
    return dev;
  }

  /**
   * Plays a whole Spotify playlist that Tempo isn't allowed to list. Spotify decides the order;
   * Tempo follows along (now playing, seek, next/previous, group listening).
   */
  async playSpotifyContext({ uri, name, artwork, count }, shuffle = false) {
    if (this.locked) return;
    const token = ++this._token;
    if (this.mode === 'engine') await api.engine.stop().catch(() => {});
    this._pendingSeek = null;
    this.loading = true;
    this.context = { uri, name };
    this.queue = [{ id: `ctx:${uri}`, source: 'spotify', uri: '', title: name, artist: 'Starting on Spotify…', album: '', durationMs: 0, artwork: artwork || '' }];
    this.index = 0;
    this._emit('queue');
    this._emit('track');
    try {
      const dev = await this._spotifyDevice();
      if (token !== this._token) return;
      this.mode = 'spotify';
      this.spotifyDeviceName = dev.name;
      const offset = shuffle && count > 1 ? Math.floor(Math.random() * count) : null;
      await api.spotify.playContext(dev.id, uri, shuffle, offset);
      if (token !== this._token) return;
      this._sp = { deviceId: dev.id, uri: null, context: uri, saw: false, last: 0, misses: 0 };
      this._setClock(0);
      this._setPlaying(true);
      if (this._inAppActive()) this.inApp.setVolume(this.volume);
      else this._spotifyVolume(dev.id);
      this._spPoll(900);
    } catch (e) {
      if (token === this._token) {
        this.context = null;
        this._fail(e.message);
      }
    } finally {
      if (token === this._token) {
        this.loading = false;
        this._emit('track');
      }
    }
  }

  /** In playlist-context mode, apply what Spotify reports is playing now. */
  _onContextState(sp, st) {
    if (!st || !st.track) {
      if (sp.saw) this._setPlaying(false);
      return;
    }
    if (st.contextUri && st.contextUri !== sp.context && sp.saw) {
      // Something else was started from the Spotify app; stop following.
      this.context = null;
      this._setPlaying(false);
      return;
    }
    sp.saw = true;
    if (st.uri !== sp.uri) {
      sp.uri = st.uri;
      this.queue[0] = { ...st.track, fromPlaylist: this.context?.name };
      this.duration = (st.track.durationMs || 0) / 1000;
      this._emit('queue');
      this._emit('track');
    }
    this._setClock(st.progressMs / 1000);
    this._setPlaying(st.isPlaying);
  }

  _spPoll(delay) {
    clearTimeout(this._spTimer);
    this._spTimer = setTimeout(async () => {
      const sp = this._sp;
      if (!sp || this.mode !== 'spotify') return;
      this._spLastPoll = Date.now();
      try {
        // Playing inside Tempo, the player itself says what it's doing, for free. Otherwise each
        // look is a request to Spotify, which counts against its small daily allowance.
        let st = this._inAppActive() && !sp.context ? await this.inApp.state() : undefined;
        if (st == null) st = await api.spotify.state();
        if (sp !== this._sp) return;
        if (sp.context) {
          this._onContextState(sp, st);
        } else if (st && st.uri === sp.uri) {
          const nearEnd = sp.last >= (st.durationMs || this.duration * 1000) - 2500;
          if (sp.saw && !st.isPlaying && (st.progressMs === 0 || nearEnd)) return this.next(true);
          sp.saw = true;
          sp.misses = 0;
          sp.last = st.progressMs;
          this._setClock(st.progressMs / 1000);
          this._setPlaying(st.isPlaying);
        } else if (sp.saw) {
          return this.next(true); // Spotify moved on (autoplay or changed elsewhere)
        } else if (++sp.misses > 8) {
          this._error('Spotify didn’t start playback on the selected device.');
          this._setPlaying(false);
          this._emitFailed('Spotify didn’t start playback');
        }
      } catch (e) {
        console.warn('spotify poll', e);
        if (/too many requests|daily allowance/i.test(e?.message || '')) return this._spPoll(60_000);
      }
      // The last look, 2 seconds before the end, says exactly how long is left: move on then,
      // without looking again every second until Spotify says it's done (that was 3 or 4 requests
      // a song). Whatever the Spotify app starts by itself in that moment is replaced.
      const left = this.duration ? this.duration - this.livePosition() : Infinity;
      if (sp === this._sp && sp.saw && this.playing && !sp.context && !(this._inAppActive() && !sp.context) && left <= 3) {
        clearTimeout(this._spTimer);
        this._spTimer = setTimeout(() => sp === this._sp && this.mode === 'spotify' && this.playing && this.next(true), Math.max(0, left) * 1000 + 500);
        return;
      }
      const next = this._spPollDelay(sp);
      if (next != null) this._spPoll(next);
    }, delay);
  }

  /**
   * How long until the next look at Spotify's playback state (null = stop looking for now).
   *
   * Each look through the Spotify app is a request, and Spotify gives apps like Tempo a small daily
   * allowance; looking every few seconds used it up in an evening. So Tempo keeps time itself and
   * looks only when it matters: soon after starting (did it start?), every 2 minutes while playing
   * (in case you paused or skipped in the Spotify app), and just as the song should end, to move
   * on. While paused it looks less and less often and stops after 5 minutes; pressing play, or
   * coming back to Tempo's window, starts it again. Inside Tempo looking is free, so it looks often.
   */
  _spPollDelay(sp) {
    if (!sp.saw) return 1500;
    const free = this._inAppActive() && !sp.context;
    if (!this.playing) {
      if (free) return 3000;
      sp.pausedAt ||= Date.now();
      const idle = Date.now() - sp.pausedAt;
      return idle > 5 * 60_000 ? null : Math.min(60_000, 10_000 * 2 ** Math.floor(idle / 60_000));
    }
    sp.pausedAt = 0;
    const left = this.duration ? this.duration - this.livePosition() : Infinity;
    if (free) return left > 12 ? 4000 : 1000;
    if (left > 125) return 120_000;
    if (left > 3) return (left - 2) * 1000;
    return 1000;
  }

  /** Tempo's window came back: if a Spotify song sits paused and Tempo stopped looking, look once. */
  spotifyWake() {
    if (this.mode !== 'spotify' || !this._sp || this.playing) return;
    if (Date.now() - (this._spLastPoll || 0) < 20_000) return;
    this._spPoll(300); // one look; if it's still paused, Tempo rests again (it's been paused a while)
  }

  _stopSpotify(pause) {
    clearTimeout(this._spTimer);
    if (pause && this._sp) api.spotify.pause(this._sp.deviceId).catch(() => {});
    this._sp = null;
  }

  // ---------- helpers ----------
  _inAppActive() {
    return !!(this.inApp?.deviceId && this._sp?.deviceId === this.inApp.deviceId);
  }
  _fail(msg) {
    this.loading = false;
    this._error(msg);
    this._setPlaying(false);
    this._emit('track');
    this._emitFailed(msg);
    if (!this._tryCopy(msg)) this._skipAfterFail(msg);
  }
  _skipAfterFail(msg) {
    // Skip past a song that won't play, but not when the service asked Tempo to wait: the next
    // song would fail the same way, and each try counts against the limit.
    if (/too many requests/i.test(msg)) return;
    if (++this._errors < 3 && this.index < this.queue.length - 1) setTimeout(() => this.next(true), 1500);
  }
  /**
   * The song failed: play the same recording from another service instead, from where it stopped.
   * A higher-quality copy that fails goes back to the song as it was. Returns false if there's
   * nothing to try (then the usual skip happens).
   */
  _tryCopy(msg) {
    const t = this.current;
    const i = this.index;
    if (!t || this.locked || this.context) return false;
    const pos = this.position;
    const swap = (to, why) => {
      this.queue[i] = to;
      this._emit('queue');
      this.dispatchEvent(new CustomEvent('switched', { detail: { from: t, to, why, msg } }));
      this.playAt(i, pos > 1 ? { startSecFn: () => pos } : {});
    };
    if (t._copyOf) {
      if (t._why !== 'quality') return false; // already the stand-in; don't go round in circles
      swap({ ...t._copyOf, _noCopy: true }, 'back');
      return true;
    }
    if (!this.findCopy) return false;
    const token = this._token;
    this.findCopy(t)
      .then((alt) => {
        if (token !== this._token || this.index !== i) return;
        if (alt) swap({ ...alt, _copyOf: t, _why: 'fallback', _noCopy: true }, 'fallback');
        else this._skipAfterFail(msg);
      })
      .catch(() => token === this._token && this._skipAfterFail(msg));
    return true;
  }
  _error(msg) {
    this.dispatchEvent(new CustomEvent('error', { detail: msg }));
  }
  /** The current song couldn't be played (as opposed to a passing error, like a failed seek). */
  _emitFailed(msg) {
    this.dispatchEvent(new CustomEvent('failed', { detail: { msg, track: this.current } }));
  }
  _setClock(pos) {
    this._clock = { pos, at: performance.now() };
    this.position = pos;
  }
  _setPlaying(p) {
    if (this.playing === p) return;
    this.playing = p;
    if ('mediaSession' in navigator) navigator.mediaSession.playbackState = p ? 'playing' : 'paused';
    this._emit('state');
  }
  _emitTime(pos, dur) {
    this.position = pos || 0;
    if (dur > 0) this.duration = dur;
    this.dispatchEvent(new CustomEvent('time', { detail: { pos: this.position, dur: this.duration } }));
  }
  _emit(type) {
    if (type === 'track') this._updateMediaSession();
    this.dispatchEvent(new Event(type));
  }
  _setupMediaSession() {
    if (!('mediaSession' in navigator)) return;
    const ms = navigator.mediaSession;
    const set = (a, f) => { try { ms.setActionHandler(a, f); } catch { /* unsupported */ } };
    set('play', () => !this.playing && this.toggle());
    set('pause', () => this.playing && this.toggle());
    set('nexttrack', () => this.next());
    set('previoustrack', () => this.prev());
    set('seekto', (d) => this.seek(d.seekTime));
  }
  _updateMediaSession() {
    if (!('mediaSession' in navigator) || typeof MediaMetadata === 'undefined') return;
    const t = this.current;
    navigator.mediaSession.metadata = t
      ? new MediaMetadata({ title: t.title, artist: t.artist, album: t.album || '', artwork: t.artwork ? [{ src: t.artwork }] : [] })
      : null;
  }
}

function shuffleInPlace(a) {
  for (let i = a.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [a[i], a[j]] = [a[j], a[i]];
  }
  return a;
}
