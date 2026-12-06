// "Play Spotify inside Tempo": Spotify's Web Playback SDK turns Tempo itself into a Spotify Connect
// device, so the Spotify app doesn't need to be open. Playback is Spotify's web quality (not
// lossless) and needs Premium. The rest of Tempo talks to it like any other Connect device.
import { api } from './api.js';

const SDK_URL = 'https://sdk.scdn.co/spotify-player.js';
let sdkLoad = null;

function loadSdk() {
  if (window.Spotify?.Player) return Promise.resolve();
  sdkLoad ??= new Promise((resolve, reject) => {
    window.onSpotifyWebPlaybackSDKReady = () => resolve();
    const s = document.createElement('script');
    s.src = SDK_URL;
    s.async = true;
    s.onerror = () => {
      sdkLoad = null;
      reject(new Error('Couldn’t load Spotify’s player. Check your internet connection.'));
    };
    document.head.appendChild(s);
  });
  return sdkLoad;
}

/** The name Spotify shows for Tempo's in-app player (Spotify Connect device list). */
export const IN_APP_NAME = 'Tempo Player (in-app)';

export class InAppSpotify extends EventTarget {
  constructor() {
    super();
    this.status = 'off'; // off | loading | ready | error
    this.error = '';
    this.deviceId = null;
    this.player = null;
    this._waiters = [];
  }

  async enable(volume = 1) {
    if (this.player) return this.status === 'ready' ? this.deviceId : this.waitReady();
    this._set('loading');
    try {
      await loadSdk();
    } catch (e) {
      return this._fail(e.message);
    }
    const player = new window.Spotify.Player({
      name: IN_APP_NAME,
      volume,
      getOAuthToken: (cb) => api.spotify.token().then(cb, (e) => this._fail(e.message))
    });
    this.player = player;
    player.addListener('ready', ({ device_id }) => {
      this.deviceId = device_id;
      this._set('ready');
      this._waiters.splice(0).forEach((w) => w.resolve(device_id));
    });
    player.addListener('not_ready', () => {
      // Spotify dropped the device (network blip); it reconnects by itself and fires 'ready' again.
      this.deviceId = null;
      this._set('loading');
    });
    player.addListener('initialization_error', ({ message }) =>
      this._fail(`This computer can’t play protected Spotify audio inside Tempo (${message}). Switch Settings → Spotify playback back to “Use the Spotify app”.`));
    player.addListener('authentication_error', ({ message }) =>
      this._fail(`Spotify sign-in for in-app playback failed (${message}). Disconnect and reconnect Spotify in Settings.`));
    player.addListener('account_error', () => this._fail('Playing Spotify inside Tempo requires Spotify Premium.'));
    player.addListener('playback_error', ({ message }) => this.dispatchEvent(new CustomEvent('error', { detail: `Spotify: ${message}` })));
    player.addListener('autoplay_failed', () => this.dispatchEvent(new CustomEvent('error', { detail: 'Click anywhere in Tempo to allow Spotify playback.' })));

    // Browsers only allow audio after a user gesture; any click in Tempo counts.
    const activate = () => player.activateElement?.();
    document.addEventListener('pointerdown', activate, { once: true, capture: true });

    const ok = await player.connect();
    if (!ok) return this._fail('Spotify’s in-app player didn’t connect.');
    return this.waitReady();
  }

  disable() {
    try {
      this.player?.disconnect();
    } catch { /* already gone */ }
    this.player = null;
    this.deviceId = null;
    this._waiters.splice(0).forEach((w) => w.reject(new Error('In-app Spotify playback was turned off.')));
    this._set('off');
  }

  waitReady(ms = 15000) {
    if (this.status === 'ready') return Promise.resolve(this.deviceId);
    if (this.status === 'error') return Promise.reject(new Error(this.error));
    return new Promise((resolve, reject) => {
      const w = { resolve, reject };
      this._waiters.push(w);
      setTimeout(() => {
        const i = this._waiters.indexOf(w);
        if (i >= 0) {
          this._waiters.splice(i, 1);
          reject(new Error('Spotify’s in-app player is taking too long to start.'));
        }
      }, ms);
    });
  }

  /**
   * What the in-app player is playing, read from the player itself, so it costs no request to
   * Spotify. Shaped like api.spotify.state(); null when it has nothing to say.
   */
  async state() {
    const s = await this.player?.getCurrentState().catch(() => null);
    const cur = s?.track_window?.current_track;
    if (!cur) return null;
    return { uri: cur.linked_from?.uri || cur.uri, progressMs: s.position, durationMs: s.duration || cur.duration_ms, isPlaying: !s.paused };
  }

  setVolume(v) {
    this.player?.setVolume(Math.max(0, Math.min(1, v))).catch?.(() => {});
  }

  _fail(msg) {
    this.error = msg;
    this.deviceId = null;
    try {
      this.player?.disconnect();
    } catch { /* ignore */ }
    this.player = null;
    this._set('error');
    this._waiters.splice(0).forEach((w) => w.reject(new Error(msg)));
    this.dispatchEvent(new CustomEvent('error', { detail: msg }));
    return null;
  }

  _set(status) {
    this.status = status;
    this.dispatchEvent(new Event('change'));
  }
}
