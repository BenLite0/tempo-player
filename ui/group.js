// Group listening ("Listen together").
//
// Everyone connects to a relay over a WebSocket. The host publishes its playback state (track,
// playing/paused, position) stamped with the *relay's* clock; every guest keeps its own estimate
// of the relay clock (NTP-style ping/pong), works out where the host is right now, and plays the
// same thing from that point on its own accounts: Spotify on the guest's Spotify app, SoundCloud
// through the guest's Tempo, local files from the guest's own library (or a Spotify/SoundCloud
// match when the guest doesn't have the file).

const now = () => performance.timeOrigin + performance.now();
const ALPHABET = 'ABCDEFGHJKMNPQRSTUVWXYZ23456789'; // no 0/O, 1/I/L
const randomCode = (n) => Array.from(crypto.getRandomValues(new Uint8Array(n)), (b) => ALPHABET[b % ALPHABET.length]).join('');
const randomHex = (n) => Array.from(crypto.getRandomValues(new Uint8Array(n)), (b) => b.toString(16).padStart(2, '0')).join('');

// Fields of a track that are safe and useful to share. Never the host's file paths.
const SHARED = ['id', 'source', 'uri', 'title', 'artist', 'album', 'durationMs', 'link', 'urn', 'permalink',
  'originalFormat', 'originalPlayable', 'originalLossless', 'access', 'lossless', 'quality', 'isrc', 'pubArtist',
  'artists', 'albumId', 'artistId'];
export function shareTrack(t) {
  if (!t) return null;
  const o = {};
  for (const k of SHARED) if (t[k] !== undefined && t[k] !== null && t[k] !== '') o[k] = t[k];
  if (typeof t.artwork === 'string' && /^https:\/\//.test(t.artwork)) o.artwork = t.artwork;
  return o;
}

/**
 * Tracks arrive from other people (the host's state, listeners' suggestions), so rebuild them from
 * known-good fields only: right types, sane lengths, ids/links in their expected formats.
 */
const SOURCES = new Set(['spotify', 'soundcloud', 'local']);
/** Songs in one blend snapshot (a few hundred bytes each; the relay takes up to 256 KB a message). */
export const BLEND_MAX = 200;
const str = (v, n = 300) => (typeof v === 'string' ? v.slice(0, n) : '');
const SP_ID = /^[A-Za-z0-9]{22}$/;
export function cleanShared(t) {
  if (!t || typeof t !== 'object' || !SOURCES.has(t.source)) return null;
  const o = {
    source: t.source,
    title: str(t.title) || 'Unknown title',
    artist: str(t.artist),
    album: str(t.album),
    durationMs: Number.isFinite(+t.durationMs) ? Math.min(Math.max(0, +t.durationMs), 24 * 3600e3) : 0,
    quality: str(t.quality, 60)
  };
  // Helps listeners find the same recording on their own services.
  if (typeof t.isrc === 'string' && /^[A-Z]{2}[A-Z0-9]{3}\d{7}$/.test(t.isrc)) o.isrc = t.isrc;
  if (str(t.pubArtist, 120)) o.pubArtist = str(t.pubArtist, 120);
  if (typeof t.artwork === 'string' && /^https:\/\/[^\s"'<>()\\]{1,500}$/.test(t.artwork)) o.artwork = t.artwork;
  if (typeof t.link === 'string' && /^https:\/\/(open\.spotify\.com|soundcloud\.com)\/[^\s"'<>]{0,300}$/.test(t.link)) o.link = t.link;
  if (t.source === 'spotify') {
    const m = /^spotify:track:([A-Za-z0-9]{22})$/.exec(str(t.uri, 64));
    if (!m) return null;
    o.uri = m[0];
    o.id = `sp:${m[1]}`;
    o.artists = (Array.isArray(t.artists) ? t.artists : [])
      .slice(0, 10)
      .map((a) => ({ id: SP_ID.test(a?.id) ? a.id : '', name: str(a?.name, 120) }))
      .filter((a) => a.name);
    if (SP_ID.test(t.albumId)) o.albumId = t.albumId;
  } else if (t.source === 'soundcloud') {
    const urn = str(t.urn, 64);
    if (!/^soundcloud:tracks:\d{1,20}$/.test(urn)) return null;
    o.urn = urn;
    o.id = `sc:${urn}`;
    o.access = ['playable', 'preview', 'blocked'].includes(t.access) ? t.access : 'playable';
    if (/^soundcloud:users:\d{1,20}$/.test(t.artistId)) o.artistId = t.artistId;
    o.original = t.original === true;
    o.originalPlayable = t.originalPlayable === true;
    o.originalLossless = t.originalLossless === true;
    o.originalFormat = /^[a-z0-9]{1,5}$/.test(t.originalFormat) ? t.originalFormat : '';
  } else {
    // Someone else's file: only its description travels; it's never playable as-is here.
    o.id = `remote:${str(t.id, 80).replace(/[^\w:.-]/g, '')}`;
    o.lossless = t.lossless === true;
  }
  return o;
}

/** A song in the host's queue, with the name of whoever added it. */
function cleanWithBy(t) {
  const o = cleanShared(t);
  if (o && str(t.by, 40).trim()) o.by = str(t.by, 40).trim();
  return o;
}

/** Parses an invite: https://relay/join/CODE, tempo://join?relay=..&room=.., or a bare code. */
export function parseInvite(text, defaultRelay) {
  const s = String(text || '').trim();
  if (!s) return null;
  try {
    const u = new URL(s);
    if (u.protocol === 'tempo:') {
      const relay = u.searchParams.get('relay');
      const room = u.searchParams.get('room');
      if (relay && room) return { relay: relay.replace(/\/+$/, ''), room: room.toUpperCase() };
      return null;
    }
    const m = u.pathname.match(/\/join\/([A-Za-z0-9]{4,16})\/?$/);
    if ((u.protocol === 'https:' || u.protocol === 'http:') && m) return { relay: u.origin, room: m[1].toUpperCase() };
  } catch { /* not a URL */ }
  const code = s.replace(/[\s-]/g, '').toUpperCase();
  if (/^[A-Z0-9]{4,16}$/.test(code) && defaultRelay) return { relay: defaultRelay.replace(/\/+$/, ''), room: code };
  return null;
}

/** A profile picture as the relay passes it on: a small image as a plain base64 data: URL. */
const AVATAR = /^data:image\/(jpeg|png|webp);base64,[A-Za-z0-9+/=]+$/;

export class Group extends EventTarget {
  /**
   * @param player   the Player
   * @param resolve  async (sharedTrack, { avoid, reject }) => a playable track for this listener, or
   *                 null. `avoid`: sources that just failed to play it; `reject`: a match that was wrong.
   */
  constructor(player, resolve) {
    super();
    this.player = player;
    this.resolve = resolve;
    this.clientId = randomHex(8);
    this._reset();

    // Host: publish whenever something a listener would notice changes.
    const onChange = () => this.role === 'host' && this._schedulePublish();
    for (const ev of ['track', 'state', 'seeked', 'queue']) player.addEventListener(ev, onChange);

    // Listener: the host's song wouldn't play here (Spotify app closed, rate limit, a SoundCloud
    // stream that's blocked in this country…). Try it from another service before giving up.
    player.addEventListener('failed', (e) => {
      if (this.role !== 'guest' || !this.playingAs || this.unavailable) return;
      if (e.detail?.track?.id !== this.playingAs.id) return;
      // Starting a song can fail before the lookup that chose it has finished; handle it after.
      if (this._resolving) this._failedId = this.playingAs.id;
      else this.rematch().catch((err) => console.warn('rematch', err));
    });
  }

  _reset() {
    this.role = null; // 'host' | 'guest'
    this.relay = '';
    this.room = '';
    this.secret = '';
    this.name = '';
    this.members = [];
    this.status = 'idle'; // idle | connecting | live | reconnecting | host-away | error
    this.error = '';
    this.hostName = '';
    this.hostMeta = {};
    this.latest = null; // host's latest state (guest)
    this.followKey = null;
    this.unavailable = null;
    this.playingAs = null;
    this._avoid = new Set(); // sources that failed to play the current song here
    this._resolving = false;
    this.allowSuggestions = true;
    this.allowControl = false;
    this.allowReorder = true;
    this.relaySoundcloud = false; // the relay can serve SoundCloud to session members
    this.relayFeatures = new Set(); // e.g. 'blend' (older relays announce none)
    this._samples = [];
    this.offset = 0; // relay clock - local clock (ms)
    this.rtt = 0;
    this._seq = 0;
    this._lastFix = 0;
    this._closing = false;
    this._retries = 0;
  }

  get active() {
    return !!this.role;
  }
  get inviteLink() {
    return this.role ? `${this.relay}/join/${this.room}` : '';
  }
  serverNow() {
    return now() + this.offset;
  }

  // ---------------------------------------------------------------- lifecycle
  start({ relay, name, allowSuggestions = true, allowControl = false, allowReorder = true }) {
    if (this.role) this.leave();
    this.role = 'host';
    this.relay = normalizeRelay(relay);
    this.room = randomCode(6);
    this.secret = randomHex(16);
    this.name = name;
    this.allowSuggestions = allowSuggestions;
    this.allowControl = allowControl;
    this.allowReorder = allowReorder;
    this._connect();
  }

  join({ relay, room, name }) {
    if (this.role) this.leave();
    this.role = 'guest';
    this.relay = normalizeRelay(relay);
    this.room = room.toUpperCase();
    this.name = name;
    this.player.locked = true;
    this._connect();
  }

  leave() {
    if (!this.role) return;
    const wasGuest = this.role === 'guest';
    if (this.role === 'host') this._send({ t: 'end' });
    this._closing = true;
    this._teardown();
    if (wasGuest) {
      this.player.locked = false;
      this.player.stopAll();
    }
    this._reset();
    this._emit();
  }

  rename(name) {
    this.name = name;
    this._send({ t: 'rename', name });
  }

  /** Your profile picture for the member list (a small data: URL; '' = your initial). */
  setAvatar(avatar) {
    this._send({ t: 'profile', avatar: avatar || '' });
  }

  suggest(track, { next = false } = {}) {
    if (this.role !== 'guest') return false;
    if (this.hostMeta.allowSuggestions === false) throw new Error('The host has turned off song requests.');
    this._send({ t: 'suggest', track: shareTrack(track), ...(next ? { next: true } : {}) });
    return true;
  }

  setAllowSuggestions(on) {
    this.allowSuggestions = on;
    if (this.role === 'host') this._sendMeta();
  }

  setAllowControl(on) {
    this.allowControl = on;
    if (this.role === 'host') this._sendMeta();
  }

  setAllowReorder(on) {
    this.allowReorder = on;
    if (this.role === 'host') this._sendMeta();
  }

  /** Whether this listener may skip / go back / seek the session. */
  get canControl() {
    return this.role === 'guest' && this.hostMeta.allowControl === true && !!this.latest?.track;
  }

  /** Whether this listener may drag songs in the session's queue (its own permission, or full control). */
  get canReorder() {
    return this.role === 'guest' && (this.hostMeta.allowReorder === true || this.hostMeta.allowControl === true) && !!this.latest?.track;
  }

  /**
   * Listener: ask the host to skip ('next'), go back ('prev'), jump to `arg` seconds ('seek'), or
   * move a queued song ('move', arg = { from, to, id }: positions in the up-next list). The request
   * names the playing song, so two people pressing skip at once skip one song.
   */
  control(action, arg) {
    if (!['next', 'prev', 'seek', 'move', 'remove'].includes(action)) return false;
    if (!(action === 'move' || action === 'remove' ? this.canReorder : this.canControl)) return false;
    const msg = { t: 'control', action, trackId: this.latest.track.id };
    if (action === 'seek') msg.pos = Math.max(0, +arg || 0);
    // ("from" is taken: the relay stamps every message with its sender.)
    if (action === 'move') Object.assign(msg, { fromIndex: arg.from, toIndex: arg.to, id: arg.id });
    if (action === 'remove') Object.assign(msg, { fromIndex: arg.from, id: arg.id });
    this._send(msg);
    return true;
  }

  // ---------------------------------------------------------------- socket
  _connect() {
    this._teardown();
    this._closing = false;
    this.status = this._retries ? 'reconnecting' : 'connecting';
    this._emit();
    const q = new URLSearchParams({ role: this.role, id: this.clientId, name: this.name || '' });
    if (this.role === 'host') q.set('secret', this.secret);
    const url = `${this.relay.replace(/^http/, 'ws')}/ws/${this.room}?${q}`;
    let ws;
    try {
      ws = new WebSocket(url);
    } catch (e) {
      return this._fatal(`Couldn't reach the relay: ${e.message}`);
    }
    this.ws = ws;
    ws.onopen = () => {
      this._retries = 0;
      this._burstPings();
      this._pingTimer = setInterval(() => this._ping(), 5000);
    };
    ws.onmessage = (e) => {
      let m;
      try {
        m = JSON.parse(e.data);
      } catch {
        return;
      }
      this._onMessage(m);
    };
    ws.onclose = () => {
      if (this.ws !== ws) return;
      clearInterval(this._pingTimer);
      if (this._closing || !this.role) return;
      // Reconnect with backoff; the relay keeps the room for the host for a while.
      const delay = [1000, 2000, 4000, 8000, 15000][Math.min(this._retries++, 4)];
      this.status = 'reconnecting';
      this._emit();
      this._retryTimer = setTimeout(() => this.role && this._connect(), delay);
    };
  }

  _teardown() {
    clearInterval(this._pingTimer);
    clearInterval(this._heartbeat);
    clearInterval(this._driftTimer);
    clearTimeout(this._retryTimer);
    clearTimeout(this._pubTimer);
    clearTimeout(this._burstTimer);
    if (this.ws) {
      const ws = this.ws;
      this.ws = null;
      try {
        ws.close();
      } catch { /* already closed */ }
    }
  }

  _fatal(msg) {
    this._closing = true;
    this._teardown();
    const wasGuest = this.role === 'guest';
    this.role = null;
    this.status = 'error';
    this.error = msg;
    if (wasGuest) this.player.locked = false;
    this._emit();
    this.dispatchEvent(new CustomEvent('fatal', { detail: msg }));
  }

  _send(obj) {
    if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify(obj));
  }

  _emit() {
    this.dispatchEvent(new Event('change'));
  }

  // ---------------------------------------------------------------- clock
  _ping() {
    this._send({ t: 'ping', c: now() });
  }
  _burstPings(n = 6) {
    let i = 0;
    const go = () => {
      this._ping();
      if (++i < n) this._burstTimer = setTimeout(go, 200);
    };
    go();
  }
  _onPong(m) {
    const t1 = now();
    const t0 = Number(m.c);
    if (!isFinite(t0)) return;
    const rtt = t1 - t0;
    this._samples.push({ rtt, offset: m.s - (t0 + rtt / 2), at: t1 });
    if (this._samples.length > 12) this._samples.shift();
    // The fastest round trip has the least uncertainty.
    const best = this._samples.reduce((a, b) => (b.rtt < a.rtt ? b : a));
    this.offset = best.offset;
    this.rtt = best.rtt;
  }

  // ---------------------------------------------------------------- messages
  _onMessage(m) {
    switch (m.t) {
      case 'pong':
        return this._onPong(m);
      case 'welcome':
        // a rough clock until the first pong arrives
        if (!this._samples.length && isFinite(m.s)) this.offset = m.s - now();
        this.relaySoundcloud = !!m.soundcloud;
        this.relayFeatures = new Set((Array.isArray(m.features) ? m.features : []).filter((f) => typeof f === 'string').slice(0, 20));
        this.status = m.hostOnline ? 'live' : 'host-away';
        // Your picture, from Settings (older relays ignore it). Sent again after a reconnect.
        if (this.getAvatar?.()) this._send({ t: 'profile', avatar: this.getAvatar() });
        if (this.role === 'host') {
          this.status = 'live';
          this._sendMeta();
          this._publish();
          clearInterval(this._heartbeat);
          this._heartbeat = setInterval(() => this._publish(), 4000);
        } else {
          clearInterval(this._driftTimer);
          this._driftTimer = setInterval(() => this._follow(), 1500);
        }
        this._emit();
        return;
      case 'members':
        this.members = (Array.isArray(m.members) ? m.members : []).slice(0, 64).map((x) => ({
          id: str(x?.id, 64),
          name: str(x?.name, 40) || 'Listener',
          role: x?.role === 'host' ? 'host' : 'guest',
          avatar: AVATAR.test(x?.avatar || '') && x.avatar.length <= 16384 ? x.avatar : ''
        }));
        if (this.role === 'guest') this.status = m.hostOnline ? 'live' : 'host-away';
        this._emit();
        return;
      case 'meta':
        this.hostMeta = {
          allowSuggestions: m.allowSuggestions !== false,
          allowControl: m.allowControl === true,
          // Hosts before 0.1.18 don't say: they allow moves only with full control.
          allowReorder: m.allowReorder === true,
          spotifyClientId: /^[0-9a-f]{32}$/i.test(m.spotifyClientId) ? m.spotifyClientId : ''
        };
        this.hostName = str(m.hostName, 40) || str(m.from?.name, 40) || 'Host';
        this._emit();
        return;
      case 'state':
        if (this.role !== 'guest') return;
        if (this.latest && m.seq < this.latest.seq && m.epoch === this.latest.epoch) return; // out of order
        m.track = cleanWithBy(m.track);
        m.upcoming = (Array.isArray(m.upcoming) ? m.upcoming : []).slice(0, 25).map(cleanWithBy).filter(Boolean);
        m.pos = Number.isFinite(+m.pos) ? Math.max(0, +m.pos) : 0;
        m.at = Number.isFinite(+m.at) ? +m.at : this.serverNow();
        m.playing = m.playing === true;
        m.loading = m.loading === true;
        this.latest = m;
        this._follow();
        this._emit();
        return;
      case 'suggest': {
        if (this.role !== 'host') return;
        const track = cleanShared(m.track);
        if (track) this.dispatchEvent(new CustomEvent('suggest', { detail: { track, next: m.next === true, from: { name: str(m.from?.name, 40) || 'A listener' } } }));
        return;
      }
      case 'control': {
        if (this.role !== 'host') return;
        const action = ['next', 'prev', 'seek', 'move', 'remove'].includes(m.action) ? m.action : null;
        if (!(action === 'move' || action === 'remove' ? this.allowReorder || this.allowControl : this.allowControl)) return;
        const pos = Number.isFinite(+m.pos) ? Math.max(0, +m.pos) : null;
        if (!action || (action === 'seek' && pos === null)) return;
        // Ignore requests about a song that's no longer playing (someone else already skipped).
        // (Compared the way listeners see songs: their copies went through cleanShared.)
        const seen = (t) => cleanShared(shareTrack(t))?.id;
        if (seen(this.player.current) !== str(m.trackId, 120)) return;
        const detail = { action, pos, from: { name: str(m.from?.name, 40) || 'A listener' } };
        if (action === 'move') {
          const p = this.player;
          const from = Number.isInteger(m.fromIndex) ? m.fromIndex : -1;
          const to = Number.isInteger(m.toIndex) ? m.toIndex : -1;
          const up = p.upcoming(25);
          // Only songs listeners can see (the next 25), and only if the list hasn't changed under them.
          if (from < 0 || to < 0 || from >= up.length || to >= up.length || seen(up[from]) !== str(m.id, 120)) return;
          Object.assign(detail, { from: p.index + 1 + from, to: p.index + 1 + to, title: up[from].title, by: detail.from });
        }
        if (action === 'remove') {
          const p = this.player;
          const from = Number.isInteger(m.fromIndex) ? m.fromIndex : -1;
          const up = p.upcoming(25);
          if (from < 0 || from >= up.length || seen(up[from]) !== str(m.id, 120)) return;
          Object.assign(detail, { at: p.index + 1 + from, title: up[from].title });
        }
        this.dispatchEvent(new CustomEvent('control', { detail }));
        return;
      }
      case 'blend': {
        // Blend: someone asks, those who agree share a taste snapshot (see blend in app.js).
        const op = ['ask', 'share', 'no'].includes(m.op) ? m.op : null;
        const id = typeof m.id === 'string' && /^[0-9a-f]{8,32}$/.test(m.id) ? m.id : null;
        const from = { id: str(m.from?.id, 64), name: str(m.from?.name, 40) || 'A listener' };
        if (!op || !id || !from.id) return;
        const detail = { op, id, from };
        if (op === 'share') {
          detail.snap = (Array.isArray(m.snap) ? m.snap : []).slice(0, BLEND_MAX).map((x) => {
            const track = cleanShared(x?.track);
            if (!track) return null;
            const w = Number.isFinite(+x.w) ? Math.min(Math.max(0, +x.w), 1000) : 1;
            return { track, w, liked: x.liked === true, plays: Number.isFinite(+x.plays) ? Math.min(Math.max(0, Math.round(+x.plays)), 100000) : 0 };
          }).filter(Boolean);
        }
        this.dispatchEvent(new CustomEvent('blend', { detail }));
        return;
      }
      case 'notice':
        if (this.role === 'guest' && typeof m.text === 'string') this.dispatchEvent(new CustomEvent('notice', { detail: str(m.text, 200) }));
        return;
      case 'chat':
      case 'react':
        this.dispatchEvent(new CustomEvent(m.t, { detail: m }));
        return;
      case 'host-away':
        if (this.role === 'guest') {
          this.status = 'host-away';
          this._emit();
        }
        return;
      case 'host-back':
        if (this.role === 'guest') {
          this.status = 'live';
          this._emit();
        }
        return;
      case 'end':
        if (this.role === 'guest') {
          this._closing = true;
          this._teardown();
          this.player.locked = false;
          this._reset();
          this._emit();
          this.dispatchEvent(new CustomEvent('ended'));
        }
        return;
      case 'warn':
        this.dispatchEvent(new CustomEvent('warn', { detail: m.message || 'Slow down' }));
        return;
      case 'error':
        return this._fatal(m.message || 'The session ended.');
    }
  }

  // ---------------------------------------------------------------- blend
  get canBlend() {
    return this.active && this.relayFeatures.has('blend');
  }
  /** Asks everyone in the session to blend tastes. */
  blendAsk(id) {
    this._send({ t: 'blend', op: 'ask', id });
  }
  /** Shares a taste snapshot ([{ track, w, liked, plays }]) for blend `id`. */
  blendShare(id, snap) {
    this._send({
      t: 'blend', op: 'share', id,
      snap: snap.slice(0, BLEND_MAX).map((x) => ({ track: shareTrack(x.track), w: x.w, liked: !!x.liked, plays: x.plays || 0 }))
    });
  }
  blendDecline(id) {
    this._send({ t: 'blend', op: 'no', id });
  }

  // ---------------------------------------------------------------- host
  /** Tells listeners something happened (e.g. who skipped). */
  notice(text) {
    if (this.role === 'host') this._send({ t: 'notice', text: String(text).slice(0, 200) });
  }

  _sendMeta() {
    this._send({
      t: 'meta',
      hostName: this.name || 'Host',
      allowSuggestions: this.allowSuggestions,
      allowControl: this.allowControl,
      allowReorder: this.allowReorder,
      spotifyClientId: this.hostSpotifyClientId || ''
    });
  }

  _schedulePublish() {
    clearTimeout(this._pubTimer);
    this._pubTimer = setTimeout(() => this._publish(), 120);
  }

  _publish() {
    if (this.role !== 'host') return;
    const p = this.player;
    const t = p.current;
    this._epoch ??= randomHex(4);
    this._send({
      t: 'state',
      epoch: this._epoch,
      seq: ++this._seq,
      track: this._shareWithBy(t),
      playing: !!(t && p.playing && !p.loading),
      loading: !!p.loading,
      pos: t ? p.livePosition() : 0,
      at: this.serverNow(),
      upcoming: p.upcoming(25).map((x) => this._shareWithBy(x))
    });
  }

  /**
   * Who put a song in the host's queue: the listener who sent it, or else the host (autoplay's
   * picks have no one). Shown beside each song in the queue.
   */
  addedBy(t) {
    if (!t) return '';
    return t._addedBy || (t.autoplay ? '' : this.name || 'Host');
  }

  _shareWithBy(t) {
    const o = shareTrack(t);
    const by = this.addedBy(t);
    if (o && by) o.by = by;
    return o;
  }

  // ---------------------------------------------------------------- guest
  /**
   * Plays the host's current song from somewhere else: because it failed to play from where it was
   * (`reject` false: that whole service is skipped for this song), or because the match was the
   * wrong song (`reject` true: just that match is). Returns what plays now, or null if nothing else
   * was found; a wrong match keeps playing rather than going silent.
   */
  async rematch({ reject = false } = {}) {
    const m = this.latest;
    if (this.role !== 'guest' || !m?.track || this._resolving) return null;
    const key = this.followKey;
    const was = this.playingAs;
    if (!reject && was) {
      this._avoid.add(was.source);
      if (this._avoid.size > 3) return null;
    }
    this._resolving = true;
    try {
      let mine = null;
      try {
        mine = await this.resolve(m.track, { avoid: [...this._avoid], reject: reject ? was : null });
      } catch (e) {
        console.warn('resolve', e);
      }
      if (this.followKey !== key || this.role !== 'guest') return null;
      if (!mine) {
        if (!reject) {
          this.unavailable = m.track;
          this.playingAs = null;
          this.player.stopAll();
          this._emit();
        }
        return null;
      }
      this.playingAs = mine;
      this.unavailable = null;
      this._lastFix = now();
      this._emit();
      await this.player.follow(mine, () => this.expected(), this.latest.playing || this.latest.loading);
      this._lastFix = now();
      return mine;
    } finally {
      this._doneResolving(key);
    }
  }

  _doneResolving(key) {
    if (this.followKey !== key) return;
    this._resolving = false;
    const failed = this._failedId;
    this._failedId = null;
    if (failed && failed === this.playingAs?.id && !this.unavailable) {
      this.rematch().catch((err) => console.warn('rematch', err));
    }
  }

  /** Where the host is right now, in seconds. */
  expected(m = this.latest) {
    if (!m) return 0;
    const pos = m.playing ? m.pos + (this.serverNow() - m.at) / 1000 : m.pos;
    const dur = (m.track?.durationMs || 0) / 1000;
    return Math.max(0, dur ? Math.min(pos, dur) : pos);
  }

  async _follow() {
    if (this.role !== 'guest' || !this.latest) return;
    const m = this.latest;
    const p = this.player;

    if (!m.track) {
      if (p.current) p.stopAll();
      this.followKey = null;
      return;
    }

    if (m.track.id !== this.followKey) {
      const key = (this.followKey = m.track.id);
      this.unavailable = null;
      this._avoid = new Set();
      this._failedId = null;
      this._resolving = true;
      try {
        let mine = null;
        try {
          mine = await this.resolve(m.track);
        } catch (e) {
          console.warn('resolve', e);
        }
        if (this.followKey !== key || this.role !== 'guest') return; // host moved on meanwhile
        if (!mine) {
          this.playingAs = null;
          this.unavailable = m.track;
          p.stopAll();
          this._emit();
          return;
        }
        this.playingAs = mine;
        this._lastFix = now();
        this._emit();
        // startSecFn is evaluated when playback can actually begin, so loading time is absorbed.
        await p.follow(mine, () => this.expected(), this.latest.playing || this.latest.loading);
        this._lastFix = now();
      } finally {
        this._doneResolving(key);
      }
      return;
    }

    if (this._resolving || this.unavailable || p.loading || !p.current) return;

    // Host is loading the next track's audio: hold.
    const hostPlaying = m.playing;
    if (!m.loading && hostPlaying !== p.playing) {
      p.setPlaying(hostPlaying).catch(() => {});
      this._lastFix = now();
      return;
    }

    const target = this.expected();
    const drift = p.livePosition() - target;
    const spotify = p.mode === 'spotify';
    // Spotify's reported position is coarse and seeking it is slow, so allow more slack there.
    const threshold = hostPlaying ? (spotify ? 1.5 : 0.35) : 1.0;
    const cooldown = spotify ? 6000 : 2500;
    if (Math.abs(drift) > threshold && now() - this._lastFix > cooldown) {
      this._lastFix = now();
      p.syncSeek(target + (spotify && hostPlaying ? 0.3 : 0));
    }
  }
}

function normalizeRelay(r) {
  let s = String(r || '').trim().replace(/\/+$/, '');
  if (s && !/^https?:\/\//i.test(s)) s = `https://${s}`;
  return s;
}
