import { api, listen, coverUrl } from './api.js';
import { Player, pickSpotifyDevice } from './player.js';
import { Group, parseInvite, BLEND_MAX } from './group.js';
import { InAppSpotify } from './spotify-sdk.js';
import { rank, queryFor, describe, sameRecording, norm } from './match.js';

// ---------------------------------------------------------------- helpers
const $ = (s, el = document) => el.querySelector(s);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const fmt = (sec) => {
  if (!isFinite(sec) || sec < 0) sec = 0;
  const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = Math.floor(sec % 60);
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}` : `${m}:${String(s).padStart(2, '0')}`;
};
// Single quotes: this goes inside style="..." attributes, where a double quote would end the attribute.
const cssUrl = (u) =>
  u ? `url('${String(u).replace(/["'\\\s<>()]/g, (c) => '%' + c.charCodeAt(0).toString(16).toUpperCase().padStart(2, '0'))}')` : 'none';

const I = {
  play: '<svg viewBox="0 0 24 24"><path d="M8 5v14l11-7z"/></svg>',
  shuffle: '<svg viewBox="0 0 24 24"><path d="M17 3l4 4-4 4V8h-2.2l-3 3.6-1-1.2L13.6 6.5H17V3ZM3 6.5h4.4l9 10.5H17v-3l4 4-4 4v-3.5h-1.4l-9-10.5H3v-1.5Zm0 11h3.6l2.6-3 1 1.2-2.9 3.3H3V17.5Z"/></svg>',
  queue: '<svg viewBox="0 0 24 24"><path d="M11 5h2v6h6v2h-6v6h-2v-6H5v-2h6z"/></svg>',
  next: '<svg viewBox="0 0 24 24"><path d="M3 6h11v1.5H3V6Zm0 5h11v1.5H3V11Zm0 5h7v1.5H3V16Zm13-3 5 3.5-5 3.5v-7Z"/></svg>',
  folder: '<svg viewBox="0 0 24 24"><path d="M3 5h6l2 2h10v12H3V5Zm1.5 1.5v11h15v-9h-9.1l-2-2H4.5Z"/></svg>',
  trash: '<svg viewBox="0 0 24 24"><path d="M9 3h6l1 2h4v1.5H4V5h4l1-2Zm-3 5h12l-1 13H7L6 8Zm1.6 1.5.8 10h7.2l.8-10H7.6Z"/></svg>',
  link: '<svg viewBox="0 0 24 24"><path d="M14 4h6v6h-1.5V6.6l-7.2 7.2-1.1-1.1 7.2-7.2H14V4ZM5 6h6v1.5H6.5v10h10V13H18v6H5V6Z"/></svg>',
  download: '<svg viewBox="0 0 24 24"><path d="M11 4h2v8.2l3-3 1.4 1.4L12 16 6.6 10.6 8 9.2l3 3V4ZM5 18h14v2H5z"/></svg>',
  disc: '<svg viewBox="0 0 24 24"><path d="M12 3a9 9 0 1 1 0 18 9 9 0 0 1 0-18Zm0 1.5a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15Zm0 5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5Z"/></svg>',
  heart: '<svg viewBox="0 0 24 24"><path d="M12 20C12 20 4.5 15.4 2.7 10.8 1.5 7.6 3.6 4.5 6.8 4.5 8.8 4.5 11.2 5.6 12 7.2 12.8 5.6 15.2 4.5 17.2 4.5 20.4 4.5 22.5 7.6 21.3 10.8 19.5 15.4 12 20 12 20Z"/></svg>',
  list: '<svg viewBox="0 0 24 24"><path d="M4 6h16v1.5H4V6Zm0 5h16v1.5H4V11Zm0 5h10v1.5H4V16Z"/></svg>',
  grip: '<svg viewBox="0 0 24 24"><path d="M9 5.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0Zm0 6.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0Zm-1.5 8a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3ZM18 5.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0ZM16.5 13.5a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3ZM18 18.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0Z"/></svg>',
  clock: '<svg viewBox="0 0 24 24"><path d="M12 3a9 9 0 1 1 0 18 9 9 0 0 1 0-18Zm0 1.5a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15Zm-.75 2.5h1.5v4.7l3.4 2-.75 1.3-4.15-2.45V7Z"/></svg>',
  wave: '<svg viewBox="0 0 24 24"><path d="M3 11h2v2H3v-2Zm4-3h2v8H7V8Zm4-4h2v16h-2V4Zm4 4h2v8h-2V8Zm4 3h2v2h-2v-2Z"/></svg>',
  upload: '<svg viewBox="0 0 24 24"><path d="M12 3l5 5h-3.5v6h-3V8H7l5-5Zm-7 13h2v3h10v-3h2v5H5v-5Z"/></svg>',
  search: '<svg viewBox="0 0 24 24"><path d="M10.5 4a6.5 6.5 0 1 0 4.03 11.6l4.43 4.43 1.06-1.06-4.43-4.43A6.5 6.5 0 0 0 10.5 4Zm0 1.5a5 5 0 1 1 0 10 5 5 0 0 1 0-10Z"/></svg>',
  mixAdd: '<svg viewBox="0 0 24 24"><path d="M3 5h12v1.5H3V5Zm0 4.5h12V11H3V9.5ZM3 14h7v1.5H3V14Zm14-1h1.5v3h3v1.5h-3v3H17v-3h-3V16h3v-3Z"/></svg>',
  mix: '<svg viewBox="0 0 24 24"><path d="M9 4h11v11.5a3 3 0 1 1-1.5-2.6V8.5h-8V17a3 3 0 1 1-1.5-2.6V4Zm1.5 1.5V7h8V5.5h-8ZM7.5 15.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Zm10-.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Z"/></svg>',
  minus: '<svg viewBox="0 0 24 24"><path d="M5 11.25h14v1.5H5z"/></svg>',
  edit: '<svg viewBox="0 0 24 24"><path d="m15.6 3.6 4.8 4.8L9 19.8H4.2V15L15.6 3.6Zm0 2.1L5.7 15.6v2.7h2.7l9.9-9.9-2.7-2.7Z"/></svg>',
  follow: '<svg viewBox="0 0 24 24"><path d="M9 4a3.5 3.5 0 1 1 0 7 3.5 3.5 0 0 1 0-7Zm0 1.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM2.5 19c0-3.3 2.9-5.5 6.5-5.5 1.2 0 2.3.2 3.2.7l-.8 1.3c-.7-.3-1.5-.5-2.4-.5-2.9 0-5 1.7-5 4v1H2.5v-1ZM18 12h1.5v3h3v1.5h-3v3H18v-3h-3V15h3v-3Z"/></svg>',
  users: '<svg viewBox="0 0 24 24"><path d="M9 4a3.5 3.5 0 1 1 0 7 3.5 3.5 0 0 1 0-7Zm0 1.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM2.5 19c0-3.3 2.9-5.5 6.5-5.5s6.5 2.2 6.5 5.5V20H14v-1c0-2.3-2.1-4-5-4s-5 1.7-5 4v1H2.5v-1Z"/></svg>',
  radar: '<svg viewBox="0 0 24 24"><path d="M12 3a9 9 0 0 1 9 9h-1.5A7.5 7.5 0 1 0 12 19.5V21a9 9 0 0 1 0-18Zm0 4a5 5 0 0 1 5 5h-1.5A3.5 3.5 0 1 0 12 15.5V17a5 5 0 0 1 0-10Zm0 3.5a1.5 1.5 0 1 1 0 3 1.5 1.5 0 0 1 0-3Zm6.6 5.4 1.1 1.1-2.7 2.7 2.7 2.7-1.1 1.1-3.8-3.8 3.8-3.8Z"/></svg>',
  chev: '<svg viewBox="0 0 24 24"><path d="m8.6 5.4 6.6 6.6-6.6 6.6-1.1-1.1 5.5-5.5-5.5-5.5z"/></svg>',
  copy: '<svg viewBox="0 0 24 24"><path d="M8 3h11v13h-2V5H8V3ZM5 7h10v14H5V7Zm1.5 1.5v11h7v-11h-7Z"/></svg>'
};

function toast(msg, { error = false, ms = 4500 } = {}) {
  const el = document.createElement('div');
  el.className = 'toast' + (error ? ' error' : '');
  el.textContent = msg;
  $('#toasts').appendChild(el);
  setTimeout(() => el.remove(), ms);
  return el;
}
function progressToast(label) {
  const el = document.createElement('div');
  el.className = 'toast';
  el.innerHTML = `<div class="t-label"></div><div class="bar"><i></i></div>`;
  $('.t-label', el).textContent = label;
  $('#toasts').appendChild(el);
  return {
    set(p, text) {
      $('.bar i', el).style.width = `${Math.round(p * 100)}%`;
      if (text) $('.t-label', el).textContent = text;
    },
    done(text, ms = 2500) {
      this.set(1, text);
      setTimeout(() => el.remove(), ms);
    }
  };
}
const guard = (fn) => async (...a) => {
  try {
    return await fn(...a);
  } catch (e) {
    toast(e.message, { error: true });
  }
};

// ---------------------------------------------------------------- state
const player = new Player();
const group = new Group(player, (t, opts) => resolveForMe(t, opts));
group.getAvatar = () => state.settings?.groupAvatar || '';
const inApp = new InAppSpotify();
player.inApp = inApp;
const state = {
  settings: null,
  local: [],
  mixes: [],
  sp: { connected: false, playlists: [] },
  sc: { connected: false, playlists: [] },
  view: { type: 'local' },
  tracks: [],
  next: null,
  loader: null,
  filter: '',
  searchQuery: '',
  searchChip: 'all',
  viewToken: 0,
  radarUnseen: 0
};

const localNorm = (t) => ({ ...t, artwork: coverUrl(t.artworkFile) });

// ---------------------------------------------------------------- sidebar
function navItem({ view, icon, label, count, sub, also = [] }) {
  const active = (view.type === state.view.type && (view.id ?? null) === (state.view.id ?? null)) || also.includes(state.view.type);
  return `<button class="nav-item${sub ? ' sub' : ''}${active ? ' active' : ''}" data-view='${esc(JSON.stringify(view))}'>
    ${icon || ''}<span>${esc(label)}</span>${count != null ? `<span class="count">${count}</span>` : ''}</button>`;
}

function renderNav() {
  const sp = state.sp, sc = state.sc;
  const collapsed = new Set(state.settings?.navCollapsed || []);
  // A collapsed section still shows the page you're on, so you never lose your place.
  const section = (key, title, color, extra, items) => {
    const shut = collapsed.has(key);
    const shown = shut ? items.filter((h) => h.includes('nav-item sub active') || h.includes('nav-item active')) : items;
    return `<div class="nav-section${shut ? ' collapsed' : ''}">
      <div class="nav-title" data-toggle="${key}" title="${shut ? 'Show' : 'Hide'} ${esc(title)}"><span><i class="chev">${I.chev}</i><i class="dot" style="background:${color}"></i>${esc(title)}</span>${extra}</div>
      ${shown.join('')}
    </div>`;
  };
  const mixItems = state.mixes.length
    ? state.mixes.map((m) => navItem({ view: { type: 'mix', id: m.id, name: m.name }, icon: I.mix, label: m.name, count: m.count }))
    : [`<button class="nav-item connect" data-action="mix-new">New mix</button>`];
  const localItems = [
    // Both services' likes in one list (only worth it with both connected).
    ...(sp.connected && sc.connected ? [navItem({ view: { type: 'all-likes' }, icon: I.heart, label: 'All likes' })] : []),
    navItem({ view: { type: 'local' }, icon: I.disc, label: 'All tracks', count: state.local.length }),
    navItem({ view: { type: 'local-lossless' }, icon: I.wave, label: 'Lossless', count: state.local.filter((t) => t.lossless).length }),
    `<button class="nav-item" data-action="import">${I.upload}<span>Import files…</span></button>`
  ];
  const spItems = sp.connected
    ? [navItem({ view: { type: 'sp-liked' }, icon: I.heart, label: 'Liked Songs' }),
       navItem({ view: { type: 'sp-playlists' }, icon: I.list, label: 'Playlists', count: sp.playlists.length || null, also: ['sp-pl'] }),
       navItem({ view: { type: 'sp-following' }, icon: I.users, label: 'Following' })]
    : [`<button class="nav-item connect" data-action="sp-connect">Connect Spotify</button>`];
  const scItems = sc.connected
    ? [navItem({ view: { type: 'sc-likes' }, icon: I.heart, label: 'Likes' }),
       navItem({ view: { type: 'sc-playlists' }, icon: I.list, label: 'Playlists', count: sc.playlists.length || null, also: ['sc-pl'] }),
       navItem({ view: { type: 'sc-following' }, icon: I.users, label: 'Following' })]
    : [`<button class="nav-item connect" data-action="sc-connect">${sc.invite ? 'Sign in to see your likes' : 'Connect SoundCloud'}</button>`];
  const who = (x) => (x.connected ? `<span class="who">${esc(x.name || '')}</span>` : '');
  const radarItems = sp.connected || sc.connected
    ? [navItem({ view: { type: 'radar' }, icon: I.radar, label: 'Release Radar', count: state.radarUnseen || null }),
       navItem({ view: { type: 'genres' }, icon: I.wave, label: 'Genres', also: ['tag'] })]
    : [];
  $('#nav').innerHTML =
    (radarItems.length ? section('discover', 'Discover', 'var(--accent)', '', radarItems) : '') +
    section('mixes', 'Mixes', 'var(--accent)', `<button class="nav-add" data-action="mix-new" title="New mix">+</button>`, mixItems) +
    section('local', 'Your music', 'var(--local)', '', localItems) +
    section('spotify', 'Spotify', 'var(--spotify)', who(sp), spItems) +
    section('soundcloud', 'SoundCloud', 'var(--soundcloud)', who(sc), scItems);
  $('.settings-link').classList.toggle('active', state.view.type === 'settings');
}

const toggleSection = guard(async (key) => {
  const set = new Set(state.settings.navCollapsed || []);
  set.has(key) ? set.delete(key) : set.add(key);
  state.settings.navCollapsed = [...set];
  renderNav();
  await api.settings.set({ navCollapsed: [...set] });
});

document.addEventListener('click', (e) => {
  const tog = e.target.closest('[data-toggle]');
  if (tog && !e.target.closest('[data-action]')) return toggleSection(tog.dataset.toggle);
  const nav = e.target.closest('[data-view]');
  if (nav && (nav.closest('.sidebar'))) {
    const v = nav.dataset.view === 'settings' ? { type: 'settings' } : JSON.parse(nav.dataset.view);
    return go(v, { fresh: true });
  }
  const act = e.target.closest('[data-action]');
  if (act) {
    const a = act.dataset.action;
    if (a === 'import') return importFiles();
    if (a === 'add-folder') return addFolder();
    if (a === 'sp-connect') return state.settings.spotifyClientId ? go({ type: 'settings' }) : setupSpotify();
    if (a === 'sc-connect') {
      if (!state.sc.canSignIn) return go({ type: 'settings' });
      return api.soundcloud.login().then(refreshServices).then(() => toast('Connected'), (e) => toast(e.message, { error: true }));
    }
    if (a === 'mix-new') return newMix();
    if (a === 'mix-add-all') return addViewToMix(act);
    if (a === 'follow') return toggleFollow(act);
    if (a === 'tag-sort') return setTagSort(act.dataset.sort);
    if (a === 'sort-added') return setSortAdded(!!act.dataset.sort);
    if (a === 'album-sort') return setAlbumSort(act.dataset.sort);
    if (a === 'radar-kind') return setRadarKind(act.dataset.kind);
    if (a === 'radar-features') return toggleRadarFeatures();
    if (a === 'radar-refresh') return refreshRadar();
    if (a === 'radar-spotify') return checkRadarSpotify();
    if (a === 'artist-more') return moreArtistReleases(act);
    if (a === 'mix-rename') return renameMix();
    if (a === 'mix-delete') return deleteMix();
    if (a === 'history-clear') return clearHistory();
  }
});

// ---------------------------------------------------------------- views
const VIEWS = {
  local: () => ({
    kicker: 'Library', title: 'Your music', icon: I.disc, tint: '',
    sub: `${state.local.length} tracks · ${state.local.filter((t) => t.lossless).length} lossless`,
    actions: `<button class="btn" data-action="import">${I.upload}Import files</button><button class="btn" data-action="add-folder">${I.folder}Add folder</button>`,
    static: () => state.local,
    empty: `<div class="empty">${I.upload}<h3>Your library is empty</h3><p>Drop audio files or folders anywhere on this window, or import them.<br>FLAC, ALAC, WAV and AIFF play untouched at their native resolution.</p>
      <div class="vh-actions"><button class="btn primary" data-action="import">${I.upload}Import files</button><button class="btn" data-action="add-folder">${I.folder}Add a folder</button></div></div>`
  }),
  'local-lossless': () => ({
    kicker: 'Library', title: 'Lossless', icon: I.wave, tint: '',
    sub: 'FLAC, ALAC, WAV and AIFF files',
    static: () => state.local.filter((t) => t.lossless),
    empty: `<div class="empty">${I.wave}<h3>No lossless files yet</h3><p>Import FLAC, ALAC, WAV or AIFF files to see them here.</p></div>`
  }),
  'sp-liked': () => ({ kicker: 'Spotify', title: 'Liked Songs', icon: I.heart, tint: 'spotify', sub: 'Plays through Spotify Connect', load: (c) => api.spotify.saved(c).then(markLiked) }),
  'sp-pl': (v) => v.readable === false
    ? {
        kicker: 'Spotify playlist', title: v.name, art: v.artwork, tint: 'spotify', noMixAll: true, filter: false, playLabel: 'Play on Spotify',
        sub: `${v.owner ? `By ${v.owner} · ` : ''}${v.count != null ? `${v.count} songs · ` : ''}Plays as a whole on Spotify`,
        static: () => [],
        empty: `<div class="empty">${I.list}<h3>Spotify doesn't let Tempo see the songs in this playlist</h3>
          <p>Since 2026, Spotify only shares the song list of playlists you own or collaborate on with apps like Tempo.<br>
          You can still press <b>Play on Spotify</b> or <b>Shuffle</b> above: Spotify plays it and Tempo follows along, including in Listen together.</p>
          <p>To add its songs to a mix or the queue, make it yours: in the Spotify app, open the playlist, then <b>⋯ → Add to other playlist → New playlist</b>.<br>The copy appears here with all its songs.</p></div>`
      }
    : { kicker: 'Spotify playlist', title: v.name, art: v.artwork, tint: 'spotify', sub: 'Plays through Spotify Connect', load: (c) => api.spotify.playlist(v.id, c) },
  // Spotify's Liked Songs and your SoundCloud likes together, newest like first, each song once.
  // Pages come from each service as the list needs them, so it costs no more than opening both.
  'all-likes': () => {
    let src, shown, byIsrc, byTitle, turn;
    const SOURCES = { sp: ['Spotify', (c) => api.spotify.saved(c)], sc: ['SoundCloud', (c) => api.soundcloud.likes(c)] };
    const fill = async (k) => {
      const s = src[k];
      if (s.buf.length || s.done) return;
      try {
        const r = markLiked(await SOURCES[k][1](s.next));
        s.buf.push(...r.tracks);
        s.next = r.next;
        s.done = !r.next || !r.tracks.length;
      } catch (e) {
        // One service failing (a Spotify lockout, say) leaves the other's likes.
        s.done = true;
        toast(`Couldn't load your ${SOURCES[k][0]} likes: ${e.message}`, { error: true });
      }
    };
    const when = (t) => (t?.likedAt ? Date.parse(t.likedAt) : NaN);
    // The same song liked on both: by ISRC, or a sure match among songs with the same title.
    const twinOf = (t) => {
      if (t.isrc && byIsrc.has(t.isrc)) return byIsrc.get(t.isrc);
      return (byTitle.get(norm(t.title)) || []).find((x) => x.source !== t.source && sameRecording(x, t));
    };
    const remember = (t) => {
      if (t.isrc) byIsrc.set(t.isrc, t);
      const k = norm(t.title);
      byTitle.set(k, [...(byTitle.get(k) || []), t]);
    };
    return {
      kicker: 'Spotify + SoundCloud', title: 'All likes', icon: I.heart, sub: 'Everything you’ve liked on both, newest first',
      load: async (cursor) => {
        if (!cursor) {
          src = { sp: { buf: [], next: null, done: false }, sc: { buf: [], next: null, done: false } };
          shown = 0; byIsrc = new Map(); byTitle = new Map(); turn = 0;
        }
        const out = [];
        while (out.length < 50) {
          await Promise.all([fill('sp'), fill('sc')]);
          const a = src.sp.buf[0], b = src.sc.buf[0];
          if (!a && !b) break;
          let k = a ? 'sp' : 'sc';
          if (a && b) {
            const ta = when(a), tb = when(b);
            // SoundCloud's official API doesn't say when you liked something: take turns then.
            k = Number.isNaN(ta) || Number.isNaN(tb) ? (turn++ % 2 ? 'sc' : 'sp') : ta >= tb ? 'sp' : 'sc';
          }
          const t = src[k].buf.shift();
          const twin = twinOf(t);
          if (twin && twin.source !== t.source) continue;
          remember(t);
          out.push(t);
          shown++;
        }
        const more = src.sp.buf.length || src.sc.buf.length || !src.sp.done || !src.sc.done;
        return { tracks: out, next: more ? (cursor || 0) + 1 : null };
      }
    };
  },
  'sc-likes': () => ({ kicker: 'SoundCloud', title: 'Likes', icon: I.heart, tint: 'soundcloud', sub: 'Originals are used when the artist allows downloads', load: (c) => api.soundcloud.likes(c).then(markLiked) }),
  'sc-mine': () => ({ kicker: 'SoundCloud', title: 'My uploads', icon: I.upload, tint: 'soundcloud', load: (c) => api.soundcloud.mine(c) }),
  'sc-pl': (v) => ({
    kicker: v.kind === 'album' ? 'SoundCloud album' : 'SoundCloud playlist', title: v.name, art: v.artwork, tint: 'soundcloud',
    load: async (c) => {
      const r = await api.soundcloud.playlist(v.id, c);
      // Songs from an album remember it, so their cover opens it again (SoundCloud songs don't say).
      if (v.kind === 'album') for (const t of r.tracks) Object.assign(t, { album: t.album || v.name, scAlbum: { id: v.id, name: v.name, artwork: v.artwork } });
      return r;
    }
  }),
  tag: (v) => (v.tab === 'albums' ? tagAlbumsView(v.name) : v.tab === 'songs' ? tagSongsView(v.name) : tagView(v.name)),
  genres: () => genresView(),
  radar: () => radarView(),
  'sp-playlists': () => playlistsView('spotify'),
  'sc-playlists': () => playlistsView('soundcloud'),
  'sp-following': () => followingView('spotify'),
  'sc-following': () => followingView('soundcloud'),
  'sp-artist': (v) => {
    let data = null;
    const def = {
      // Albums and playlists sit below the songs, so the list grows only when asked (no endless scroll).
      manualMore: true,
      kicker: 'Spotify artist', title: v.name || 'Artist', tint: 'spotify', round: true, refreshHeader: true, filter: false,
      actions: followButton('spotify', v.id),
      sub: 'Popular songs',
      load: async () => {
        data = await api.spotify.artist(v.id);
        Object.assign(def, {
          title: data.name, art: data.artwork,
          sub: [(data.genres || []).slice(0, 3).join(', '), 'Popular songs'].filter(Boolean).join(' · ')
        });
        return { tracks: data.popular, next: null };
      },
      afterHeader: () => data && showTagChips('spotify', v.id, data.name),
      empty: `<div class="empty">${I.list}<h3>No popular songs found</h3><p>Spotify's search didn't return songs for this artist; their releases are below.</p></div>`,
      extra: () => {
        if (!data) return '';
        artistPage = { id: v.id, data, def };
        // The newest 10 albums and 10 singles come with the page; more of each, and compilations,
        // only when asked (artist and album pages have a small daily allowance at Spotify).
        const section = (title, group) => {
          const list = data.albums.filter((a) => a.type === group);
          const next = data.more?.[group];
          if (!list.length && next == null) return '';
          const more = next == null ? '' : `<div class="load-more"><button class="btn" data-action="artist-more" data-group="${group}">${list.length ? `More ${title.toLowerCase()}` : `Show ${title.toLowerCase()}`}</button></div>`;
          return (list.length ? cardGrid(title, list, 'sp-album') : `<section class="cards"><h3>${esc(title)}</h3></section>`) + more;
        };
        return section('Albums', 'album') + section('Singles and EPs', 'single') + section('Compilations', 'compilation');
      }
    };
    return def;
  },
  'sp-album': (v) => {
    const def = {
      kicker: v.kind === 'single' ? 'Single' : 'Album', title: v.name || 'Album', art: v.artwork, tint: 'spotify', refreshHeader: true,
      load: async (cursor) => {
        const r = await api.spotify.album(v.id, cursor);
        if (!cursor && r.album) {
          const a = r.album;
          Object.assign(def, {
            kicker: a.type === 'single' ? 'Single' : a.type === 'compilation' ? 'Compilation' : 'Album',
            title: a.name, art: a.artwork,
            subHtml: [r.artists.map((x) => `<a class="link" data-artist-sp="${esc(x.id)}" data-name="${esc(x.name)}">${esc(x.name)}</a>`).join(', '), esc(a.year), a.count ? `${a.count} songs` : ''].filter(Boolean).join(' · ')
          });
        }
        return { tracks: r.tracks, next: r.next };
      }
    };
    return def;
  },
  'sc-artist': (v) => {
    let data = null;
    // Latest uploads, Popular (website connection only), and what the artist liked and reposted:
    // both are public on SoundCloud, and a good way into music you wouldn't find otherwise.
    const tab = ['popular', 'likes', 'reposts'].includes(v.tab) ? v.tab : 'latest';
    const def = {
      // Albums and playlists sit below the songs, so the list grows only when asked (no endless scroll).
      manualMore: true,
      kicker: 'SoundCloud artist', title: v.name || 'Artist', tint: 'soundcloud', round: true, refreshHeader: true, filter: false,
      actions: followButton('soundcloud', v.id),
      empty: tab === 'likes' || tab === 'reposts'
        ? `<div class="empty">${I.list}<h3>No ${tab} to show</h3><p>${esc(v.name || 'This artist')} hasn't ${tab === 'likes' ? 'liked' : 'reposted'} any songs yet, or SoundCloud didn't share them.</p></div>`
        : undefined,
      load: async (cursor) => {
        if (!cursor) {
          data = await api.soundcloud.artist(v.id);
          const p = data.profile;
          const tabs = [['latest', 'Latest'], data.popular?.length ? ['popular', 'Popular'] : null, ['likes', 'Likes'], ['reposts', 'Reposts']]
            .filter(Boolean)
            .map(([k, label]) => `<button class="btn${tab === k ? ' on' : ''}" data-tab="${k}">${label}</button>`).join('');
          Object.assign(def, {
            title: p.name, art: p.artwork,
            kicker: tab === 'likes' ? 'SoundCloud artist · Likes' : tab === 'reposts' ? 'SoundCloud artist · Reposts' : 'SoundCloud artist',
            sub: [p.fullName && p.fullName !== p.name ? p.fullName : '', p.city, p.followers != null ? `${Number(p.followers).toLocaleString()} followers` : ''].filter(Boolean).join(' · '),
            actions: tabs + followButton('soundcloud', p.id || v.id) + (def.actions || '').replace(/<button[^>]*id="follow-btn"[\s\S]*?<\/button>/, '')
          });
          if (tab === 'popular') return { tracks: data.popular || [], next: null };
        }
        if (tab === 'likes') return api.soundcloud.artistLikes(v.id, cursor);
        if (tab === 'reposts') return api.soundcloud.artistReposts(v.id, cursor);
        return api.soundcloud.artistTracks(v.id, cursor);
      },
      afterHeader: () => data && showTagChips('soundcloud', v.id, data.profile.name, data.profile.link),
      extra: () => {
        if (!data || tab === 'likes' || tab === 'reposts') return '';
        return cardGrid('Albums', data.lists.filter((x) => x.type === 'album'), 'sc-pl') + cardGrid('Playlists', data.lists.filter((x) => x.type !== 'album'), 'sc-pl');
      }
    };
    return def;
  },
  'local-artist': (v) => {
    const mine = () => state.local.filter((t) => splitArtists(t.artist).some((a) => a.toLowerCase() === v.name.toLowerCase()));
    return {
      // Albums and playlists sit below the songs, so the list grows only when asked (no endless scroll).
      manualMore: true,
      kicker: 'Artist in your music', title: v.name, icon: I.disc, tint: 'local',
      sub: `${mine().length} songs`,
      static: mine,
      extra: () => {
        const albums = new Map();
        for (const t of mine()) if (t.album && !albums.has(t.album)) albums.set(t.album, { id: t.album, name: t.album, artwork: t.artwork, artist: v.name });
        return cardGrid('Albums', [...albums.values()], 'local-album');
      }
    };
  },
  'local-album': (v) => {
    // Same album name, in the folder(s) where this artist's copy lives: keeps compilations whole
    // without mixing two different artists' "Greatest Hits".
    const dir = (p) => String(p || '').replace(/[\\/][^\\/]*$/, '');
    const mine = () => {
      const named = state.local.filter((t) => t.album === v.name);
      const byArtist = (t) => v.artist && splitArtists(t.artist).some((a) => a.toLowerCase() === v.artist.toLowerCase());
      const dirs = new Set(named.filter(byArtist).map((t) => dir(t.path)));
      return (dirs.size ? named.filter((t) => dirs.has(dir(t.path))) : named)
        .sort((a, b) => (a.disc || 0) - (b.disc || 0) || (a.trackNo || 0) - (b.trackNo || 0));
    };
    return {
      kicker: 'Album in your music', title: v.name, art: mine()[0]?.artwork, icon: I.disc, tint: 'local',
      subHtml: [v.artist ? `<a class="link" data-artist-local="${esc(v.artist)}">${esc(v.artist)}</a>` : '', `${mine().length} songs`].filter(Boolean).join(' · '),
      static: mine
    };
  },
  history: () => ({
    kicker: 'Tempo', title: 'History', icon: I.clock, tint: '',
    sub: 'Songs you listened to for at least 30 seconds, newest first',
    actions: `<button class="btn danger" data-action="history-clear">${I.trash}Clear</button>`,
    load: async () => ({ tracks: await loadHistory(), next: null }),
    empty: `<div class="empty">${I.clock}<h3>Nothing here yet</h3><p>Songs you listen to for 30 seconds or more show up here, from Spotify, SoundCloud and your own files.</p></div>`
  }),
  mix: (v) => {
    const m = state.mixes.find((x) => x.id === v.id);
    const parts = m ? [m.spotify && `${m.spotify} Spotify`, m.soundcloud && `${m.soundcloud} SoundCloud`, m.local && `${m.local} yours`].filter(Boolean) : [];
    return {
      kicker: 'Mix', title: m?.name || v.name, icon: I.mix, tint: 'mix', isMix: true,
      sub: m ? `${m.count} track${m.count === 1 ? '' : 's'}${parts.length ? ' · ' + parts.join(' · ') : ''}` : '',
      actions: `<button class="btn" data-action="mix-rename">${I.edit}Rename</button><button class="btn danger" data-action="mix-delete">${I.trash}Delete</button>`,
      load: async () => ({ tracks: (await api.mixes.get(v.id)).tracks.map(restoreMixTrack), next: null }),
      empty: `<div class="empty">${I.mix}<h3>This mix is empty</h3><p>Open a Spotify playlist, your SoundCloud likes or your own music and press <b>Add all to mix</b>,<br>or use the ${I.mixAdd} button on any song.</p></div>`
    };
  }
};

const history = [];
/** Opens a view. Sidebar clicks start fresh; links (artists, albums) can be gone back from. */
function go(view, { back = false, fresh = false } = {}) {
  if (fresh) history.length = 0;
  else if (!back && state.view && JSON.stringify(state.view) !== JSON.stringify(view)) {
    history.push({ view: state.view, scroll: $('#content').scrollTop });
    if (history.length > 50) history.shift();
  }
  $('#btn-back').hidden = !history.length;
  state.view = view;
  state.filter = '';
  state.sortAdded = false;
  $('#view-extra').innerHTML = '';
  if (!back) $('#content').scrollTop = 0;
  renderNav();
  if (view.type === 'settings') return renderSettings();
  if (view.type === 'search') return renderSearch();
  renderList(VIEWS[view.type](view));
}

/** Albums, playlists and mixes: whole collections you might add to the queue in one go. */
const QUEUE_ALL = ['sp-album', 'local-album', 'sc-pl', 'sp-pl', 'mix'];
const canQueueAll = () => QUEUE_ALL.includes(state.view?.type) && state.view.readable !== false;

function header({ kicker, title, sub, subHtml, icon, art, actions = '', filter = true, playLabel = 'Play', round = false, noPlay = false }) {
  return `<div class="vh-art${round ? ' round' : ''}" style="background-image:${cssUrl(art)}">${art ? '' : icon || ''}</div>
    <div class="vh-text">
      <div class="vh-kicker">${esc(kicker)}</div>
      <div class="vh-title">${esc(title)}</div>
      <div class="vh-sub">${subHtml ?? esc(sub || '')}</div>
      <div class="vh-actions">
        ${noPlay ? '' : `<button class="btn primary" data-list="play">${I.play}${esc(playLabel)}</button>
        <button class="btn" data-list="shuffle">${I.shuffle}Shuffle</button>
        ${canQueueAll() ? `<button class="btn" data-list="queue" title="Add every song here to the end of the queue">${I.queue}Add to queue</button>` : ''}`}
        ${actions}
        ${canSortAdded() ? addedSortButtons() : ''}
        ${filter ? `<input class="filter" id="filter" placeholder="Search" value="${esc(state.filter)}" />` : ''}
      </div>
    </div>`;
}

async function renderList(def) {
  const token = ++state.viewToken;
  if (!def.isMix && !def.noMixAll) def.actions = (def.actions || '') + `<button class="btn" data-action="mix-add-all" title="Add every song here to a mix or one of your playlists">${I.mixAdd}Add all to mix</button>`;
  $('#content').className = 'content' + (def.tint ? ` tint-${def.tint}` : '');
  $('#view-header').innerHTML = header(def);
  syncFollowButton();
  state.loader = def.load || null;
  state.next = null;
  state.manualMore = !!def.manualMore;
  if (def.static) {
    state.tracks = def.static();
    drawTracks(def.empty);
    if (def.extra) $('#view-extra').innerHTML = def.extra();
    return;
  }
  state.tracks = [];
  $('#view-body').innerHTML = '<div class="spinner"></div>';
  try {
    const page = await def.load(null);
    if (token !== state.viewToken) return;
    state.tracks = page.tracks;
    state.next = page.next;
    if (def.refreshHeader) $('#view-header').innerHTML = header(def), syncFollowButton();
    def.afterHeader?.();
    drawTracks(def.empty || `<div class="empty">${I.list}<h3>Nothing here</h3></div>`);
    if (def.extra) $('#view-extra').innerHTML = def.extra();
  } catch (e) {
    if (token !== state.viewToken) return;
    $('#view-body').innerHTML = `<div class="empty"><h3>Couldn't load this</h3><p>${esc(e.message)}</p></div>`;
  }
}

function visibleTracks() {
  const f = state.filter.trim().toLowerCase();
  const list = state.sortAdded ? sortedByAdded(state.tracks) : state.tracks;
  if (!f) return list;
  return list.filter((t) => `${t.title} ${t.artist} ${t.album}`.toLowerCase().includes(f));
}

// ---------------------------------------------------------------- sort by date added
// Playlists (Spotify, SoundCloud) and mixes can be shown newest first. Spotify says when each song
// was added and mixes keep it; SoundCloud doesn't, but it adds songs to the end, so its playlists
// (and songs added to a mix before Tempo kept the date) go by their place in the list, last first.
const canSortAdded = () => {
  const v = state.view;
  return (v?.type === 'sp-pl' && v.readable !== false) || (v?.type === 'sc-pl' && v.kind !== 'album') || v?.type === 'mix';
};
const addedTime = (t) => (typeof t.addedAt === 'number' ? t.addedAt : t.addedAt ? Date.parse(t.addedAt) || 0 : 0);
let sortCache = { from: null, len: 0, out: [] };
function sortedByAdded(tracks) {
  if (sortCache.from === tracks && sortCache.len === tracks.length) return sortCache.out;
  const out = tracks.map((t, i) => [addedTime(t), i, t]).sort((a, b) => b[0] - a[0] || b[1] - a[1]).map((x) => x[2]);
  sortCache = { from: tracks, len: tracks.length, out };
  return out;
}
function addedSortButtons() {
  return `<button class="btn${state.sortAdded ? '' : ' on'}" data-action="sort-added" data-sort="" title="In the playlist's own order">Playlist order</button>` +
    `<button class="btn${state.sortAdded ? ' on' : ''}" data-action="sort-added" data-sort="1" title="Newest additions first">Recently added</button>`;
}
const setSortAdded = guard(async (on) => {
  if (on === state.sortAdded) return;
  // Newest first needs the whole list, so the rest of a long playlist is fetched first.
  if (on) await collectView({ evenFiltered: true });
  state.sortAdded = on;
  document.querySelectorAll('[data-action="sort-added"]').forEach((b) => b.classList.toggle('on', !!b.dataset.sort === on));
  drawTracks();
});

function qualityBadges(t) {
  if (t.source === 'musicbrainz') {
    return t._finding ? '<span class="badge">Finding…</span>' : '<span class="badge warn" title="Not found on Spotify, SoundCloud or in your music">Not on your services</span>';
  }
  if (t.source === 'local') {
    if (!t.playable) return `<span class="badge warn" title="${esc(t.unplayableReason)}">Unsupported</span>`;
    return `<span class="badge ${t.lossless ? 'hq' : ''}">${esc(t.quality)}</span>`;
  }
  if (t.source === 'soundcloud') {
    if (t.originalPlayable) return `<span class="badge orig" title="Artist provides the original file">Original ${esc((t.originalFormat || '').toUpperCase())}</span>`;
    if (t.access === 'preview') return `<span class="badge warn">Preview</span>`;
    if (viaSpotify(t)) return `<span class="badge sp" title="${esc(t.quality || 'SoundCloud won’t stream this here')}. Tempo plays Spotify’s copy of the same recording, if it has one.">Via Spotify</span>`;
    return `<span class="badge">AAC 160</span>`;
  }
  return `<span class="badge sp" title="Lossless when Spotify's Audio quality is set to Lossless">Connect</span>`;
}

// ---------------------------------------------------------------- likes
// Spotify songs go to Liked Songs, SoundCloud songs to your SoundCloud likes. Any song row has a
// heart (it stays visible once a song is liked), as does the player. What Tempo knows comes from
// your liked lists as they load, the player's check and your own clicks; rows don't ask each
// song's state, which would cost a request per song.
const likeState = new Map(); // "source:id" -> true | false
const likeKey = (t) => (t?.source === 'spotify' ? t.id : t?.source === 'soundcloud' ? t.urn : null);
const likeWhere = (t) => (t.source === 'spotify' ? 'Liked Songs' : 'your SoundCloud likes');
/** Liking needs you signed in to that service (a SoundCloud invite can play but not like). */
const canLike = (t) => !!likeKey(t) && (t.source === 'spotify' ? state.sp.connected : state.sc.connected);
const isLiked = (t) => likeState.get(`${t.source}:${likeKey(t)}`) === true;
/** A page of your own likes: everything on it is liked. */
function markLiked(page) {
  for (const t of page?.tracks || []) if (likeKey(t)) likeState.set(`${t.source}:${likeKey(t)}`, true);
  return page;
}
function likeCell(t) {
  if (!canLike(t)) return '';
  const on = isLiked(t);
  return `<button class="icon-btn r-like${on ? ' liked' : ''}" data-row="like" title="${on ? 'Remove from' : 'Save to'} ${likeWhere(t)}" aria-pressed="${on}">${I.heart}</button>`;
}
/** Redraws every heart for this song: in the list and in the player. */
function paintLikes(t) {
  const key = `${t.source}:${likeKey(t)}`;
  const list = visibleTracks();
  document.querySelectorAll('#view-body .row').forEach((row) => {
    const x = list[+row.dataset.i];
    const btn = row.querySelector('.r-like');
    if (!x || !btn || `${x.source}:${likeKey(x)}` !== key) return;
    const on = isLiked(x);
    btn.classList.toggle('liked', on);
    btn.title = `${on ? 'Remove from' : 'Save to'} ${likeWhere(x)}`;
    btn.setAttribute('aria-pressed', on);
  });
  if (!historyPanel.hidden) renderHistoryPanel();
  renderLike();
}
/** Likes or unlikes a song; the hearts change at once and go back if it fails. */
async function toggleLike(t) {
  const id = likeKey(t);
  if (!id) return;
  const key = `${t.source}:${id}`;
  const want = likeState.get(key) !== true;
  likeState.set(key, want);
  paintLikes(t);
  try {
    await api.likes.set(t.source, id, want);
    toast(want ? `Saved to ${likeWhere(t)}` : `Removed from ${likeWhere(t)}`, { ms: 1800 });
  } catch (e) {
    likeState.set(key, !want);
    paintLikes(t);
    throw e;
  }
}

function rowActions(t) {
  if (t.source === 'musicbrainz') return ''; // still being looked for on your services
  const guest = group.role === 'guest';
  let a = guest
    ? `<button class="icon-btn" data-row="next" title="Ask the host to play next">${I.next}</button>
           <button class="icon-btn" data-row="queue" title="Add to the host's queue">${I.queue}</button>`
    : `<button class="icon-btn" data-row="next" title="Play next">${I.next}</button>
           <button class="icon-btn" data-row="queue" title="Add to queue">${I.queue}</button>`;
  a += state.view.type === 'mix'
    ? `<button class="icon-btn" data-row="unmix" title="Remove from this mix">${I.minus}</button>`
    : `<button class="icon-btn" data-row="mix" title="Add to a mix or playlist">${I.mixAdd}</button>`;
  if (t._playedAt) a += `<button class="icon-btn" data-row="unhistory" title="Remove from history">${I.minus}</button>`;
  if (t.source === 'local') a += `<button class="icon-btn" data-row="reveal" title="Show in folder">${I.folder}</button>`;
  else if (t.source === 'soundcloud' && t.original) a += `<button class="icon-btn" data-row="save" title="Save original to library">${I.download}</button>`;
  else if (t.link) a += `<button class="icon-btn" data-row="link" title="Open in browser">${I.link}</button>`;
  return a;
}

/** A SoundCloud song SoundCloud won't stream here (DRM or blocked), that Spotify may have. */
const viaSpotify = (t) =>
  t.source === 'soundcloud' && t.access === 'blocked' && state.sp.connected && state.settings.sameSongFallback !== false;
/** Can start playing: on its own service, or through Spotify's copy of the same recording. */
const canStart = (t) => isPlayable(t) || viaSpotify(t);

function isPlayable(t) {
  return t.source === 'local' ? t.playable !== false : t.access !== 'blocked';
}

function rowHtml(t, i) {
  const cur = player.current?.id === t.id;
  return `<div class="row${cur ? ' playing' : ''}${canStart(t) ? '' : ' disabled'}" data-i="${i}">
    <div class="r-num"><span class="n">${i + 1}</span><button class="icon-btn play-mini" data-row="play">${I.play}</button></div>
    <div class="r-main"><div class="r-art" style="background-image:${cssUrl(t.artwork)}"></div>
      <div class="r-text"><div class="r-title">${esc(t.title)}${t.blendBy ? `<span class="blend-by" title="Whose pick in the blend">${esc(t.blendBy)}</span>` : ''}</div><div class="r-artist">${artistLinks(t)}</div></div></div>
    <div class="r-album">${t._playedAt ? `<span class="r-when" title="${esc(new Date(t._playedAt).toLocaleString())}">${esc(timeAgo(t._playedAt))}</span>` : albumLink(t)}</div>
    <div class="r-q"><span class="badge src ${t.source}" title="${t.source}"></span>${qualityBadges(t)}${playsBadge(t)}</div>
    <div class="r-dur">${likeCell(t)}<span>${fmt((t.durationMs || 0) / 1000)}</span></div>
    <div class="r-actions">${rowActions(t)}</div>
  </div>`;
}

/** SoundCloud play count, e.g. "▶ 1.2M". (Spotify doesn't give apps play counts.) */
const compact = new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 1 });
function playsBadge(t) {
  if (!Number.isFinite(t.plays) || t.plays < 0) return '';
  return `<span class="r-plays" title="${esc(t.plays.toLocaleString())} plays on SoundCloud">${I.play}${esc(compact.format(t.plays))}</span>`;
}

function drawTracks(emptyHtml = '') {
  const list = visibleTracks();
  if (!list.length && !state.filter) {
    $('#view-body').innerHTML = emptyHtml || '<div class="empty"><h3>Nothing here</h3></div>';
    return;
  }
  $('#view-body').innerHTML = `<div class="tracks">
      <div class="thead"><div style="text-align:right">#</div><div>Title</div><div>${state.view.type === 'history' ? 'Played' : 'Album'}</div><div>Quality</div><div style="text-align:right">Time</div><div></div></div>
      ${list.map((t, i) => (t._group && !state.filter ? `<div class="row-group">${esc(t._group)}</div>` : '') + rowHtml(t, i)).join('')}
    </div>
    ${state.next != null && !state.filter ? `<div class="load-more" id="load-more">${
      moreFailed === state.viewToken ? '<button class="btn" data-more-retry>Couldn’t load more. Try again</button>'
      : state.manualMore ? `<button class="btn" data-more-retry>${loadingMore ? 'Loading…' : 'Load more'}</button>`
      : '<div class="spinner"></div>'}</div>` : ''}`;
  watchLoadMore();
}

// ---------------------------------------------------------------- endless scrolling
// Long lists (Spotify, SoundCloud) load their next page as you get near the bottom.
let loadingMore = false;
let moreFailed = null; // the view whose last page failed to load (then it waits for a click)
const moreObserver = new IntersectionObserver((entries) => {
  if (entries.some((en) => en.isIntersecting)) loadMore();
}, { root: $('#content'), rootMargin: '0px 0px 800px 0px' });

function watchLoadMore() {
  moreObserver.disconnect();
  const el = $('#load-more');
  if (el && moreFailed !== state.viewToken && !state.manualMore) moreObserver.observe(el);
}

async function loadMore() {
  if (loadingMore || state.next == null || !state.loader || state.filter) return;
  const token = state.viewToken;
  loadingMore = true;
  try {
    const page = await state.loader(state.next);
    if (token !== state.viewToken) return; // moved to another page meanwhile
    state.tracks.push(...page.tracks);
    state.next = page.next;
    moreFailed = null;
  } catch (e) {
    if (token !== state.viewToken) return;
    moreFailed = token;
    toast(e.message, { error: true });
  } finally {
    loadingMore = false;
  }
  if (token !== state.viewToken) return;
  // Keep the scroll position: redrawing the list replaces it.
  const content = $('#content'), top = content.scrollTop;
  drawTracks();
  content.scrollTop = top;
}

$('#view-body').addEventListener('click', guard(async (e) => {
  const more = e.target.closest('[data-more-retry]');
  if (more) {
    moreFailed = null;
    more.disabled = true;
    more.textContent = 'Loading…';
    return loadMore();
  }
  const chip = e.target.closest('[data-chip]');
  if (chip) {
    state.searchChip = chip.dataset.chip;
    return drawSearch();
  }
  if (openLink(e)) return;
  const row = e.target.closest('.row');
  if (!row) return;
  const list = visibleTracks();
  const t = list[+row.dataset.i];
  const act = e.target.closest('[data-row]')?.dataset.row;
  if (!t || !act) return;
  if (act === 'play') return playFrom(list, +row.dataset.i);
  if (act === 'queue' && group.role === 'guest') return suggestToHost(t);
  if (act === 'next' && group.role === 'guest') return suggestToHost(t, { next: true });
  if (act === 'queue') return player.addToQueue(t), toast(`Added “${t.title}” to the queue`, { ms: 2000 });
  if (act === 'next') return player.playNext(t), toast(`“${t.title}” plays next`, { ms: 2000 });
  if (act === 'mix') {
    const target = await pickTarget(e.target.closest('[data-row]'), [t]);
    return target && addToTarget(target, [t]);
  }
  if (act === 'unmix') {
    await api.mixes.removeTracks(state.view.id, [t.id]);
    state.tracks = state.tracks.filter((x) => x.id !== t.id);
    await refreshMixes();
    $('#view-header').innerHTML = header(VIEWS.mix(state.view));
    return drawTracks(VIEWS.mix(state.view).empty);
  }
  if (act === 'unhistory') {
    await api.history.remove(t._playedAt);
    state.tracks = state.tracks.filter((x) => x._playedAt !== t._playedAt);
    return drawTracks(VIEWS.history().empty);
  }
  if (act === 'like') return toggleLike(t);
  if (act === 'reveal') return api.reveal(t.path);
  if (act === 'link') return api.openUrl(t.link);
  if (act === 'save') {
    const p = progressToast(`Saving original of “${t.title}”…`);
    const off = await listen('download://progress', (d) => d.id === t.id && p.set(d.progress));
    try {
      await api.soundcloud.saveOriginal(t);
      p.done(`Saved “${t.title}” to your library`);
    } catch (err) {
      p.done(`Couldn't save: ${err.message}`, 5000);
    } finally {
      off();
    }
  }
}));

$('#view-body').addEventListener('dblclick', (e) => {
  const row = e.target.closest('.row');
  if (row && !e.target.closest('[data-row]')) playFrom(visibleTracks(), +row.dataset.i);
});

$('#view-header').addEventListener('click', (e) => {
  const b = e.target.closest('[data-list]');
  if (!b) return;
  if (group.role === 'guest') return toast('The host controls playback. Press + on a song to add it to their queue.', { ms: 3500 });
  if (b.dataset.list === 'queue') {
    // Every song here, after what's already queued; what's playing carries on.
    const list = visibleTracks().filter(canStart);
    if (!list.length) return toast('Nothing here can be played.', { ms: 2500 });
    player.addAllToQueue(list);
    const what = state.view.type === 'mix' ? 'mix' : state.view.type.endsWith('album') || state.view.kind === 'album' ? 'album' : 'playlist';
    return toast(`Added the ${what}'s ${list.length === 1 ? 'song' : `${list.length} songs`} to the queue`, { ms: 2200 });
  }
  if (state.view.type === 'sp-pl' && state.view.readable === false) {
    return player.playSpotifyContext(state.view, b.dataset.list === 'shuffle');
  }
  const list = visibleTracks().filter(canStart);
  if (!list.length) return;
  if (b.dataset.list === 'shuffle' && !player.shuffle) player.toggleShuffle();
  if (b.dataset.list === 'play' && player.shuffle) player.toggleShuffle();
  player.setQueue(list, b.dataset.list === 'shuffle' ? Math.floor(Math.random() * list.length) : 0);
});
$('#view-header').addEventListener('input', (e) => {
  if (e.target.id !== 'filter') return;
  state.filter = e.target.value;
  drawTracks();
});

function playFrom(list, i) {
  const t = list[i];
  if (group.role === 'guest') return suggestToHost(t);
  if (!canStart(t)) return toast(t.unplayableReason || 'This track can’t be played.', { error: true });
  const playable = list.filter(canStart);
  player.setQueue(playable, playable.indexOf(t));
}

function markPlaying() {
  const id = player.current?.id;
  const list = visibleTracks();
  document.querySelectorAll('#view-body .row').forEach((r) => r.classList.toggle('playing', list[+r.dataset.i]?.id === id));
}

// ---------------------------------------------------------------- search
let searchTimer = null;
$('#search').addEventListener('input', (e) => {
  clearTimeout(searchTimer);
  const q = e.target.value.trim();
  searchTimer = setTimeout(() => {
    state.searchQuery = q;
    if (q) go({ type: 'search' });
    else if (state.view.type === 'search') go({ type: 'local' });
  }, 350);
});

async function renderSearch() {
  const q = state.searchQuery;
  const token = ++state.viewToken;
  $('#content').className = 'content';
  $('#view-header').innerHTML = `<div class="vh-art">${I.search}</div><div class="vh-text"><div class="vh-kicker">Search</div><div class="vh-title">“${esc(q)}”</div>
    <div class="vh-sub">Across your library${state.sp.connected ? ', Spotify' : ''}${scAvailable() ? ', SoundCloud' : ''}</div></div>`;
  $('#view-body').innerHTML = '<div class="spinner"></div>';
  state.loader = null;
  state.next = null;
  const ql = q.toLowerCase();
  const local = state.local.filter((t) => `${t.title} ${t.artist} ${t.album}`.toLowerCase().includes(ql)).slice(0, 100);
  const [sp, sc] = await Promise.all([
    state.sp.connected ? api.spotify.search(q).then((r) => r.tracks).catch((e) => (toast(e.message, { error: true }), [])) : [],
    scAvailable() ? api.soundcloud.search(q).then((r) => r.tracks).catch((e) => (toast(e.message, { error: true }), [])) : []
  ]);
  if (token !== state.viewToken) return;
  state.searchResults = { local, spotify: sp, soundcloud: sc };
  drawSearch();
}

function drawSearch() {
  const r = state.searchResults || { local: [], spotify: [], soundcloud: [] };
  const chip = state.searchChip;
  // interleave sources so "All" shows a mix near the top
  const all = [];
  for (let i = 0; i < Math.max(r.local.length, r.spotify.length, r.soundcloud.length); i++) {
    for (const src of ['local', 'spotify', 'soundcloud']) if (r[src][i]) all.push(r[src][i]);
  }
  state.tracks = chip === 'all' ? all : r[chip];
  const chips = [['all', 'All', all.length], ['local', 'Your music', r.local.length], ['spotify', 'Spotify', r.spotify.length], ['soundcloud', 'SoundCloud', r.soundcloud.length]]
    .map(([k, l, n]) => `<button class="chip${chip === k ? ' active' : ''}" data-chip="${k}">${l} · ${n}</button>`).join('');
  drawTracks(`<div class="empty">${I.search}<h3>No results</h3><p>${state.sp.connected || state.sc.connected ? '' : 'Connect Spotify or SoundCloud in Settings to search them too.'}</p></div>`);
  $('#view-body').insertAdjacentHTML('afterbegin', `<div class="chips">${chips}</div>`);
}

// ---------------------------------------------------------------- settings
// Colour themes (styles.css): id, name, and the swatch shown in Settings (background, panel,
// text, accent).
const THEMES = [
  ['ember-dark', 'Ember dark', ['#252422', '#403d39', '#fffcf2', '#eb5e28']],
  ['ember-light', 'Ember light', ['#fffcf2', '#e6dfd0', '#252422', '#eb5e28']],
  ['blossom-light', 'Blossom light', ['#ffffff', '#d8e2dc', '#ffcad4', '#c9677a']],
  ['blossom-dark', 'Blossom dark', ['#2a2226', '#45383e', '#d8e2dc', '#f4acb7']],
  ['liquid-glass', 'Liquid Glass dark', ['#0b0d14', 'linear-gradient(135deg, #3a4fd8, #a23fc2)', '#ffffff', '#5eb0ff']],
  ['liquid-glass-light', 'Liquid Glass light', ['#eef1f6', 'linear-gradient(135deg, #9fb2ff, #f3a7d8)', '#1d1d1f', '#0a6ff0']]
];
function applyTheme(id) {
  const t = THEMES.some(([x]) => x === id) ? id : 'ember-dark';
  if (t === 'ember-dark') delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = t;
  try { localStorage.setItem('tempo.theme', t); } catch {}
  glassArt = undefined;
  setGlassArt(player.current?.artwork);
  // The window's title bar (drawn by the system) follows too: the sidebar's colour and the text colour.
  const css = getComputedStyle(document.documentElement);
  api.window.theme(!t.endsWith('-light'), css.getPropertyValue('--bg-2').trim(), css.getPropertyValue('--text').trim()).catch(() => {});
}

// Liquid Glass: the blurred artwork of what's playing sits behind the glass. Two layers, so the
// next one fades in over the last once its picture has loaded.
let glassArt;
let glassFlip = false;
function setGlassArt(url) {
  if (!document.documentElement.dataset.theme?.startsWith('liquid-glass')) return;
  url = url || null;
  if (url === glassArt) return;
  glassArt = url;
  const layers = document.querySelectorAll('.glass-bg i');
  if (!url) return layers.forEach((l) => l.classList.remove('on'));
  const img = new Image();
  img.onload = () => {
    if (glassArt !== url) return;
    glassFlip = !glassFlip;
    const next = layers[glassFlip ? 1 : 0];
    next.style.backgroundImage = cssUrl(url);
    next.classList.add('on');
    layers[glassFlip ? 0 : 1].classList.remove('on');
  };
  img.src = url;
}

const hoursOrMin = (m) => (m >= 90 ? `${Math.ceil(m / 60)} hours` : `${m} minutes`);
/** Settings → Spotify: how much of Spotify's daily allowance Tempo has used. */
async function fillSpotifyUsage() {
  const u = await api.spotify.usage().catch(() => null);
  const el = $('#sp-usage');
  if (!u || !el) return;
  const bg = `${u.background} of them in the background (at most ${u.backgroundMax} a day)`;
  const artists = u.artists != null ? ` ${u.artists} of them were for artist and album pages, which Spotify allows only about 110 a day (Release Radar and pictures stop at ${u.artistsBackgroundMax}, to leave you the rest).` : '';
  el.innerHTML = `Tempo asked Spotify ${u.day} ${u.day === 1 ? 'time' : 'times'} in the last 24 hours, ${bg}.${artists} ` +
    (u.waitMin ? `<b>Spotify asked Tempo to wait about ${u.waitMin >= 90 ? `${Math.ceil(u.waitMin / 60)} hours` : `${u.waitMin} minutes`}.</b> ` : '') +
    (u.artistsWaitMin && !u.waitMin ? `<b>Spotify asked Tempo to wait about ${hoursOrMin(u.artistsWaitMin)} before opening artist and album pages again</b> (they seem to have a small allowance of their own); playing, search and your likes still work. ` : '') +
    (u.backgroundPausedMin && !u.waitMin ? 'Background work (Release Radar, genre pictures) is paused for today to leave the rest for you. ' : '') +
    'Spotify gives apps like Tempo a daily allowance it doesn’t publish, shared by all the developer apps on your Spotify account; using it up locks Tempo out for about a day.';
}

// ---------------------------------------------------------------- profile picture
// Shown beside your name in Listen together. Tempo shrinks the picture you choose to a 96 × 96
// JPEG (a few KB) before it's saved or sent anywhere.
const AVATAR_PX = 96;
function avatarHtml(name, avatar, cls = '') {
  return avatar
    ? `<span class="g-avatar has-pic ${cls}" style="background-image:${cssUrl(avatar)}" aria-hidden="true"></span>`
    : `<span class="g-avatar ${cls}" aria-hidden="true">${esc((name || '?').trim()[0]?.toUpperCase() || '?')}</span>`;
}
function avatarPicker() {
  const s = state.settings;
  return `<div class="av-pick">${avatarHtml(s.groupName, s.groupAvatar, 'big')}
    <button class="btn" data-avatar="choose">${s.groupAvatar ? 'Change picture' : 'Choose a picture'}</button>
    ${s.groupAvatar ? '<button class="btn" data-avatar="remove">Remove</button>' : ''}</div>`;
}
/** Opens a picture file. Not through a blob: URL, which Tempo's content security policy refuses
 * for images: decoded directly where the webview can (createImageBitmap), else as a data: URL. */
async function openPicture(file) {
  try {
    return await createImageBitmap(file);
  } catch { /* not supported here, or not a picture: try the other way */ }
  const url = await new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(r.result);
    r.onerror = () => reject(r.error);
    r.readAsDataURL(file);
  });
  const img = new Image();
  await new Promise((resolve, reject) => {
    img.onload = resolve;
    img.onerror = () => reject(new Error("That file isn't a picture Tempo can open."));
    img.src = url;
  });
  return img;
}
/** Center-crops and shrinks an image file to a small square JPEG data: URL. */
async function shrinkPicture(file) {
  const pic = await openPicture(file);
  const w = pic.naturalWidth || pic.width;
  const h = pic.naturalHeight || pic.height;
  if (!w || !h) throw new Error("That file isn't a picture Tempo can open.");
  const side = Math.min(w, h);
  const c = document.createElement('canvas');
  c.width = c.height = AVATAR_PX;
  const g = c.getContext('2d');
  g.imageSmoothingQuality = 'high';
  g.drawImage(pic, (w - side) / 2, (h - side) / 2, side, side, 0, 0, AVATAR_PX, AVATAR_PX);
  pic.close?.();
  let q = 0.86;
  let out = c.toDataURL('image/jpeg', q);
  while (out.length > 14000 && q > 0.4) out = c.toDataURL('image/jpeg', (q -= 0.12));
  if (out.length > 14000) throw new Error('That picture is too detailed to use. Try another.');
  return out;
}
async function setAvatar(avatar) {
  await saveSettings({ groupAvatar: avatar });
  if (group.active) group.setAvatar(avatar);
  document.querySelectorAll('.av-pick').forEach((el) => (el.outerHTML = avatarPicker()));
}
document.addEventListener('click', guard(async (e) => {
  const b = e.target.closest('[data-avatar]');
  if (!b) return;
  if (b.dataset.avatar === 'remove') return setAvatar('');
  const input = document.createElement('input');
  input.type = 'file';
  input.accept = 'image/png,image/jpeg,image/webp,image/gif,image/bmp';
  input.onchange = guard(async () => {
    const f = input.files?.[0];
    if (!f) return;
    if (f.size > 25 * 1024 * 1024) throw new Error('That picture is too large (over 25 MB).');
    await setAvatar(await shrinkPicture(f));
    toast('Picture saved', { ms: 1600 });
  });
  input.click();
}));

function renderSettings() {
  ++state.viewToken;
  const s = state.settings;
  const plat = s.platform;
  const bpText = plat === 'windows'
    ? 'For lossless files (FLAC, ALAC, WAV), Tempo uses WASAPI exclusive mode: it takes the output device and bypasses the Windows mixer, so other apps are silent while one plays. SoundCloud, MP3 and other compressed audio always play normally alongside other apps, and Tempo hands the device back a few seconds after a lossless track ends.'
    : plat === 'macos'
      ? 'Switches your output device to each track’s sample rate so CoreAudio never resamples.'
      : 'Opens the device at each track’s native rate. Choose a “hw:” device under Output for a direct, mixer-free path.';
  $('#content').className = 'content';
  $('#view-header').innerHTML = `<div class="vh-text"><div class="vh-kicker">Tempo</div><div class="vh-title">Settings</div></div>`;
  $('#view-body').innerHTML = `<div class="settings">
    <div class="card">
      <h3>Appearance</h3>
      <div class="themes" role="radiogroup" aria-label="Colour theme">${THEMES.map(([id, name, sw]) => `
        <label class="theme-pick${(s.theme || 'ember-dark') === id ? ' on' : ''}">
          <input type="radio" name="theme" value="${id}" ${(s.theme || 'ember-dark') === id ? 'checked' : ''}/>
          <span class="theme-sw">${sw.map((c) => `<i style="background:${c}"></i>`).join('')}</span>
          <span>${esc(name)}</span>
        </label>`).join('')}</div>
      <div class="g-label" style="margin-top:16px">Size</div>
      <div class="seg" role="radiogroup" aria-label="Size">${SCALES.map(([v, l]) => `<label><input type="radio" name="ui-scale" value="${v}" ${Math.abs((+s.uiScale || 1) - v) < 0.01 ? 'checked' : ''}/><span>${l}</span></label>`).join('')}</div>
      <p>Text, buttons and artwork together. <b>Ctrl +</b> and <b>Ctrl −</b> change it too, <b>Ctrl 0</b> goes back to 100%.</p>
      <label class="toggle" style="margin-top:16px"><input type="checkbox" id="system-titlebar" ${s.systemTitleBar ? 'checked' : ''}/> Use the system's title bar</label>
      <p>Instead of Tempo's own, which takes the theme's colours. Takes effect the next time Tempo starts.</p>
    </div>

    <div class="card">
      <h3><span class="dot" style="background:var(--spotify)"></span>Spotify</h3>
      <p>Spotify lets each developer app sign in only 5 accounts, so everyone using Tempo connects with <b>their own</b> free Spotify app (needs Premium). ${state.sp.connected ? '' : 'The guide walks you through it in about 2 minutes.'}</p>
      ${state.sp.connected ? '' : `<div class="status-line" style="margin:0 0 12px"><button class="btn primary" data-set="sp-guide">Set up step by step</button></div>`}
      <div class="field"><label>Redirect URI</label><div class="copy"><code>${esc(s.redirects.spotify)}</code><button class="icon-btn" data-copy="${esc(s.redirects.spotify)}">${I.copy}</button></div></div>
      <div class="field"><label>Client ID</label><input type="text" id="sp-id" value="${esc(s.spotifyClientId)}" spellcheck="false" /></div>
      <div class="status-line">${state.sp.connected
        ? `<span class="status-pill ok">Connected as ${esc(state.sp.name || '')}</span><button class="btn" data-set="sp-logout">Disconnect</button>`
        : `<button class="btn spotify" data-set="sp-login">Connect Spotify</button>${state.sp.error ? `<span class="status-pill">${esc(state.sp.error)}</span>` : ''}`}</div>
      <div class="g-label" style="margin-top:20px">Spotify playback</div>
      <label class="g-radio"><input type="radio" name="sp-playback" value="app" ${s.spotifyPlayback === 'tempo' && inAppSupported() ? '' : 'checked'}/> <span>Use the Spotify app<small>Lossless, up to 24-bit FLAC. Keep the Spotify app open with Settings → Audio quality → Lossless. Any Spotify Connect device works too.</small></span></label>
      <label class="g-radio${inAppSupported() ? '' : ' disabled'}"><input type="radio" name="sp-playback" value="tempo" ${s.spotifyPlayback === 'tempo' && inAppSupported() ? 'checked' : ''} ${inAppSupported() ? '' : 'disabled'}/> <span>Play inside Tempo<small>${inAppNote(plat)}</small></span></label>
      ${inAppStatusLine()}
      <label class="toggle" style="margin-top:14px"><input type="checkbox" id="radar-sp-auto" ${s.radarSpotifyAuto ? 'checked' : ''}/> Release Radar checks Spotify by itself</label>
      <p class="sp-usage">Off: Release Radar shows what ListenBrainz and SoundCloud know, and asks Spotify only when you press <b>Check Spotify</b> on its page. On: it asks about every artist you follow, slowly in the background. Either way at most 50 requests a day, about one per artist.</p>
      <p class="sp-usage" id="sp-usage"></p>
    </div>

    <div class="card">
      <h3><span class="dot" style="background:var(--soundcloud)"></span>SoundCloud</h3>
      <div class="g-label" style="margin-top:4px">How Tempo connects</div>
      <label class="g-radio"><input type="radio" name="sc-mode" value="official" ${s.soundcloudMode !== 'web' ? 'checked' : ''}/> <span>Official API<small>Your own keys (Artist Pro) or a friend's invite. The way SoundCloud allows.</small></span></label>
      <label class="g-radio"><input type="radio" name="sc-mode" value="web" ${s.soundcloudMode === 'web' ? 'checked' : ''}/> <span>Website mode (unofficial)<small>Sign in with any SoundCloud account; Tempo talks to SoundCloud the way soundcloud.com does. Against SoundCloud's API terms: it can stop working without warning, and SoundCloud could act on accounts that use it.</small></span></label>
      <div class="set-divider"></div>
      ${s.soundcloudMode === 'web' ? scWebSettings(s) : scOfficialSettings(s)}
      <div class="set-divider"></div>
      <div class="g-label">Volume normalization</div>
      <p>SoundCloud uploads range from very quiet to very loud. Tempo measures each track the first time it plays and evens them out to the same loudness Spotify uses. Pick the level that matches Spotify's <b>Settings → Playback → Volume level</b>; Normal is Spotify's default.</p>
      <div class="seg" role="radiogroup" aria-label="SoundCloud volume normalization">${[['off', 'Off'], ['quiet', 'Quiet'], ['normal', 'Normal'], ['loud', 'Loud']]
        .map(([v, l]) => `<label><input type="radio" name="sc-norm" value="${v}" ${(s.soundcloudLoudness || 'normal') === v ? 'checked' : ''}/><span>${l}</span></label>`).join('')}</div>
      <div class="trim-row${s.soundcloudLoudness === 'off' ? ' disabled' : ''}">
        <span>Fine-tune</span>
        <input type="range" id="sc-trim" min="-6" max="6" step="1" value="${+s.soundcloudLoudnessTrim || 0}" style="--p:${((+s.soundcloudLoudnessTrim || 0) + 6) / 12 * 100}%" ${s.soundcloudLoudness === 'off' ? 'disabled' : ''} aria-label="SoundCloud loudness fine-tune"/>
        <output id="sc-trim-val">${trimLabel(+s.soundcloudLoudnessTrim || 0)}</output>
      </div>
      <p class="g-note">Still quieter or louder than Spotify? Nudge it here. Also check that Spotify's own <b>Normalize volume</b> is on; with it off, Spotify plays songs as loud as they were mastered.</p>
    </div>

    <div class="card">
      <h3><span class="dot" style="background:var(--discord)"></span>Discord</h3>
      <p>Show what you're playing as your Discord status, the way Spotify does: album art, the song and a progress bar. Works with the Discord desktop app on this computer, with no Discord login.</p>
      <label class="toggle"><input type="checkbox" id="dc-on" ${s.discordStatus !== false ? 'checked' : ''}/> Show what I'm listening to on Discord</label>
      <div class="g-label" style="margin-top:14px">Status line</div>
      <div class="seg" role="radiogroup" aria-label="Discord status line">${[['song', 'The song’s title'], ['app', '“Listening to Tempo”']]
        .map(([v, l]) => `<label><input type="radio" name="dc-line" value="${v}" ${(s.discordStatusLine || 'song') === v ? 'checked' : ''}/><span>${l}</span></label>`).join('')}</div>
      <label class="toggle" style="margin-top:14px"><input type="checkbox" id="dc-time" ${s.discordListeningTime !== false ? 'checked' : ''}/> Show my total listening time when people hover the Tempo logo</label>
      <label class="toggle" style="margin-top:10px"><input type="checkbox" id="dc-join" ${s.discordJoinButton !== false ? 'checked' : ''}/> Add a “Listen along” button while I'm in a Listen together session</label>
      <p>Friends click it on your Discord profile to join your session in Tempo (or to download Tempo first). Anyone who can see your Discord status can use it. It needs a relay server (links to this computer only work on your Wi-Fi), and Discord doesn't show you your own buttons.</p>
      <label class="toggle" style="margin-top:10px"><input type="checkbox" id="dc-skip-sp" ${s.discordSkipSpotify ? 'checked' : ''}/> Leave Spotify songs to Spotify's own status</label>
      <p>Turn this on if your Spotify account is connected to Discord, so Spotify songs don't show up twice.</p>
      <label class="toggle"><input type="checkbox" id="dc-hide-local" ${s.discordHideLocal ? 'checked' : ''}/> Don't show my own files</label>
      <div class="dc-status" id="dc-status"></div>
    </div>

    <div class="card">
      <h3><span class="dot" style="background:var(--accent)"></span>Listen together</h3>
      <p>Start a session from the ${I.users} button in the player bar and send the link to friends. Everyone hears the same thing at the same moment on their own accounts. A <b>relay server</b> passes the sync messages between you; deploy the free one in this repo (see the README) and paste its address here. Without one, Tempo can host the session itself for people on your network.</p>
      <div class="field"><label>Your name in sessions</label><input type="text" id="g-set-name" value="${esc(s.groupName)}" placeholder="e.g. Ben" /></div>
      <div class="field"><label>Your picture</label>${avatarPicker()}</div>
      <div class="field"><label>Relay server</label><input type="text" id="g-set-relay" value="${esc(s.relayUrl)}" placeholder="https://tempo-relay.onrender.com" spellcheck="false" /></div>
    </div>

    <div class="card">
      <h3>Playback</h3>
      <label class="toggle"><input type="checkbox" id="bitperfect" ${s.bitPerfect ? 'checked' : ''}/> Bit-perfect output</label>
      <p>${esc(bpText)} Keep Tempo’s volume at 100% for bit-perfect playback; use your DAC or amp for volume.</p>
      <label class="toggle" style="margin-top:14px"><input type="checkbox" id="same-fallback" ${s.sameSongFallback !== false ? 'checked' : ''}/> If a song won't play, play it from your other service</label>
      <p>Only when it's certainly the same recording: the same ISRC code, or the same title, artist and length to within 3 seconds with no remix, sped-up, live or other version in the title. Otherwise the song is skipped as before.</p>
      <label class="toggle" style="margin-top:10px"><input type="checkbox" id="spotify-copy" ${s.preferSpotifyCopy ? 'checked' : ''}/> Play SoundCloud songs from Spotify when it has the same recording</label>
      <p>Spotify streams in higher quality than SoundCloud's 160 kbps (lossless in the Spotify app). Only for SoundCloud uploads whose ISRC code matches a Spotify song, which is usually official label releases. Remixes, edits and the artist's own lossless files stay on SoundCloud.</p>
      ${plat === 'windows' ? `<label class="toggle" style="margin-top:10px"><input type="checkbox" id="media-keys" ${s.mediaKeysGlobal ? 'checked' : ''}/> Media keys always control Tempo</label>
      <p>Tempo shows in Windows' media controls like other players, and the play/pause, next and previous keys go to whichever player Windows picks, usually the last one that played. With this on, Tempo takes those keys for itself while it's open, so other apps (browsers, Spotify) don't get them.</p>` : ''}
    </div>

    <div class="card" id="update-card">
      <h3>Updates</h3>
      <p>You have Tempo ${esc(s.appVersion || '')}. New versions download and install from inside Tempo; your settings, queue and logins stay as they are.</p>
      <label class="toggle"><input type="checkbox" id="auto-update" ${s.autoUpdateCheck !== false ? 'checked' : ''}/> Check for updates automatically</label>
      <div class="status-line"><button class="btn" data-set="update-check">Check for updates</button><span id="update-status" class="g-note">${esc(updateStatusText())}</span></div>
    </div>

    <div class="card">
      <h3>Library</h3>
      <p>Imported and dropped files are copied here, untouched. Watched folders are read in place.</p>
      <div class="folder-row"><span>${esc(s.libraryDir)}</span><button class="btn" data-set="lib-dir">Change</button></div>
      ${s.watchedFolders.map((d) => `<div class="folder-row"><span>${esc(d)}</span><button class="btn danger" data-set="rm-folder" data-dir="${esc(d)}">Remove</button></div>`).join('')}
      <div class="status-line"><button class="btn" data-action="add-folder">${I.folder}Add folder</button><button class="btn" data-set="rescan">Rescan</button></div>
    </div>

    <div class="card">
      <h3>What “best quality” means per source</h3>
      <table class="qtable">
        <tr><td>Your files</td><td>Decoded by Tempo’s Rust engine and sent to the device at their native sample rate and bit depth. FLAC, ALAC, WAV and AIFF at any resolution your DAC supports; MP3, AAC and Vorbis too.</td></tr>
        <tr><td>Spotify</td><td>Up to 24-bit/44.1 kHz FLAC (Premium, Lossless enabled in the Spotify app). Spotify decodes its own DRM-protected stream; Tempo is the remote.</td></tr>
        <tr><td>SoundCloud</td><td>AAC 160 kbps stream, or the artist’s original upload (often lossless) when downloads are enabled.</td></tr>
      </table>
    </div>

    <div class="card" id="stats-card">
      <h3>Listening time</h3>
      <div id="stats-body"><p class="g-note">Counting…</p></div>
    </div>
  </div>`;
  fillStats();
  fillDiscordStatus();
  fillSpotifyUsage();
}

/** What Discord last said to Tempo, so you can tell why your status isn't showing. */
async function fillDiscordStatus() {
  const el = $('#dc-status');
  if (!el) return;
  const st = await api.discord.status().catch(() => null);
  if (!st || !el.isConnected) return;
  const ago = st.at ? ` (${timeAgo(st.at)})` : '';
  const lines = {
    off: state.settings.discordStatus === false
      ? 'Off.'
      : 'Nothing sent yet: Tempo tells Discord once a song is playing.',
    showing: `<b class="ok">Discord accepted your status</b>${esc(ago)}: “${esc(st.detail)}”. If friends still don't see it, turn on <b>Share your activity</b> in Discord under <b>User Settings → Activity Privacy</b>, and make sure you're not set to Invisible.`,
    cleared: `Status cleared${esc(ago)} (nothing playing).`,
    'no-discord': `<b class="bad">Couldn't find the Discord app on this computer</b>${esc(ago)}. Status only works with the Discord desktop app running on the same computer (not Discord in a browser). If Discord runs as administrator, Tempo can't reach it.`,
    refused: `<b class="bad">Discord didn't accept the status</b>${esc(ago)}: ${esc(st.detail)}`
  };
  el.innerHTML = lines[st.what] || '';
}
setInterval(() => state.view.type === 'settings' && fillDiscordStatus(), 3000);

// ---------------------------------------------------------------- listening time
// Counted while something is actually playing (not paused, not loading), per source, on this
// computer. Reported to the app every 30 s and whenever the source or play state changes.
const lt = { source: null, pending: 0, last: performance.now() };
const listenSource = () => {
  const s = player.current?.source;
  return player.playing && !player.loading && ['spotify', 'soundcloud', 'local'].includes(s) ? s : null;
};

function tickListening() {
  const now = performance.now();
  // Timers slow down while the window is hidden, so count the real time that passed (capped, so
  // a sleeping computer doesn't count).
  const dt = Math.min((now - lt.last) / 1000, 90);
  lt.last = now;
  if (lt.source) lt.pending += dt;
  const src = listenSource();
  if (src !== lt.source || lt.pending >= 30) flushListening();
  lt.source = src;
}

function flushListening() {
  const p = lt.source && lt.pending >= 0.5 ? api.stats.add(lt.source, lt.pending).catch(() => {}) : Promise.resolve();
  lt.pending = 0;
  return p;
}

setInterval(tickListening, 1000);
for (const ev of ['state', 'track']) player.addEventListener(ev, tickListening);
window.addEventListener('beforeunload', () => {
  tickListening();
  flushListening();
});

const minutes = (secs) => Math.floor(secs / 60);
function hoursText(secs) {
  const m = minutes(secs);
  if (m < 60) return '';
  const h = Math.floor(m / 60);
  return `${h.toLocaleString()} h ${m % 60} min`;
}

async function fillStats() {
  tickListening();
  await flushListening();
  const s = await api.stats.get().catch(() => null);
  const body = $('#stats-body');
  if (!body) return;
  if (!s) return void (body.innerHTML = '<p class="g-note">Couldn’t load your listening time.</p>');
  const parts = [
    ['spotify', 'Spotify', s.spotifySecs],
    ['soundcloud', 'SoundCloud', s.soundcloudSecs],
    ['local', 'Your files', s.localSecs]
  ].filter(([key, , v]) => v > 0 || key !== 'local');
  const total = s.spotifySecs + s.soundcloudSecs + s.localSecs;
  const pct = (v) => (total > 0 ? Math.round((v / total) * 100) : 0);
  const since = new Date(s.since).toLocaleDateString([], { month: 'short', day: 'numeric', year: 'numeric' });
  body.innerHTML = `
    <div class="stats-total"><b>${minutes(total).toLocaleString()}</b> minutes${hoursText(total) ? ` <span>(${hoursText(total)})</span>` : ''}</div>
    <div class="stats-bar" role="img" aria-label="${parts.map(([, l, v]) => `${l} ${pct(v)}%`).join(', ')}">
      ${total > 0 ? parts.filter(([, , v]) => v > 0).map(([k, , v]) => `<span class="${k}" style="flex-grow:${v}"></span>`).join('') : '<span class="none"></span>'}
    </div>
    <div class="stats-rows">${parts.map(([k, l, v]) => `
      <div class="stats-row"><span class="dot ${k}"></span><span class="stats-name">${l}</span><span class="stats-min">${minutes(v).toLocaleString()} min</span><span class="stats-pct">${pct(v)}%</span></div>`).join('')}
    </div>
    <p class="g-note">Time spent actually playing on this computer since ${esc(since)}. <button class="link-btn" data-set="stats-reset">Reset</button></p>`;
}

$('#view-body').addEventListener('input', (e) => {
  if (e.target.id === 'sc-trim') {
    $('#sc-trim-val').textContent = trimLabel(+e.target.value);
    e.target.style.setProperty('--p', `${(+e.target.value + 6) / 12 * 100}%`);
  }
});
$('#view-body').addEventListener('change', guard(async (e) => {
  const id = e.target.id;
  if (id === 'sp-id') await saveSettings({ spotifyClientId: e.target.value });
  if (id === 'sc-id') await saveSettings({ soundcloudClientId: e.target.value });
  if (id === 'sc-secret') await saveSettings({ soundcloudClientSecret: e.target.value });
  if (id === 'sc-orig') await saveSettings({ preferSoundcloudOriginals: e.target.checked });
  if (id === 'bitperfect') await saveSettings({ bitPerfect: e.target.checked });
  if (id === 'same-fallback') await saveSettings({ sameSongFallback: e.target.checked });
  const dc = { 'dc-on': 'discordStatus', 'dc-time': 'discordListeningTime', 'dc-join': 'discordJoinButton', 'dc-skip-sp': 'discordSkipSpotify', 'dc-hide-local': 'discordHideLocal' }[id];
  if (dc) {
    await saveSettings({ [dc]: e.target.checked });
    updateDiscord();
  }
  if (id === 'spotify-copy') await saveSettings({ preferSpotifyCopy: e.target.checked });
  if (id === 'radar-sp-auto') await saveSettings({ radarSpotifyAuto: e.target.checked });
  if (id === 'media-keys') {
    try {
      await saveSettings({ mediaKeysGlobal: e.target.checked });
    } catch (err) {
      e.target.checked = !e.target.checked;
      throw err;
    }
  }
  if (id === 'system-titlebar') {
    await saveSettings({ systemTitleBar: e.target.checked });
    // Remembered for the next launch's first paint; the window itself changes on restart.
    try { localStorage.setItem('tempo.titlebar', titleBarKind({ ...state.settings, systemTitleBar: e.target.checked })); } catch {}
    toast('Restart Tempo to switch title bars', { ms: 3000 });
  }
  if (id === 'auto-update') {
    await saveSettings({ autoUpdateCheck: e.target.checked });
    scheduleUpdateChecks();
  }
  if (e.target.name === 'sp-playback') await setSpotifyPlayback(e.target.value);
  if (e.target.name === 'sc-mode') await setSoundcloudMode(e.target.value);
  if (e.target.name === 'ui-scale') return setScale(+e.target.value);
  if (e.target.name === 'theme') {
    applyTheme(e.target.value);
    document.querySelectorAll('.theme-pick').forEach((l) => l.classList.toggle('on', l.querySelector('input').checked));
    return saveSettings({ theme: e.target.value });
  }
  if (e.target.name === 'dc-line') return saveSettings({ discordStatusLine: e.target.value }).then(updateDiscord);
  if (e.target.name === 'sc-norm') {
    await saveSettings({ soundcloudLoudness: e.target.value });
    const off = e.target.value === 'off';
    $('#sc-trim').disabled = off;
    $('#sc-trim').closest('.trim-row').classList.toggle('disabled', off);
  }
  if (e.target.id === 'sc-trim') await saveSettings({ soundcloudLoudnessTrim: +e.target.value });
  if (id === 'relay-admin') await saveSettings({ relayAdminKey: e.target.value.trim() });
  if (id === 'g-set-name') await saveSettings({ groupName: e.target.value.trim() });
  if (id === 'g-set-relay') await saveSettings({ relayUrl: e.target.value.trim().replace(/\/+$/, '') });
}));

$('#view-body').addEventListener('click', guard(async (e) => {
  const link = e.target.closest('[data-href]');
  if (link) return api.openUrl(link.dataset.href);
  const copy = e.target.closest('[data-copy]');
  if (copy) {
    await navigator.clipboard.writeText(copy.dataset.copy).catch(() => {});
    return toast('Copied', { ms: 1200 });
  }
  const b = e.target.closest('[data-set]');
  if (!b) return;
  const what = b.dataset.set;
  if (what === 'sp-guide') return setupSpotify();
  if (what === 'stats-reset') {
    if (!(await confirmDialog('Reset listening time?', 'Your Spotify, SoundCloud and file totals go back to zero and start counting from now.', { ok: 'Reset', danger: true }))) return;
    lt.pending = 0;
    await api.stats.reset();
    return fillStats();
  }
  if (what === 'sp-reconnect') {
    b.disabled = true;
    b.textContent = 'Waiting for browser…';
    try {
      await api.spotify.login();
      await refreshServices();
      if (state.sp.canStream && player.spotifyMode === 'tempo') inApp.enable(player.volume).catch(() => {});
    } finally {
      renderSettings();
    }
    return;
  }
  if (what === 'sp-login' || what === 'sc-login') {
    await flushSettingsInputs();
    b.disabled = true;
    b.textContent = 'Waiting for browser…';
    try {
      if (what === 'sp-login') await api.spotify.login();
      else await api.soundcloud.login();
      await refreshServices();
      toast('Connected');
    } finally {
      renderSettings();
    }
  }
  if (what === 'sp-logout') await api.spotify.logout(), await refreshServices(), renderSettings();
  if (what === 'sc-logout') await api.soundcloud.logout(), await refreshServices(), renderSettings();
  if (what === 'sc-web-token') {
    const v = $('#sc-web-token').value.trim();
    if (!v) return;
    await api.soundcloud.useWebToken(v);
    await refreshServices();
    toast('Signed in to SoundCloud');
    return renderSettings();
  }
  if (what === 'sc-invite') {
    const inv = parseScInvite($('#sc-invite').value);
    if (!inv) return toast('Paste the whole invite link your friend sent.', { error: true });
    return useScInvite(inv);
  }
  if (what === 'sc-invite-remove') {
    if (!(await confirmDialog('Remove this SoundCloud invite?', 'SoundCloud search and playback through it will stop.', { ok: 'Remove', danger: true }))) return;
    await api.soundcloud.removeInvite();
    await refreshSettings();
    await refreshServices();
    return renderSettings();
  }
  if (what === 'sc-create-invite') {
    const admin = $('#relay-admin').value.trim();
    if (admin && admin !== state.settings.relayAdminKey) await saveSettings({ relayAdminKey: admin });
    const name = $('#inv-name').value.trim();
    if (!name) return toast('Enter your friend’s name first.', { error: true });
    const r = await api.soundcloud.createInvite(name);
    $('#inv-out').innerHTML = `<div class="field"><label>Invite for ${esc(name)}</label>
      <div class="copy"><code>${esc(r.link)}</code><button class="icon-btn" data-copy="${esc(r.link)}">${I.copy}</button></div></div>
      <p class="g-note">Send this to ${esc(name)} privately. Opening it sets up SoundCloud in their Tempo. Invite id: <b>${esc(r.id)}</b> (for <code>REVOKED_KEYS</code> if you ever need to cancel it).${r.soundcloud ? '' : ' <b>Your relay doesn’t have SoundCloud keys yet</b>, so it won’t work until you add them.'}</p>`;
    return;
  }
  if (what === 'lib-dir') {
    if (await api.library.chooseDir()) await refreshSettings(), renderSettings();
  }
  if (what === 'rm-folder') await api.library.removeFolder(b.dataset.dir), await refreshSettings(), renderSettings();
  if (what === 'rescan') {
    const n = await api.library.rescan();
    toast(`Library rescanned: ${n} files`);
  }
}));

async function flushSettingsInputs() {
  const patch = {};
  if ($('#sp-id')) patch.spotifyClientId = $('#sp-id').value;
  if ($('#sc-id')) patch.soundcloudClientId = $('#sc-id').value;
  if ($('#sc-secret')) patch.soundcloudClientSecret = $('#sc-secret').value;
  await saveSettings(patch);
}
async function saveSettings(patch) {
  await api.settings.set(patch);
  await refreshSettings();
}
async function refreshSettings() {
  state.settings = await api.settings.get();
}

// ---------------------------------------------------------------- services
async function refreshServices() {
  const [sp, sc] = await Promise.all([api.spotify.status().catch(() => ({ connected: false })), api.soundcloud.status().catch(() => ({ connected: false }))]);
  state.sp = { ...sp, playlists: [] };
  state.sc = { ...sc, playlists: [] };
  renderNav();
  const showLists = (type) => {
    renderNav();
    if (state.view.type === type) $('#view-extra').innerHTML = VIEWS[type]().extra();
  };
  refreshRadarCount();
  if (sp.connected) api.spotify.playlists().then((p) => { state.sp.playlists = p; showLists('sp-playlists'); }).catch((e) => toast(e.message, { error: true }));
  if (sc.connected) api.soundcloud.playlists().then((p) => { state.sc.playlists = p; showLists('sc-playlists'); }).catch((e) => toast(e.message, { error: true }));
}

async function refreshLocal() {
  state.local = (await api.library.list()).map(localNorm);
  renderNav();
  if (state.view.type === 'local' || state.view.type === 'local-lossless') {
    const def = VIEWS[state.view.type](state.view);
    state.tracks = def.static();
    $('#view-header').innerHTML = header(def);
    drawTracks(def.empty);
  }
}

// ---------------------------------------------------------------- import / drag & drop
let importToast = null;
listen('library://progress', ({ done, total }) => {
  importToast ??= progressToast('Adding to library…');
  importToast.set(total ? done / total : 1, `Adding to library… ${done}/${total}`);
  if (done >= total) {
    importToast.done(`Added ${total} file${total === 1 ? '' : 's'}`);
    importToast = null;
  }
});
listen('library://changed', () => refreshLocal());

const importFiles = guard(async () => {
  const n = await api.library.importDialog();
  if (n === 0) return;
});
const addFolder = guard(async () => {
  const dir = await api.library.addFolder();
  if (dir) {
    await refreshSettings();
    if (state.view.type === 'settings') renderSettings();
  }
});

listen('tauri://drag-enter', () => $('#drop-overlay').classList.add('show'));
listen('tauri://drag-over', () => $('#drop-overlay').classList.add('show'));
listen('tauri://drag-leave', () => $('#drop-overlay').classList.remove('show'));
listen('tauri://drag-drop', guard(async (p) => {
  $('#drop-overlay').classList.remove('show');
  const paths = p?.paths || [];
  if (!paths.length) return;
  const n = await api.library.importPaths(paths);
  if (!n) toast('No audio files found in what you dropped.', { error: true });
}));

// ---------------------------------------------------------------- player bar
const playBtn = $('#btn-play');
const seek = $('#seek');
const vol = $('#volume');
let seeking = false;

const setRange = (el, v, max) => el.style.setProperty('--p', `${max ? (v / max) * 100 : 0}%`);

playBtn.onclick = () => player.toggle();
// A paused Spotify song isn't watched forever (each look costs a request): look again when you come back.
window.addEventListener('focus', () => player.spotifyWake());

// ---------------------------------------------------------------- media keys
// Tempo is registered with the system's media controls (Windows' volume pop-up and media keys,
// macOS Now Playing, Linux MPRIS): presses arrive here and do what the on-screen buttons do.
listen('media://control', ({ action, secs }) => {
  if (action === 'toggle') return playBtn.click();
  if (action === 'play') return void (!player.playing && playBtn.click());
  if (action === 'pause') return void (player.playing && playBtn.click());
  if (action === 'next') return $('#btn-next').click();
  if (action === 'previous') return $('#btn-prev').click();
  if (group.role === 'guest' || !player.current) return; // seeking follows the host
  if (action === 'seekTo') player.seek(Math.max(0, secs));
  if (action === 'seekBy') player.seek(Math.max(0, (player.position || 0) + secs));
});
// And they're told what's playing, with its position now and then so their progress bar keeps up.
let mediaSentAt = 0;
function sendNowPlaying() {
  mediaSentAt = Date.now();
  const t = player.current;
  const dur = player.duration || (t?.durationMs || 0) / 1000;
  api.media.update({
    title: t?.title || '', artist: t?.artist || '', album: t?.album || '', artwork: t?.artwork || '',
    durationMs: Math.round(dur * 1000), positionMs: Math.round((player.position || 0) * 1000),
    state: !t ? 'stopped' : player.playing ? 'playing' : 'paused'
  }).catch(() => {});
}
player.addEventListener('track', sendNowPlaying);
player.addEventListener('state', sendNowPlaying);
player.addEventListener('time', () => Date.now() - mediaSentAt > 10_000 && sendNowPlaying());
$('#btn-next').onclick = () => (listenerControl('next') ? undefined : player.next());
$('#btn-prev').onclick = () => (listenerControl('prev') ? undefined : player.prev());
$('#btn-shuffle').onclick = () => player.toggleShuffle();
$('#btn-repeat').onclick = () => player.cycleRepeat();
$('#btn-queue').onclick = () => {
  $('#group-panel').hidden = true;
  $('#btn-group').classList.remove('on');
  closeHistoryPanel();
  $('#queue-panel').hidden = !$('#queue-panel').hidden;
  $('#btn-queue').classList.toggle('on', !$('#queue-panel').hidden);
  renderQueue();
};
seek.addEventListener('input', () => {
  seeking = true;
  const t = (seek.value / 1000) * player.duration;
  $('#t-pos').textContent = fmt(t);
  setRange(seek, seek.value, 1000);
});
seek.addEventListener('change', () => {
  const frac = seek.value / 1000;
  seeking = false;
  // A listener's seek is a request in the host's timeline (the host's copy may be a bit longer or
  // shorter than the matched song playing here).
  const hostDur = (group.latest?.track?.durationMs || 0) / 1000 || player.duration;
  if (listenerControl('seek', frac * hostDur)) return;
  player.seek(frac * player.duration);
});
vol.addEventListener('input', () => {
  player.setVolume(vol.value / 100);
  setRange(vol, vol.value, 100);
});
// Scrolling over the volume slider (or the speaker button) turns it up and down: 5% a notch, 1%
// with Shift. Touchpads scroll in small steps, so those add up before the volume moves.
let volScroll = 0;
$('.volume').addEventListener('wheel', (e) => {
  e.preventDefault();
  volScroll += e.deltaY || e.deltaX;
  if (Math.abs(volScroll) < 40) return;
  const step = (e.shiftKey ? 1 : 5) * -Math.sign(volScroll);
  volScroll = 0;
  const next = Math.max(0, Math.min(100, Math.round((+vol.value + step) / Math.abs(step)) * Math.abs(step)));
  if (next === +vol.value) return;
  vol.value = next;
  vol.dispatchEvent(new Event('input'));
}, { passive: false });

let lastVol = 1;
$('#btn-mute').onclick = () => {
  if (player.volume > 0) {
    lastVol = player.volume;
    vol.value = 0;
  } else vol.value = Math.round(lastVol * 100);
  vol.dispatchEvent(new Event('input'));
};

player.addEventListener('time', (e) => {
  const { pos, dur } = e.detail;
  if (seeking) return;
  $('#t-pos').textContent = fmt(pos);
  $('#t-dur').textContent = fmt(dur);
  seek.value = dur ? Math.round((pos / dur) * 1000) : 0;
  setRange(seek, seek.value, 1000);
});
player.addEventListener('state', () => playBtn.classList.toggle('playing', player.playing));
player.addEventListener('modes', () => {
  $('#btn-shuffle').classList.toggle('on', player.shuffle);
  $('#btn-repeat').classList.toggle('on', player.repeat !== 'off');
  $('#btn-repeat').classList.toggle('one', player.repeat === 'one');
});
player.addEventListener('queue', renderQueue);
player.addEventListener('volume', renderNowPlaying);
player.addEventListener('error', (e) => toast(e.detail, { error: true }));
player.addEventListener('buffering', (e) => {
  const b = $('#np-badges .buffering');
  if (b) b.textContent = `Buffering ${Math.round(e.detail * 100)}%`;
});
player.addEventListener('track', () => {
  renderNowPlaying();
  markPlaying();
  renderQueue();
});

function outputBadge() {
  const st = player.engineStatus;
  if (player.mode === 'spotify') return `<span class="badge sp">Spotify Connect · ${esc(player.spotifyDeviceName)}</span>`;
  if (player.loading) return `<span class="badge buffering">Loading…</span>`;
  if (!st?.output) return '';
  const o = st.output;
  const khz = (r) => `${+(r / 1000).toFixed(1)} kHz`;
  if (o.bitPerfect && player.volume >= 0.999) {
    return `<span class="badge hq" title="${esc(`${o.device} · ${o.format} · ${o.mode}`)}">Bit-perfect · ${khz(o.sampleRate)}</span>`;
  }
  if (o.resampled) {
    return `<span class="badge" title="${esc(o.device)}">Resampled ${khz(st.source?.sampleRate || 0)} → ${khz(o.sampleRate)}</span>`;
  }
  if (o.bitPerfect) return `<span class="badge" title="Set volume to 100% for bit-perfect output">Volume &lt; 100%</span>`;
  return `<span class="badge" title="${esc(o.device)}">${khz(o.sampleRate)} · ${esc(o.mode)}</span>`;
}

function renderNowPlaying() {
  const t = player.current;
  $('#np-art').style.backgroundImage = cssUrl(t?.artwork);
  $('#np-art').classList.toggle('art-link', hasAlbum(t));
  $('#np-art').title = hasAlbum(t) ? albumTip(t) : '';
  setGlassArt(t?.artwork);
  $('#np-title').textContent = t ? t.title : 'Nothing playing';
  $('#np-artist').innerHTML = t ? artistLinks(t) : 'Pick something from your library';
  if (!t) return void ($('#np-badges').innerHTML = '');
  const label = player.engineStatus?.label || (t.source === 'local' ? t.quality : '');
  $('#np-badges').innerHTML = `<span class="badge src ${t.source}"></span>${label && player.mode === 'engine' ? `<span class="badge ${/lossless|FLAC|ALAC|WAV|AIFF|PCM/i.test(label) ? 'hq' : ''}">${esc(label)}</span>` : ''}${outputBadge()}`;
  playBtn.classList.toggle('busy', player.loading);
}

let queueDrag = null; // a queue row being dragged (see "drag to reorder" below)
let queueDragJustEnded = false;
function renderQueue() {
  if ($('#queue-panel').hidden) return;
  if (queueDrag) return void (queueDrag.stale = true); // redraw once the drag ends
  const guest = group.role === 'guest';
  const hosting = group.role === 'host';
  $('#queue-title').textContent = guest ? `${group.hostName || 'Host'}'s queue` : 'Queue';
  $('#queue-clear').hidden = guest;
  if (guest) return renderSessionQueue();
  const q = player.queue;
  const item = (t, i) => `<div class="q-item${i === player.index ? ' current' : ' movable'}" data-q="${i}">
      ${i === player.index ? '' : `<span class="q-grip" aria-hidden="true">${I.grip}</span>`}
      <div class="r-art${artAttrs(t)}" data-qa="${i}" style="background-image:${cssUrl(t.artwork)}"></div>
      <div class="q-text"><div class="q-title">${esc(t.title)}</div><div class="q-artist">${t.autoplay ? '<span class="q-auto">Autoplay</span> ' : ''}${artistLinks(t)}</div></div>
      ${hosting ? byTag(group.addedBy(t)) : ''}
      ${i === player.index ? '' : `<button class="icon-btn" data-qrm="${i}" title="Remove">${I.trash}</button>`}
    </div>`;
  // Drawing thousands of rows (a shuffled library) makes the panel sluggish; show the next 200.
  const SHOW = 200;
  const rest = q.length - (player.index + 1);
  const upcoming = q.slice(player.index + 1, player.index + 1 + SHOW);
  $('#queue-list').innerHTML =
    (player.current ? `<div class="q-label">Now playing</div>${item(player.current, player.index)}` : '<div class="empty" style="padding:30px 10px"><p>Queue is empty</p></div>') +
    (upcoming.length ? `<div class="q-label">Up next${rest > 0 ? ` · ${rest}` : ''}<span class="q-hint">Drag to reorder</span></div>${upcoming.map((t, k) => item(t, player.index + 1 + k)).join('')}` : '') +
    (rest > SHOW ? `<p class="g-note" style="text-align:center">…and ${rest - SHOW} more</p>` : '') +
    (state.settings?.autoplay && !player.locked && player.current ? `<p class="g-note" style="text-align:center">Autoplay is on: similar songs follow when the queue ends.</p>` : '');
}

/** In Listen together, the name of whoever added a song, on the right of its row. */
/** Who added a song: their picture (or initial) and name, matched by name against the session's members. */
const byTag = (name) => {
  if (!name) return '';
  const m = group.members?.find((x) => x.name === name);
  const avatar = m?.avatar || (name === group.name ? state.settings?.groupAvatar : '');
  return `<span class="q-by" title="Added by ${esc(name)}">${avatarHtml(name, avatar, 'sm')}<span>${esc(name)}</span></span>`;
};

/** A listener sees the session's queue: what the host is playing and what's coming up. */
function renderSessionQueue() {
  const m = group.latest;
  const canMove = group.canReorder;
  const pa = group.playingAs;
  const via = (t) =>
    pa && pa.id !== t.id
      ? `<div class="g-via">${pa.source === 'local' ? 'Playing your own copy' : `Playing from ${srcName[pa.source]}: “${esc(pa.title)}” by ${esc(pa.artist)}`}
           <button class="link-btn" data-g="wrong" title="Try the next best match">Wrong song?</button></div>`
      : '';
  const row = (t, cur, k) => `<div class="q-item${cur ? ' current' : canMove ? ' movable' : ''}"${cur ? '' : ` data-q="${k}"`}>
      ${!cur && canMove ? `<span class="q-grip" aria-hidden="true">${I.grip}</span>` : ''}
      <div class="r-art${artAttrs(t)}" data-qa="${cur ? 'now' : k}" style="background-image:${cssUrl(t.artwork)}"></div>
      <div class="q-text"><div class="q-title">${esc(t.title)}</div><div class="q-artist">${artistLinks(t)}${cur ? '' : matchTag(t)}</div>${cur ? via(t) : ''}</div>
      ${byTag(t.by)}
      ${!cur && canMove ? `<button class="icon-btn" data-qrm="${k}" title="Remove from the queue">${I.trash}</button>` : ''}
    </div>`;
  const up = m?.upcoming || [];
  const host = esc(group.hostName || 'the host');
  $('#queue-list').innerHTML =
    (m?.track ? `<div class="q-label">Now playing</div>${row(m.track, true)}` : '<div class="empty" style="padding:30px 10px"><p>Nothing playing in the session yet</p></div>') +
    (up.length ? `<div class="q-label">Up next${canMove ? '<span class="q-hint">Drag to reorder</span>' : ''}</div>${up.map((t, k) => row(t, false, k)).join('')}` : '') +
    (up.length >= 25 ? `<p class="g-note" style="text-align:center">Showing the next 25.</p>` : '') +
    `<p class="g-note" style="text-align:center">${host} manages the queue${group.hostMeta.allowSuggestions !== false ? `. Press ${I.queue} on any song to add it.` : '.'}</p>`;
}
let queueRole = null; // starting or ending a session shows or hides who added each song
group.addEventListener('change', () => {
  if (group.role === 'guest' || $('#queue-title').textContent !== 'Queue' || group.role !== queueRole) renderQueue();
  queueRole = group.role;
});

// "Wrong song?" under what's playing, in a listener's queue panel.
$('#queue-list').addEventListener('click', guard(async (e) => {
  const b = e.target.closest('[data-g="wrong"]');
  if (!b || group.role !== 'guest') return;
  e.stopPropagation();
  b.disabled = true;
  const now = await group.rematch({ reject: true });
  if (!now) {
    renderQueue();
    return toast('No other match found, so the current one keeps playing.', { ms: 4000 });
  }
  toast(`Trying “${now.title}” by ${now.artist}`, { ms: 2500 });
}));

/** A listener reordering the session's queue: ask the host, and show the new order right away. */
function moveInSession(from, to) {
  const up = group.latest?.upcoming;
  if (!up?.[from] || !group.control('move', { from, to, id: up[from].id })) return renderQueue();
  const [t] = up.splice(from, 1);
  up.splice(to, 0, t);
  renderQueue();
}

/** A listener removing a song from the session's queue: ask the host, and drop it from view right away. */
function removeInSession(k) {
  const up = group.latest?.upcoming;
  if (!up?.[k] || !group.control('remove', { from: k, id: up[k].id })) return renderQueue();
  up.splice(k, 1);
  renderQueue();
}

$('#queue-list').addEventListener('click', (e) => {
  if (queueDragJustEnded) return;
  if (openLink(e)) return;
  const rm = e.target.closest('[data-qrm]');
  if (rm && group.role === 'guest') return removeInSession(+rm.dataset.qrm);
  if (rm) return player.removeAt(+rm.dataset.qrm);
  const art = e.target.closest('.art-link[data-qa]');
  if (art) {
    const k = art.dataset.qa;
    // A listener's queue is the session's: the song playing, then what's coming up.
    const t = group.role === 'guest' ? (k === 'now' ? group.latest?.track : group.latest?.upcoming?.[+k]) : player.queue[+k];
    return openAlbumOf(t);
  }
});
$('#queue-list').addEventListener('dblclick', (e) => {
  if (group.role === 'guest') return;
  const it = e.target.closest('[data-q]');
  if (it) player.playAt(+it.dataset.q);
});
$('#queue-clear').onclick = () => player.clearUpcoming();

// ---------------------------------------------------------------- drag to reorder the queue
// Pointer events rather than HTML drag-and-drop: the desktop shell intercepts native drags (for
// dropping music files on the window), and this also works the same on every platform.
const qList = $('#queue-list');

qList.addEventListener('pointerdown', (e) => {
  if (e.button !== 0 || e.target.closest('button')) return;
  const it = e.target.closest('.q-item.movable');
  if (!it || (group.role === 'guest' && !group.canReorder)) return;
  queueDrag = { el: it, from: +it.dataset.q, id: e.pointerId, y0: e.clientY, active: false, to: null, stale: false };
});

qList.addEventListener('pointermove', (e) => {
  const d = queueDrag;
  if (!d || e.pointerId !== d.id) return;
  if (!d.active) {
    if (Math.abs(e.clientY - d.y0) < 5) return;
    d.active = true;
    qList.setPointerCapture(e.pointerId);
    d.el.classList.add('dragging');
    qList.classList.add('reordering');
  }
  e.preventDefault();
  d.el.style.transform = `translateY(${e.clientY - d.y0}px)`;
  // Where it would land: before the first upcoming row whose middle is below the pointer.
  const rows = [...qList.querySelectorAll('.q-item.movable')].filter((r) => r !== d.el);
  let before = null;
  for (const r of rows) {
    const b = r.getBoundingClientRect();
    if (e.clientY < b.top + b.height / 2) {
      before = r;
      break;
    }
  }
  qList.querySelectorAll('.drop-before, .drop-after').forEach((r) => r.classList.remove('drop-before', 'drop-after'));
  if (before) before.classList.add('drop-before');
  else if (rows.length) rows[rows.length - 1].classList.add('drop-after');
  // Index it would take in the queue after being removed from its old spot.
  const target = before ? +before.dataset.q : (rows.length ? +rows[rows.length - 1].dataset.q + 1 : d.from);
  d.to = target > d.from ? target - 1 : target;
  // Scroll when dragging near the panel's edges.
  const box = qList.getBoundingClientRect();
  if (e.clientY < box.top + 30) qList.scrollTop -= 12;
  else if (e.clientY > box.bottom - 30) qList.scrollTop += 12;
});

function endQueueDrag(e, apply) {
  const d = queueDrag;
  if (!d || (e && e.pointerId !== d.id)) return;
  queueDrag = null;
  if (!d.active) return;
  queueDragJustEnded = true;
  setTimeout(() => (queueDragJustEnded = false), 0);
  qList.classList.remove('reordering');
  if (apply && d.to != null && d.to !== d.from) {
    if (group.role === 'guest') moveInSession(d.from, d.to);
    else player.move(d.from, d.to);
  } else renderQueue();
  if (d.stale) renderQueue();
}
qList.addEventListener('pointerup', (e) => endQueueDrag(e, true));
qList.addEventListener('pointercancel', (e) => endQueueDrag(e, false));
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && queueDrag?.active) endQueueDrag(null, false);
});

// ---------------------------------------------------------------- output popover
const pop = $('#output-pop');
$('#btn-output').onclick = guard(async (e) => {
  e.stopPropagation();
  if (!pop.hidden) return void (pop.hidden = true);
  pop.hidden = false;
  pop.innerHTML = '<div class="spinner" style="margin:20px auto"></div>';
  const s = state.settings;
  const [devices, spDevices] = await Promise.all([
    api.engine.devices().catch(() => []),
    state.sp.connected ? api.spotify.devices().catch(() => []) : Promise.resolve(null)
  ]);
  // In "Use the Spotify app" mode Tempo's own in-app player isn't a choice (it's off).
  const spChoices = spDevices && player.spotifyMode !== 'tempo' ? spDevices.filter((d) => pickSpotifyDevice([d]) === d) : spDevices;
  const spPicked = spChoices && pickSpotifyDevice(spChoices, player.spotifyDeviceId);
  const o = player.engineStatus?.output;
  pop.innerHTML = `
    <div class="pop-title">Output · your music & SoundCloud</div>
    <button class="pop-item${!s.outputDevice ? ' selected' : ''}" data-out="">System default</button>
    ${devices.map((d) => `<button class="pop-item${s.outputDevice === d.name ? ' selected' : ''}" data-out="${esc(d.name)}">${esc(d.name)}${d.isDefault ? '<small>default</small>' : ''}</button>`).join('')}
    <label class="pop-item toggle"><input type="checkbox" id="pop-bp" ${s.bitPerfect ? 'checked' : ''}/> Bit-perfect mode</label>
    ${o ? `<div class="pop-note">Now: ${esc(o.device)} · ${+(o.sampleRate / 1000).toFixed(1)} kHz · ${esc(o.format)} · ${esc(o.mode)}${o.resampled ? ' · resampled' : ''}</div>` : ''}
    ${spChoices ? `<div class="pop-sep"></div><div class="pop-title">Spotify Connect device</div>
      ${spChoices.length ? spChoices.map((d) => `<button class="pop-item${spPicked?.id === d.id ? ' selected' : ''}" data-spdev="${esc(d.id)}">${esc(d.name)}<small>${esc(d.type)}</small></button>`).join('')
        : '<div class="pop-note">No devices. Open the Spotify app on this computer.</div>'}
      <button class="pop-item" data-spopen>Open Spotify app</button>
      <div class="pop-note">For lossless: Spotify → Settings → Audio quality → Lossless.</div>` : ''}`;
});
pop.addEventListener('click', guard(async (e) => {
  e.stopPropagation();
  const out = e.target.closest('[data-out]');
  if (out) {
    await saveSettings({ outputDevice: out.dataset.out || null });
    pop.hidden = true;
    return toast(`Output: ${out.dataset.out || 'System default'}`, { ms: 2000 });
  }
  const sp = e.target.closest('[data-spdev]');
  if (sp) {
    player.spotifyDeviceId = sp.dataset.spdev;
    await saveSettings({ spotifyDeviceId: sp.dataset.spdev });
    pop.hidden = true;
    return;
  }
  if (e.target.closest('[data-spopen]')) return api.openUrl('spotify:');
}));
pop.addEventListener('change', guard(async (e) => {
  if (e.target.id === 'pop-bp') await saveSettings({ bitPerfect: e.target.checked });
}));
document.addEventListener('click', (e) => {
  if (!pop.hidden && !e.target.closest('.popover-anchor')) pop.hidden = true;
});


// ---------------------------------------------------------------- autoplay
// When the last song in the queue starts, add up to 20 similar ones so the music carries on:
// SoundCloud's related tracks; for Spotify, the artists' popular songs and songs in their genres
// (Spotify removed recommendations for apps like Tempo); for your files, the same artists and a few
// others from your library.
const auto = { busy: false, seededBy: null, played: [] };

function rememberPlayed(t) {
  if (!t || auto.played[auto.played.length - 1] === t.id) return;
  auto.played.push(t.id);
  if (auto.played.length > 300) auto.played.shift();
}

const pick = (arr, n) => shuffleCopy(arr).slice(0, n);
function shuffleCopy(a) {
  const b = a.slice();
  for (let i = b.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [b[i], b[j]] = [b[j], b[i]];
  }
  return b;
}

async function relatedFor(t) {
  const recent = player.queue.slice(Math.max(0, player.index - 4), player.index + 1);
  if (t.source === 'soundcloud' && t.urn && scAvailable()) return api.soundcloud.related(t.urn);
  if (t.source === 'spotify' && state.sp.connected) {
    const ids = [...new Set([t, ...recent.reverse()].filter((x) => x.source === 'spotify').flatMap((x) => (x.artists || []).map((a) => a.id)).filter(Boolean))];
    if (ids.length) return api.spotify.moreLike(ids.slice(0, 2));
  }
  if (t.source === 'local') {
    const names = new Set(recent.flatMap((x) => splitArtists(x.artist)).map((a) => a.toLowerCase()));
    const playable = state.local.filter((x) => x.playable !== false);
    const same = playable.filter((x) => splitArtists(x.artist).some((a) => names.has(a.toLowerCase())));
    return [...pick(same, 10), ...pick(playable, 15)];
  }
  return [];
}

async function maybeAutoplay() {
  const t = player.current;
  if (!state.settings?.autoplay || !t || player.locked || player.context || player.repeat !== 'off') return;
  if (player.index < player.queue.length - 1 || auto.busy || auto.seededBy === t.id) return;
  auto.busy = true;
  auto.seededBy = t.id;
  try {
    const skip = new Set([...player.queue.map((x) => x.id), ...auto.played]);
    const seen = new Set();
    const found = (await relatedFor(t)).filter((x) => {
      const key = `${String(x.title).toLowerCase()}|${String(x.artist).toLowerCase()}`;
      if (!isPlayable(x) || x.access === 'preview' || skip.has(x.id) || seen.has(key)) return false;
      seen.add(key);
      return true;
    });
    const add = found.slice(0, 20).map((x) => ({ ...x, autoplay: true }));
    if (!add.length || player.current?.id !== t.id) return;
    const ended = !player.playing && !player.loading && player.index === player.queue.length - 1;
    player.appendAuto(add);
    if (ended) player.next(); // the queue ran out while we were looking
  } catch (e) {
    console.warn('autoplay', e);
  } finally {
    auto.busy = false;
  }
}

player.addEventListener('track', () => {
  rememberPlayed(player.current);
  maybeAutoplay();
});
player.addEventListener('queue', () => maybeAutoplay());

function renderAutoplayButton() {
  $('#btn-autoplay').classList.toggle('on', !!state.settings?.autoplay);
}
$('#btn-autoplay').onclick = guard(async () => {
  const on = !state.settings.autoplay;
  await saveSettings({ autoplay: on });
  renderAutoplayButton();
  toast(on ? 'Autoplay on: similar songs play when the queue ends' : 'Autoplay off', { ms: 2000 });
  if (on) maybeAutoplay();
});

// ---------------------------------------------------------------- artist & album links
const splitArtists = (s) => String(s || '').split(/\s*(?:,|&|;| feat\.? | ft\.? | x )\s*/i).map((x) => x.trim()).filter(Boolean);

/** The artist line of a track, with each artist clickable on its own service. */
function artistLinks(t) {
  if (!t) return '';
  if (t.source === 'spotify') {
    const list = t.artists?.length ? t.artists : splitArtists(t.artist).map((name) => ({ name }));
    return list.map((a) => `<a class="link" data-artist-sp="${esc(a.id || '')}" data-name="${esc(a.name)}">${esc(a.name)}</a>`).join(', ');
  }
  if (t.source === 'soundcloud') {
    return t.artistId ? `<a class="link" data-artist-sc="${esc(t.artistId)}" data-name="${esc(t.artist)}">${esc(t.artist)}</a>` : esc(t.artist);
  }
  if (t.source === 'local') {
    return splitArtists(t.artist).map((a) => `<a class="link" data-artist-local="${esc(a)}">${esc(a)}</a>`).join(', ') || esc(t.artist);
  }
  return esc(t.artist);
}

function albumLink(t) {
  if (!t.album) return '';
  if (t.source === 'spotify' && t.albumId) return `<a class="link" data-album-sp="${esc(t.albumId)}" data-name="${esc(t.album)}" data-art="${esc(t.artwork || '')}">${esc(t.album)}</a>`;
  if (t.source === 'local') return `<a class="link" data-album-local="${esc(t.album)}" data-artist="${esc(t.albumArtist || splitArtists(t.artist)[0] || '')}">${esc(t.album)}</a>`;
  return esc(t.album);
}

// ---------------------------------------------------------------- album from the artwork
// Clicking a song's cover in the player, the queue or History opens the album it's from.
/** Whether Tempo can try to open this song's album. */
const hasAlbum = (t) =>
  !!t &&
  ((t.source === 'spotify' && (t.albumId || (t.album && state.sp.connected))) ||
    (t.source === 'local' && !!t.album) ||
    (t.source === 'soundcloud' && (!!t.scAlbum || (!!t.artistId && t.scAlbum !== null))));
const albumTip = (t) => (t.album ? `Open the album “${t.album}”` : 'Open the album it’s on');
/** Cover art that opens the album: a class and a tooltip for those that can. */
const artAttrs = (t) => (hasAlbum(t) ? ` art-link" title="${esc(albumTip(t))}` : '');
/** What SoundCloud said about songs' albums (urn -> album card, or null for none), this session. */
const scAlbumOf = new Map();
const openAlbumOf = guard(async (t) => {
  if (!hasAlbum(t)) return;
  const main = splitArtists(t.artist)[0] || t.artist || '';
  if (t.source === 'spotify') {
    if (t.albumId) return go({ type: 'sp-album', id: t.albumId, name: t.album, artwork: t.artwork });
    // A song that came without its album's id (from a session, say): one search by album and artist.
    const r = await api.spotify.search(`album:"${t.album.replace(/"/g, '')}" artist:"${main.replace(/"/g, '')}"`).catch(() => ({ tracks: [] }));
    const hit = r.tracks.find((x) => x.albumId && norm(x.album) === norm(t.album));
    if (hit) return go({ type: 'sp-album', id: hit.albumId, name: hit.album, artwork: hit.artwork });
  }
  if (t.source === 'local') return go({ type: 'local-album', name: t.album, artist: t.albumArtist || main });
  if (t.source === 'soundcloud') {
    // SoundCloud songs don't say which album they're on: one from an album page remembers it,
    // otherwise SoundCloud is asked (once per song).
    let card = t.scAlbum || scAlbumOf.get(t.urn);
    if (card === undefined) {
      card = await api.soundcloud.albumOf(t.urn, t.artistId);
      scAlbumOf.set(t.urn, card || null);
    }
    if (card) return go({ type: 'sc-pl', id: card.id, name: card.name, artwork: card.artwork, kind: 'album' });
    t.scAlbum = null; // no album: its cover stops offering one
    $('#np-art').classList.toggle('art-link', hasAlbum(player.current));
    return toast(`“${t.title}” isn't on an album on SoundCloud`, { ms: 2500 });
  }
  toast(`Couldn't find the album “${t.album}”`, { ms: 2500 });
});

// ---------------------------------------------------------------- genres
// Genre tags on artist pages come from MusicBrainz, which knows which artist is which through
// the Spotify and SoundCloud links people add there. A tag opens the artists with that tag,
// most listened first (ListenBrainz); SoundCloud follower counts arrive in the background.
const tagChipCache = new Map(); // `${source}|${id}` -> tags (or [] when MusicBrainz has none)

async function showTagChips(source, id, name, link) {
  const key = `${source}|${id}`;
  const view = state.viewToken;
  let tags = tagChipCache.get(key);
  if (!tags) {
    const r = await api.genres.artistTags(source, id, name, link).catch((e) => (console.warn('genres', e), null));
    tags = r?.tags || [];
    if (r) tagChipCache.set(key, tags);
  }
  if (view !== state.viewToken || !tags.length || $('#tag-chips')) return;
  $('.vh-sub')?.insertAdjacentHTML(
    'afterend',
    `<div class="tag-chips" id="tag-chips">${tags
      .map((t) => `<button class="chip-tag${t.genre ? ' genre' : ''}" data-genre="${esc(t.name)}" title="Artists tagged ${esc(t.name)}">${esc(t.name)}</button>`)
      .join('')}</div>`
  );
}

let tagSort = 'match'; // how strongly people tagged them: a better fit than raw popularity
let tagPage = null; // { name, artists }
const TAG_SORTS = [['match', 'Best match'], ['listeners', 'Most listeners'], ['followers', 'SoundCloud followers']];
const tagOrder = {
  listeners: (a, b) => (b.listeners ?? -1) - (a.listeners ?? -1) || b.votes - a.votes,
  followers: (a, b) => (b.scFollowers ?? -1) - (a.scFollowers ?? -1) || (b.listeners ?? -1) - (a.listeners ?? -1),
  match: (a, b) => b.votes - a.votes || (b.listeners ?? -1) - (a.listeners ?? -1)
};
const sortButtons = () =>
  TAG_SORTS.map(([k, label]) => `<button class="btn${tagSort === k ? ' on' : ''}" data-action="tag-sort" data-sort="${k}">${label}</button>`).join('');

/** Artists / Albums / Songs, at the top of a genre's page. */
const tagTabs = (on) =>
  [['artists', 'Artists'], ['albums', 'Albums'], ['songs', 'Songs']]
    .map(([k, label]) => `<button class="btn tab${on === k ? ' on' : ''}" data-tab="${k}">${label}</button>`).join('') + '<span class="tab-gap"></span>';

function tagView(name) {
  return {
    kicker: 'Genre', title: name, icon: I.wave, tint: '', noPlay: true, noMixAll: true, filter: false,
    sub: 'Artists with this tag on MusicBrainz',
    actions: tagTabs('artists') + sortButtons(),
    load: async () => {
      tagPage = { name, artists: await api.genres.tagArtists(name) };
      return { tracks: [], next: null };
    },
    empty: ' ',
    extra: tagGrid
  };
}

const TILE_TINTS = ['#5a3a26', '#3e3a52', '#2f4a46', '#4a3550', '#55392f', '#3b4a33', '#34404f', '#4f4428'];
function tagGrid() {
  if (!tagPage) return '';
  const list = [...tagPage.artists].sort(tagOrder[tagSort]);
  if (!list.length) return `<div class="empty">${I.wave}<h3>No artists with this tag yet</h3><p>MusicBrainz doesn't have artists tagged “${esc(tagPage.name)}”.</p></div>`;
  const waiting = list.filter((a) => a.pending).length;
  const tile = (a) => {
    const initials = a.name.split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0]).join('').toUpperCase();
    const tint = TILE_TINTS[[...a.mbid].reduce((h, c) => h + c.charCodeAt(0), 0) % TILE_TINTS.length];
    const sub = [a.listeners != null ? `${compact.format(a.listeners)} listeners` : '', a.scFollowers != null ? `${compact.format(a.scFollowers)} on SoundCloud` : '']
      .filter(Boolean).join(' · ') || a.note || '';
    const art = a.image
      ? `<div class="tile-art round" style="background-image:${cssUrl(a.image)}"></div>`
      : `<div class="tile-art round initials" style="background:${tint}">${esc(initials)}</div>`;
    return `<button class="tile" data-tag-artist="${esc(a.mbid)}" data-name="${esc(a.name)}">
      ${art}
      <div class="tile-title">${esc(a.name)}</div><div class="tile-sub">${esc(sub)}</div></button>`;
  };
  return `<section class="cards"><h3>${list.length} artists</h3>
      ${waiting ? `<p class="tag-note">Adding pictures${state.sc.connected ? ' and SoundCloud follower counts' : ''} in the background, about one artist every 4 seconds: ${list.length - waiting} of ${list.length} so far.</p>` : ''}
      <div class="card-grid">${list.map(tile).join('')}</div></section>
    <p class="tag-credit">Genres and tags from <a data-href="https://musicbrainz.org/tag/${encodeURIComponent(tagPage.name)}">MusicBrainz</a> (CC BY-NC-SA 3.0). Listener counts from ListenBrainz; follower counts from SoundCloud.</p>`;
}

const onArtistsTab = () => state.view.type === 'tag' && (!state.view.tab || state.view.tab === 'artists');

function setTagSort(k) {
  tagSort = k;
  document.querySelectorAll('[data-action="tag-sort"]').forEach((b) => b.classList.toggle('on', b.dataset.sort === k));
  if (onArtistsTab()) $('#view-extra').innerHTML = tagGrid();
}

const openTagArtist = guard(async (mbid, name) => {
  const where = await api.genres.open(mbid, name);
  if (where.spotify && state.sp.connected) return go({ type: 'sp-artist', id: where.spotify, name });
  if (where.soundcloud && state.sc.connected) return go({ type: 'sc-artist', id: where.soundcloud, name });
  if (state.sp.connected) return findSpotifyArtist(name);
  toast(`Couldn't find ${name} on your services`, { error: true });
});

// A follower count arrived: update the open genre page (at most once a second).
let tagRedraw = 0;
listen('genres://sc', ({ mbid, urn, followers, image } = {}) => {
  const a = tagPage?.artists.find((x) => x.mbid === mbid);
  if (a) Object.assign(a, { scFollowers: followers ?? null, scUrn: urn ?? '', image: image || null, pending: false });
  if (!onArtistsTab() || tagRedraw) return;
  tagRedraw = setTimeout(() => {
    tagRedraw = 0;
    if (onArtistsTab()) $('#view-extra').innerHTML = tagGrid();
  }, 1000);
});

$('#view-extra').addEventListener('click', (e) => {
  const link = e.target.closest('[data-href]');
  if (link) api.openUrl(link.dataset.href);
});

// ---------------------------------------------------------------- following artists
// What we know about who you follow, so the button shows the right state right away.
const followKnown = new Map(); // `${source}|${id}` -> true/false

function followButton(source, id) {
  const ok = source === 'spotify' ? state.sp.connected : state.sc.connected;
  if (!ok || !id) return '';
  const on = followKnown.get(`${source}|${id}`) === true;
  return `<button class="btn${on ? ' following' : ''}" id="follow-btn" data-action="follow" data-src="${source}" data-id="${esc(id)}">${I.follow}<span>${on ? 'Following' : 'Follow'}</span></button>`;
}

function paintFollow(btn, on) {
  btn.classList.toggle('following', on);
  btn.querySelector('span').textContent = on ? 'Following' : 'Follow';
  btn.title = on ? 'Click to unfollow' : '';
}

async function syncFollowButton() {
  const btn = $('#follow-btn');
  if (!btn) return;
  const { src, id } = btn.dataset;
  const on = await api.follows.status(src, id).catch(() => null);
  if (on == null || !btn.isConnected) return;
  followKnown.set(`${src}|${id}`, on);
  paintFollow(btn, on);
}

async function toggleFollow(btn) {
  const { src, id } = btn.dataset;
  const want = !btn.classList.contains('following');
  btn.disabled = true;
  try {
    await api.follows.set(src, id, want);
    followKnown.set(`${src}|${id}`, want);
    paintFollow(btn, want);
    const name = $('.vh-title')?.textContent || 'this artist';
    toast(want ? `Following ${name} on ${srcName[src]}` : `Unfollowed ${name}`, { ms: 2000 });
  } catch (e) {
    toast(e.message, { error: true, ms: 6000 });
  } finally {
    btn.disabled = false;
  }
}

/** Your playlists on a service, as a grid: they used to fill the sidebar. */
function playlistsView(source) {
  const sp = source === 'spotify';
  const lists = () => (sp ? state.sp.playlists : state.sc.playlists) || [];
  const songs = (n) => (n != null ? `${n} song${n === 1 ? '' : 's'}` : '');
  const spView = (p) => ({ type: 'sp-pl', id: p.id, name: p.name, artwork: p.artwork, uri: p.uri, readable: p.readable !== false, count: p.count, owner: p.owner });
  const scView = (p) => ({ type: 'sc-pl', id: p.id, name: p.name, artwork: p.artwork, kind: p.type });
  return {
    kicker: sp ? 'Spotify' : 'SoundCloud', title: 'Playlists', icon: I.list,
    tint: source, noPlay: true, noMixAll: true, filter: false,
    sub: sp ? 'Playlists you made, collaborate on or follow' : 'Your playlists and albums, and ones you liked',
    static: () => [],
    empty: ' ',
    extra: () => {
      const all = lists().map((p) => ({ ...p, sub: [songs(p.count), sp && p.owner ? `by ${p.owner}` : ''].filter(Boolean).join(' · ') }));
      if (!all.length) return `<div class="empty">${I.list}<h3>No playlists yet</h3><p>Playlists you make or save on ${sp ? 'Spotify' : 'SoundCloud'} show up here.</p></div>`;
      if (!sp) return cardGrid(`${all.length} playlists`, all, 'sc-pl', { view: scView });
      // Spotify only lets Tempo list the songs of playlists you own or collaborate on.
      const mine = all.filter((p) => p.readable !== false), others = all.filter((p) => p.readable === false);
      return cardGrid('Yours', mine, 'sp-pl', { view: spView }) +
        cardGrid('Saved from others · play as a whole on Spotify', others, 'sp-pl', { view: spView });
    }
  };
}

/** The artists you follow on a service, as a grid of artist tiles. */
function followingView(source) {
  let artists = [];
  const sp = source === 'spotify';
  return {
    kicker: sp ? 'Spotify' : 'SoundCloud', title: 'Following', icon: I.users,
    tint: source, noPlay: true, noMixAll: true, filter: false,
    sub: sp ? 'Artists you follow on Spotify' : 'People you follow on SoundCloud',
    load: async () => {
      artists = await api.follows.list(source);
      for (const a of artists) followKnown.set(`${source}|${a.id}`, true);
      if (!sp) for (const a of artists) a.sub = a.followers != null ? `${Number(a.followers).toLocaleString()} followers` : '';
      return { tracks: [], next: null };
    },
    empty: ' ',
    extra: () =>
      artists.length
        ? cardGrid(`${artists.length} ${sp ? 'artists' : 'people'}`, artists, sp ? 'sp-artist' : 'sc-artist', { round: true })
        : `<div class="empty">${I.users}<h3>You don't follow anyone here yet</h3><p>Open an artist and press <b>Follow</b>.</p></div>`
  };
}



// ---------------------------------------------------------------- genres page
// Discover → Genres: the genres of the artists you follow, then well-known ones, and a search box
// for the other ~2,000 MusicBrainz genres (any tag works too).
const WELL_KNOWN = [
  'pop', 'rock', 'hip hop', 'contemporary r&b', 'electronic', 'house', 'techno', 'drum and bass', 'dubstep', 'trap', 'drill',
  'jazz', 'soul', 'neo soul', 'funk', 'disco', 'blues', 'country', 'folk', 'singer-songwriter', 'indie rock', 'alternative rock',
  'punk rock', 'emo', 'heavy metal', 'shoegaze', 'ambient', 'synth-pop', 'hyperpop', 'grime', 'uk garage', 'trance',
  'k-pop', 'j-pop', 'reggae', 'reggaeton', 'afrobeats', 'latin pop', 'gospel', 'classical'
];
let genreNames = null; // every MusicBrainz genre, once loaded
let myGenres = null;
let genreQuery = '';

const genreTint = (name) => TILE_TINTS[[...name].reduce((h, c) => h + c.charCodeAt(0), 0) % TILE_TINTS.length];
const genreTile = (name, sub = '') =>
  `<button class="genre-tile" data-genre="${esc(name)}" style="background:${genreTint(name)}"><span>${esc(name)}</span>${sub ? `<small>${esc(sub)}</small>` : ''}</button>`;

function genresView() {
  return {
    kicker: 'Discover', title: 'Genres', icon: I.wave, tint: '', noPlay: true, noMixAll: true, filter: false,
    sub: 'Browse artists, albums and songs by genre',
    actions: `<input class="filter genre-search" id="genre-search" placeholder="Search genres" value="${esc(genreQuery)}" />`,
    load: async () => {
      myGenres = await api.genres.mine().catch(() => null);
      return { tracks: [], next: null };
    },
    empty: ' ',
    extra: genresGrid
  };
}

/** Genres matching what's typed, closest first; what was typed itself comes last (any tag works). */
function genreHits(text) {
  const q = norm(text);
  const all = genreNames?.length ? genreNames : WELL_KNOWN;
  const hits = all.filter((g) => norm(g).includes(q)).sort((a, b) => norm(a).indexOf(q) - norm(b).indexOf(q) || a.length - b.length).slice(0, 40);
  const typed = text.trim().toLowerCase();
  if (!hits.includes(typed)) hits.push(typed);
  return hits;
}

function genresGrid() {
  let out = '';
  if (norm(genreQuery)) {
    const hits = genreHits(genreQuery);
    out += `<section class="cards"><h3>Matching genres</h3>${genreNames ? '' : '<p class="tag-note">Loading the full list of genres…</p>'}<div class="genre-grid">${hits.map((g) => genreTile(g)).join('')}</div></section>`;
    return out;
  }
  const mine = myGenres?.genres || [];
  if (mine.length) {
    out += `<section class="cards"><h3>Your genres</h3><p class="tag-note">From the artists you follow${myGenres.pending ? `. Still looking up ${myGenres.pending} of ${myGenres.followed} in the background` : ''}.</p>
      <div class="genre-grid">${mine.map((g) => genreTile(g.name, `${g.artists} artist${g.artists === 1 ? '' : 's'} you follow`)).join('')}</div></section>`;
  } else if (myGenres?.followed || myGenres?.pending) {
    out += `<p class="tag-note">Your genres show up here as Tempo looks up the artists you follow in the background.</p>`;
  }
  out += `<section class="cards"><h3>Well-known genres</h3><div class="genre-grid">${WELL_KNOWN.map((g) => genreTile(g)).join('')}</div></section>`;
  out += `<p class="tag-credit">Genres from <a data-href="https://musicbrainz.org/genres">MusicBrainz</a> (CC BY-NC-SA 3.0).</p>`;
  return out;
}

$('#view-header').addEventListener('input', (e) => {
  if (e.target.id !== 'genre-search') return;
  genreQuery = e.target.value;
  if (genreQuery && !genreNames) {
    genreNames = [];
    api.genres.all().then((list) => {
      genreNames = list;
      if (state.view.type === 'genres') $('#view-extra').innerHTML = genresGrid();
    }, () => (genreNames = null));
  }
  $('#view-extra').innerHTML = genresGrid();
});
$('#view-header').addEventListener('keydown', (e) => {
  if (e.target.id !== 'genre-search' || e.key !== 'Enter' || !e.target.value.trim()) return;
  go({ type: 'tag', name: genreHits(e.target.value)[0] });
});

// ---------------------------------------------------------------- a genre's albums
let tagAlbums = null; // { name, albums }
let albumSort = 'listeners';
const albumSortButtons = () =>
  [['listeners', 'Most listeners'], ['match', 'Best match']].map(([k, l]) => `<button class="btn${albumSort === k ? ' on' : ''}" data-action="album-sort" data-sort="${k}">${l}</button>`).join('');

function tagAlbumsView(name) {
  return {
    kicker: 'Genre', title: name, icon: I.wave, tint: '', noPlay: true, noMixAll: true, filter: false,
    sub: 'Albums and EPs with this tag on MusicBrainz',
    actions: tagTabs('albums') + albumSortButtons(),
    load: async () => {
      tagAlbums = { name, albums: await api.genres.tagAlbums(name) };
      return { tracks: [], next: null };
    },
    empty: ' ',
    extra: albumGrid
  };
}

function albumGrid() {
  if (!tagAlbums) return '';
  const order = albumSort === 'match'
    ? (a, b) => b.votes - a.votes || (b.listeners ?? -1) - (a.listeners ?? -1)
    : (a, b) => (b.listeners ?? -1) - (a.listeners ?? -1) || b.votes - a.votes;
  const list = [...tagAlbums.albums].sort(order);
  if (!list.length) return `<div class="empty">${I.disc}<h3>No albums with this tag yet</h3><p>MusicBrainz doesn't have albums tagged “${esc(tagAlbums.name)}”. Try the Artists or Songs tab.</p></div>`;
  const tile = (a) => `<button class="tile" data-tag-album="${esc(a.mbid)}" title="${esc(`${a.title} · ${a.artist}`)}">
      <div class="tile-art" style="background-image:${cssUrl(a.artwork)}">${I.disc}</div>
      <div class="tile-title">${esc(a.title)}</div><div class="tile-sub">${esc(a.artist)}</div>
      <div class="tile-sub">${esc([a.kind === 'ep' ? 'EP' : '', a.year, a.listeners != null ? `${compact.format(a.listeners)} listeners` : ''].filter(Boolean).join(' · '))}</div></button>`;
  return `<section class="cards"><h3>${list.length} albums</h3><div class="card-grid">${list.map(tile).join('')}</div></section>
    <p class="tag-credit">Albums and tags from <a data-href="https://musicbrainz.org/tag/${encodeURIComponent(tagAlbums.name)}">MusicBrainz</a> (CC BY-NC-SA 3.0). Listener counts from ListenBrainz; cover art from the Cover Art Archive.</p>`;
}

function setAlbumSort(k) {
  albumSort = k;
  document.querySelectorAll('[data-action="album-sort"]').forEach((b) => b.classList.toggle('on', b.dataset.sort === k));
  if (state.view.type === 'tag' && state.view.tab === 'albums') $('#view-extra').innerHTML = albumGrid();
}

/** Opens a genre page's album on Spotify, or its artist on SoundCloud. */
const openTagAlbum = guard(async (mbid) => {
  const a = tagAlbums?.albums.find((x) => x.mbid === mbid);
  if (!a) return;
  if (state.sp.connected) {
    const main = splitArtists(a.artist)[0] || a.artist;
    const r = await api.spotify.search(`album:"${a.title.replace(/"/g, '')}" artist:"${main.replace(/"/g, '')}"`).catch(() => ({ tracks: [] }));
    const want = norm(a.title);
    const hit = r.tracks.find((t) => norm(t.album) === want) || r.tracks.find((t) => norm(t.album).startsWith(want));
    if (hit?.albumId) return go({ type: 'sp-album', id: hit.albumId, name: hit.album, artwork: hit.artwork });
  }
  if (a.artistMbid) {
    const where = await api.genres.open(a.artistMbid, a.artist).catch(() => ({}));
    if (where.soundcloud && state.sc.connected) {
      toast(`“${a.title}” isn't on Spotify here; opening ${a.artist} on SoundCloud`, { ms: 3500 });
      return go({ type: 'sc-artist', id: where.soundcloud, name: a.artist });
    }
    if (where.spotify && state.sp.connected) {
      toast(`Couldn't find “${a.title}” on Spotify; opening ${a.artist}`, { ms: 3500 });
      return go({ type: 'sp-artist', id: where.spotify, name: a.artist });
    }
  }
  toast(`Couldn't find “${a.title}” on your services`, { error: true });
});

$('#view-extra').addEventListener('click', (e) => {
  const el = e.target.closest('[data-tag-album]');
  if (el) openTagAlbum(el.dataset.tagAlbum);
});

// ---------------------------------------------------------------- a genre's songs
// Songs come from MusicBrainz; each is then found on your Spotify, SoundCloud or own music (the
// same matching Listen together uses), one every couple of seconds: Spotify's limit for apps like
// Tempo is low, and a whole page of searches at once can use it up.
function tagSongsView(name) {
  return {
    kicker: 'Genre', title: name, icon: I.wave, tint: '', filter: true,
    sub: 'The most played songs of its best-matching artists, then songs tagged with it',
    actions: tagTabs('songs'),
    load: async () => {
      const token = state.viewToken;
      const songs = await api.genres.tagSongs(name);
      let last = null;
      const list = songs.map((s) => {
        const t = {
          id: `mb:${s.mbid}`, source: 'musicbrainz', title: s.title, artist: s.artist, album: s.album, durationMs: s.durationMs,
          isrc: s.isrc || '', artwork: s.artwork, access: 'blocked', _finding: true, unplayableReason: 'Still looking for this song on your services',
          _group: s.why !== last ? (s.why === 'top' ? 'Top songs of its artists' : 'Tagged with this genre') : ''
        };
        last = s.why;
        return t;
      });
      setTimeout(() => findSongs(list, token), 0);
      return { tracks: list, next: null };
    },
    empty: `<div class="empty">${I.list}<h3>No songs found for this genre</h3><p>MusicBrainz doesn't have enough about this genre yet. Try the Artists tab.</p></div>`
  };
}

async function findSongs(list, token) {
  let timer = 0;
  const redraw = () => {
    if (timer) return;
    timer = setTimeout(() => {
      timer = 0;
      if (token === state.viewToken) drawTracks(), markPlaying();
    }, 300);
  };
  for (let i = 0; i < list.length && token === state.viewToken; i++) {
    const want = list[i];
    const found = await resolveForMe(want).catch(() => null);
    if (token !== state.viewToken) return;
    list[i] = found
      ? { ...found, _group: want._group }
      : { ...want, _finding: false, unplayableReason: 'Not found on Spotify, SoundCloud or in your music' };
    redraw();
    if (i + 1 < list.length) await new Promise((r) => setTimeout(r, 2000));
  }
}


// ---------------------------------------------------------------- blend
// "Blend tastes" in Listen together: whoever presses it asks everyone in the session; each person
// who agrees shares a taste snapshot (their liked songs and most played songs: titles, artists,
// ids, no files) through the session, and every participant's Tempo builds the same kind of mix
// from all the snapshots: songs you share first, then songs by artists you share, then everyone's
// favourites taking turns. Each person's copy plays from their own services.
const blends = new Map(); // id -> { mine, askedByMe, shares: Map(memberId -> { name, snap }), timer, run }
let tasteCache = null; // { at, snap }: reused for 10 minutes
const BLEND_SIZE = 50;

/** Your liked and most played songs, strongest first: [{ track, w, liked, plays }]. */
async function tasteSnapshot() {
  if (tasteCache && Date.now() - tasteCache.at < 10 * 60e3) return tasteCache.snap;
  const byId = new Map();
  const add = (t, { w = 0, liked = false, play = false } = {}) => {
    if (!t?.id || !['spotify', 'soundcloud', 'local'].includes(t.source)) return;
    const x = byId.get(t.id) || { track: t, w: 0, liked: false, plays: 0 };
    x.w += w;
    x.liked ||= liked;
    if (play) x.plays += 1;
    byId.set(t.id, x);
  };
  // What you actually play (History is on this computer: no requests).
  for (const { track } of await api.history.list().catch(() => [])) add(restoreMixTrack(track), { w: 1, play: true });
  // What you've liked: a few pages, so a blend costs only a handful of requests.
  const pages = async (load, n) => {
    let cursor = null;
    for (let i = 0; i < n; i++) {
      const p = await load(cursor).catch(() => null);
      if (!p) return;
      p.tracks.forEach((t) => add(t, { w: 3, liked: true }));
      if ((cursor = p.next) == null) return;
    }
  };
  if (state.sp.connected) await pages((c) => api.spotify.saved(c), 3);
  if (state.sc.connected) await pages((c) => api.soundcloud.likes(c), 2);
  const snap = [...byId.values()].sort((a, b) => b.w - a.w).slice(0, BLEND_MAX);
  tasteCache = { at: Date.now(), snap };
  return snap;
}

/** The same recording, across services: ISRC, or main artist and title. */
const blendKey = (t) => (t.isrc ? `isrc:${t.isrc}` : `${describe(t).main}|${describe(t).title}`);
const artistKeysOf = (t) => {
  const d = describe(t);
  return d.artists.length ? d.artists : d.main ? [d.main] : [];
};

/**
 * The blend itself: up to 50 songs. `people`: [{ id, name, snap }], you included (id 'me').
 * Returns { tracks: [{ track, by: [names] }], sharedSongs, sharedArtists }.
 */
function buildBlend(people) {
  people = [...people].sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
  const songs = new Map(); // key -> { score, by: Map(personId -> { name, track, w }) }
  const artistOwners = new Map(); // artist -> Set(personId)
  for (const p of people) {
    for (const x of p.snap) {
      const k = blendKey(x.track);
      const s = songs.get(k) || { key: k, score: 0, by: new Map() };
      s.score += x.w;
      if (!s.by.has(p.id)) s.by.set(p.id, { name: p.name, track: x.track, w: x.w });
      songs.set(k, s);
      for (const a of artistKeysOf(x.track)) {
        if (!artistOwners.has(a)) artistOwners.set(a, new Set());
        artistOwners.get(a).add(p.id);
      }
    }
  }
  const picked = new Map(); // key -> { track, by }
  // Your own copy when you have the song; otherwise the first person's.
  const take = (s, byIds = [...s.by.keys()]) => {
    if (picked.has(s.key) || picked.size >= BLEND_SIZE) return;
    const own = s.by.get('me') || s.by.get(byIds[0]) || [...s.by.values()][0];
    picked.set(s.key, { track: own.track, by: [...s.by.values()].map((v) => v.name) });
  };
  // 1. Songs more than one of you have.
  const shared = [...songs.values()].filter((s) => s.by.size > 1).sort((a, b) => b.by.size - a.by.size || b.score - a.score);
  shared.slice(0, 15).forEach((s) => take(s));
  // 2. Each person's favourites by artists more than one of you like, taking turns.
  const sharedArtists = [...artistOwners.entries()].filter(([, o]) => o.size > 1).map(([a]) => a);
  const sharedSet = new Set(sharedArtists);
  const turns = (filter, limit) => {
    const lists = people.map((p) => p.snap.filter((x) => filter(x)).map((x) => songs.get(blendKey(x.track))));
    let added = 0;
    for (let i = 0; added < limit && lists.some((l) => i < l.length); i++) {
      for (const l of lists) {
        const s = l[i];
        if (!s || picked.has(s.key) || added >= limit || picked.size >= BLEND_SIZE) continue;
        take(s);
        added++;
      }
    }
  };
  turns((x) => artistKeysOf(x.track).some((a) => sharedSet.has(a)), 15);
  // 3. Everyone's favourites, taking turns, until the mix is full.
  turns(() => true, BLEND_SIZE);
  return { tracks: [...picked.values()], sharedSongs: shared.length, sharedArtists: sharedArtists.length };
}

const myBlendName = () => group.name || state.settings.groupName || 'You';
const blendLabel = (names, everyone) => (names.length > 1 && names.length === everyone ? (everyone === 2 ? 'Both' : 'Everyone') : names.join(' + '));

/** Builds (or rebuilds) blend `id` as a mix, once there are at least two snapshots. */
async function makeBlend(id) {
  const b = blends.get(id);
  if (!b?.mine || b.shares.size < 2) return;
  const run = (b.run = (b.run || 0) + 1);
  const people = [...b.shares.entries()].map(([pid, v]) => ({ id: pid, name: v.name, snap: v.snap }));
  const { tracks, sharedSongs, sharedArtists } = buildBlend(people);
  // Each song as it plays here: directly, your own copy, or the same recording on your services
  // (looked up gently, one every second or so, only when needed).
  const p = progressToast('Making your blend…');
  const out = [];
  let missing = 0;
  for (let i = 0; i < tracks.length; i++) {
    if (b.run !== run) return; // a newer snapshot arrived: that build takes over
    const { track, by } = tracks[i];
    const looked = knownMatch(track) === undefined;
    const t = await resolveForMe(track).catch(() => null);
    if (t) out.push({ ...t, blendBy: blendLabel(by, people.length) });
    else missing++;
    p.set((i + 1) / tracks.length, `Making your blend… ${i + 1} of ${tracks.length}`);
    if (looked && t !== track) await new Promise((r) => setTimeout(r, 1200));
  }
  if (b.run !== run) return;
  const names = people.map((x) => (x.id === 'me' ? myBlendName() : x.name)).sort((a, c) => a.localeCompare(c));
  const name = `Blend · ${names.join(' + ')}`.slice(0, 80);
  // One mix per group of people: a new blend replaces the last one.
  for (const m of state.mixes.filter((m) => m.name === name)) await api.mixes.remove(m.id).catch(() => {});
  const mix = await api.mixes.create(name);
  await api.mixes.add(mix.id, out);
  await refreshMixes();
  b.mixId = mix.id;
  p.done(`“${name}” is ready: ${out.length} songs${sharedArtists ? `, ${sharedArtists} artist${sharedArtists === 1 ? '' : 's'} in common` : ''}${sharedSongs ? `, ${sharedSongs} song${sharedSongs === 1 ? '' : 's'} you share` : ''}.${missing ? ` ${missing} ${missing === 1 ? "wasn't" : "weren't"} on your services.` : ''}`, 7000);
  if (state.view.type === 'mix' && state.view.id === b.mixId) go(state.view, { back: true });
  renderGroup();
}

function scheduleBlend(id) {
  const b = blends.get(id);
  if (!b?.mine) return;
  clearTimeout(b.timer);
  b.timer = setTimeout(() => makeBlend(id).catch((e) => toast(`Couldn't make the blend: ${e.message}`, { error: true })), 2500);
}

const startBlend = guard(async () => {
  if (!group.canBlend) return toast('This session’s relay needs an update for blends.', { error: true });
  if (!(await confirmDialog('Blend tastes with this session?', 'Everyone in the session is asked to join in. Tempo shares a snapshot of your liked and most played songs (titles and artists, no files) with the session, and each person who joins gets a mix of everyone’s picks.', { ok: 'Blend' }))) return;
  const id = Array.from(crypto.getRandomValues(new Uint8Array(8)), (x) => x.toString(16).padStart(2, '0')).join('');
  const b = { mine: true, askedByMe: true, shares: new Map() };
  blends.set(id, b);
  group.blendAsk(id);
  const snap = await tasteSnapshot();
  b.shares.set('me', { name: myBlendName(), snap });
  group.blendShare(id, snap);
  toast('Asked everyone to blend. The mix appears as people join in.', { ms: 4500 });
});

group.addEventListener('blend', async ({ detail: { op, id, from, snap } }) => {
  if (!blends.has(id)) blends.set(id, { mine: false, shares: new Map() });
  const b = blends.get(id);
  if (op === 'share') {
    if (!snap?.length) return;
    b.shares.set(from.id, { name: from.name, snap });
    return scheduleBlend(id);
  }
  if (op === 'no') {
    if (b.askedByMe) toast(`${from.name} passed on the blend`, { ms: 3000 });
    return;
  }
  // op === 'ask'
  if (b.asked) return;
  b.asked = true;
  const ok = await confirmDialog(`${from.name} wants to blend tastes`, 'Tempo shares a snapshot of your liked and most played songs (titles and artists, no files) with this session, and makes you a mix of everyone’s picks. It costs only a few requests to Spotify and SoundCloud.', { ok: 'Blend' });
  if (!ok) return group.blendDecline(id);
  b.mine = true;
  const mine = await tasteSnapshot().catch(() => []);
  b.shares.set('me', { name: myBlendName(), snap: mine });
  group.blendShare(id, mine);
  scheduleBlend(id);
});

function blendSection() {
  if (group.members.length < 2) return '';
  if (!group.canBlend) return `<p class="g-note">Blending tastes needs this session's relay to be updated (redeploy it from the latest Tempo).</p>`;
  const made = [...blends.values()].filter((b) => b.mixId && state.mixes.some((m) => m.id === b.mixId)).pop();
  const mix = made && state.mixes.find((m) => m.id === made.mixId);
  return `<div class="g-section"><button class="btn g-wide" data-g="blend">${I.mix}Blend tastes</button>
    <p class="g-note">${mix ? `Your blend: <a class="link" data-g="open-blend" data-id="${esc(mix.id)}">${esc(mix.name)}</a>. Blend again to refresh it.` : 'Makes everyone a mix from each other’s liked and most played songs. Everyone is asked first.'}</p></div>`;
}

// ---------------------------------------------------------------- release radar
// New releases from the artists you follow (the last 8 weeks) and upcoming ones. Out now comes
// from ListenBrainz (MusicBrainz data, no Spotify requests) and SoundCloud's feed by themselves;
// Spotify is asked artist by artist only when you press Check Spotify (or by itself, if you turned
// that on in Settings → Spotify), since that's what used up Spotify's allowance.
let radar = null; // what radar_get returned
let radarKind = 'all';
let radarHeard = null; // what History says you've played
const RADAR_KINDS = [['all', 'All'], ['albums', 'Albums'], ['singles', 'Singles']];
const KIND_LABEL = { album: 'Album', ep: 'EP', single: 'Single', track: 'Song', compilation: 'Compilation', feature: 'Feature' };
const kindShown = (k) =>
  radarKind === 'all' || (radarKind === 'albums' ? ['album', 'ep', 'compilation'].includes(k) : ['single', 'track'].includes(k));

function radarActions() {
  const features = !!state.settings?.radarFeatures;
  return RADAR_KINDS.map(([k, label]) => `<button class="btn${radarKind === k ? ' on' : ''}" data-action="radar-kind" data-kind="${k}">${label}</button>`).join('') +
    `<button class="btn${features ? ' on' : ''}" data-action="radar-features" title="Also show songs where the artists you follow are featured, and compilations they're on">Include features</button>` +
    `<button class="btn" data-action="radar-refresh" title="Look at ListenBrainz and SoundCloud again now">Check now</button>` +
    (state.sp.connected ? `<button class="btn" data-action="radar-spotify" title="Ask Spotify about the artists you follow, longest-unchecked first (Release Radar asks Spotify at most 50 times a day)">Check Spotify</button>` : '');
}

function radarView() {
  return {
    kicker: 'Discover', title: 'Release Radar', icon: I.radar, tint: '', noPlay: true, noMixAll: true, filter: false,
    sub: 'New and upcoming releases from the artists you follow',
    actions: radarActions(),
    load: async () => {
      [radar, radarHeard] = await Promise.all([api.radar.get(true), heardIndex()]);
      api.radar.seen().catch(() => {});
      state.radarUnseen = 0;
      renderNav();
      return { tracks: [], next: null };
    },
    empty: ' ',
    extra: radarGrid
  };
}

/** Songs in History, to tell new releases from ones you've played. */
async function heardIndex() {
  const list = await api.history.list().catch(() => []);
  const ids = new Set(), byName = new Map(), isrcs = new Set();
  for (const { track: t } of list) {
    ids.add(t.id);
    if (t.isrc) isrcs.add(t.isrc);
    const d = describe(t);
    const k = `${d.main}|${d.title}`;
    byName.set(k, [...(byName.get(k) || []), t.durationMs || 0]);
  }
  return { ids, byName, isrcs };
}

/** The same recording: ISRC when both have one, else title, artist and length (within 3 s). */
const songKey = (t) => { const d = describe(t); return `${d.main}|${d.title}`; };
const sameSong = (a, b) =>
  a.isrc && b.isrc ? a.isrc === b.isrc : songKey(a) === songKey(b) && Math.abs((a.durationMs || 0) - (b.durationMs || 0)) <= 3000;

function heard(t) {
  const h = radarHeard;
  if (!h) return false;
  if (h.ids.has(t.id) || (t.isrc && h.isrcs.has(t.isrc))) return true;
  return (h.byName.get(songKey(t)) || []).some((ms) => Math.abs(ms - (t.durationMs || 0)) <= 3000);
}

/** Local midnight of a YYYY-MM-DD date, and how many days from today. */
const dayDate = (ymd) => new Date(`${ymd}T00:00:00`);
function daysFromToday(ymd) {
  const t = new Date();
  t.setHours(0, 0, 0, 0);
  return Math.round((dayDate(ymd) - t) / 86400000);
}
const shortDate = (ymd, weekday = false) =>
  dayDate(ymd).toLocaleDateString(undefined, weekday ? { weekday: 'short', month: 'short', day: 'numeric' } : { month: 'short', day: 'numeric' });

function countdown(ymd) {
  const d = daysFromToday(ymd);
  if (d <= 0) return 'Out today';
  if (d === 1) return 'Tomorrow';
  if (d < 14) return `In ${d} days`;
  return `In ${Math.round(d / 7)} weeks`;
}

/** "New", "8 of 10 songs new", or "Played", from History; when the songs aren't known, "New" for
 * what turned up since you last looked. */
function newness(r) {
  if (!r.tracksKnown || !r.tracks.length) return r.foundAt && r.foundAt > (radar?.seenAt || 0) ? { text: 'New', cls: 'new' } : null;
  const fresh = r.tracks.filter((t) => !heard(t)).length;
  if (fresh === 0) return { text: 'Played', cls: 'played' };
  if (fresh === r.tracks.length) return { text: 'New', cls: 'new' };
  return { text: `${fresh} of ${r.tracks.length} songs new`, cls: 'new' };
}

/** The singles an album's songs came out on earlier, e.g. "Includes A and B, out earlier as singles". */
function earlierSingles(r) {
  if (!['album', 'ep'].includes(r.kind) || !r.tracks.length) return '';
  const singles = radar.releases.filter(
    (x) => x.id !== r.id && x.kind === 'single' && x.followed.id === r.followed.id && x.date <= r.date && x.tracks.some((s) => r.tracks.some((t) => sameSong(s, t)))
  );
  if (!singles.length) return '';
  const names = singles.map((x) => `“${x.title}”`);
  const list = names.length === 1 ? names[0] : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
  return `Includes ${list}, out earlier as single${singles.length === 1 ? '' : 's'}`;
}

/** What clicking a release does: open the album, or play the song. */
function radarOpen(r) {
  if (r.source === 'listenbrainz') return { find: true };
  if (r.source === 'spotify') {
    if (r.kind === 'single' && r.tracks.length === 1) return { play: true };
    return { view: { type: 'sp-album', id: r.openId, name: r.title, artwork: r.artwork, kind: r.kind } };
  }
  if (r.kind === 'track' && r.tracks.length) return { play: true };
  return { view: { type: 'sc-pl', id: r.openId, name: r.title, artwork: r.artwork } };
}

function radarTile(r) {
  const how = radarOpen(r);
  const n = newness(r);
  const inc = earlierSingles(r);
  const sub = [KIND_LABEL[r.kind] || 'Release', r.count > 1 ? `${r.count} songs` : '', shortDate(r.date)].filter(Boolean).join(' · ');
  const attr = how.play ? `data-radar-play="${esc(r.id)}"` : how.find ? `data-radar-find="${esc(r.id)}"` : `data-open='${esc(JSON.stringify(how.view))}'`;
  const from = r.source === 'listenbrainz' ? ' · found on ListenBrainz' : '';
  return `<button class="tile radar-tile" ${attr} title="${esc(`${r.title} · ${r.artist}${from}`)}">
    <div class="tile-art" style="background-image:${cssUrl(r.artwork)}">${r.artwork ? '' : I.disc}
      <span class="badge src ${r.source}"></span>${how.play ? `<span class="tile-play">${I.play}</span>` : ''}</div>
    <div class="tile-title">${esc(r.title)}</div>
    <div class="tile-sub">${esc(r.artist)}</div>
    <div class="tile-sub">${esc(sub)}</div>
    ${n ? `<div class="radar-new ${n.cls}">${esc(n.text)}</div>` : ''}
    ${inc ? `<div class="tile-note">${esc(inc)}</div>` : ''}
  </button>`;
}

function upcomingTile(u) {
  const artist = { type: u.followed.source === 'spotify' ? 'sp-artist' : 'sc-artist', id: u.followed.id, name: u.followed.name };
  return `<button class="tile radar-tile" data-open='${esc(JSON.stringify(artist))}' title="${esc(`${u.title} · ${u.artist}`)}">
    <div class="tile-art" style="background-image:${cssUrl(u.artwork)}">${u.artwork ? '' : I.disc}</div>
    <div class="tile-title">${esc(u.title)}</div>
    <div class="tile-sub">${esc(u.artist)}</div>
    <div class="tile-sub">${esc([KIND_LABEL[u.kind] || 'Release', shortDate(u.date, true)].join(' · '))}</div>
    <div class="radar-new soon">${esc(countdown(u.date))}</div>
  </button>`;
}

function radarGrid() {
  if (!radar) return '';
  const ck = radar.checking;
  const notes = (radar.notes || []).map((n) => `<p class="tag-note">${esc(n)}</p>`).join('');
  const progress = ck ? `<p class="tag-note">${esc(ck.what)}${ck.total > 1 ? `: ${ck.done} of ${ck.total}` : ''}…</p>` : '';
  const how = !state.sp.connected || radar.spotifyAuto
    ? ''
    : `<p class="tag-note">Out now comes from ListenBrainz and SoundCloud, without asking Spotify. ListenBrainz misses some releases, mostly singles from smaller artists: <b>Check Spotify</b> asks Spotify about the artists you follow, about one request each, up to ${radar.spotifyMax} a day (${radar.spotifyLeft} left right now).</p>`;
  const upcoming = radar.upcoming.filter((u) => kindShown(u.kind) || (radarKind === 'singles' && u.kind === 'single'));
  const releases = radar.releases.filter((r) => kindShown(r.kind) || (radarKind === 'all' && r.kind === 'feature'));
  // Out now, by week: this week, last week, 2 weeks ago…
  const weeks = new Map();
  for (const r of releases) {
    const w = Math.max(0, Math.floor(-daysFromToday(r.date) / 7));
    if (!weeks.has(w)) weeks.set(w, []);
    weeks.get(w).push(r);
  }
  const weekName = (w) => (w === 0 ? 'This week' : w === 1 ? 'Last week' : `${w} weeks ago`);
  const section = (title, html, note = '') =>
    `<section class="cards"><h3>${esc(title)}</h3>${note}<div class="card-grid">${html}</div></section>`;
  let out = notes + progress + how;
  if (upcoming.length) {
    out += section('Coming soon', upcoming.map(upcomingTile).join(''),
      '<p class="tag-note">Upcoming releases MusicBrainz knows about. Not every album is listed ahead of time; everything shows up below once it’s out.</p>');
  }
  out += [...weeks.keys()].sort((a, b) => a - b).map((w) => section(weekName(w), weeks.get(w).map(radarTile).join(''))).join('');
  if (!upcoming.length && !releases.length) {
    out += ck
      ? `<div class="empty">${I.radar}<h3>Looking for new releases…</h3><p>Releases show up as they're found.</p></div>`
      : `<div class="empty">${I.radar}<h3>Nothing new in the last ${Math.round((radar.windowDays || 56) / 7)} weeks</h3><p>Follow artists on Spotify or SoundCloud (open an artist and press <b>Follow</b>) and their new releases show up here.</p></div>`;
  }
  if (upcoming.length || releases.some((r) => r.source === 'listenbrainz')) out += `<p class="tag-credit">Releases marked <span class="badge src listenbrainz"></span> and upcoming ones from <a data-href="https://listenbrainz.org/explore/fresh-releases/">ListenBrainz</a> (MusicBrainz data).</p>`;
  return out;
}

function setRadarKind(k) {
  radarKind = k;
  document.querySelectorAll('[data-action="radar-kind"]').forEach((b) => b.classList.toggle('on', b.dataset.kind === k));
  if (state.view.type === 'radar') $('#view-extra').innerHTML = radarGrid();
}

const toggleRadarFeatures = guard(async () => {
  const on = !state.settings.radarFeatures;
  await saveSettings({ radarFeatures: on });
  state.settings.radarFeatures = on;
  $('[data-action="radar-features"]')?.classList.toggle('on', on);
  await redrawRadar();
  if (on) toast('Looking for features too. This takes a few minutes in the background.', { ms: 3500 });
});

const checkRadarSpotify = guard(async () => {
  const left = radar?.spotifyLeft ?? 1;
  if (radar?.artistsWaitMin) return toast(`Spotify asked Tempo to wait about ${hoursOrMin(radar.artistsWaitMin)} before asking about artists again.`, { ms: 4000 });
  if (left < 3) return toast(`Release Radar can't ask Spotify again yet: it has used its ${radar.spotifyMax} requests for the day, or Tempo has already opened 60 artist and album pages today (Spotify allows only about 110, so the rest are kept for you).`, { ms: 5000 });
  await api.radar.checkSpotify();
  toast(`Asking Spotify about the artists you follow (up to ${left} requests)…`, { ms: 3000 });
  await redrawRadar();
});

/** A release ListenBrainz listed: find it on Spotify (one search) or SoundCloud and open it. */
const findRadarRelease = guard(async (r) => {
  const main = splitArtists(r.artist)[0] || r.artist || '';
  const want = norm(r.title);
  if (state.sp.connected) {
    const res = await api.spotify.search(`album:"${r.title.replace(/"/g, '')}" artist:"${main.replace(/"/g, '')}"`).catch(() => ({ tracks: [] }));
    const hit = res.tracks.find((x) => x.albumId && norm(x.album) === want) || res.tracks.find((x) => x.albumId && norm(x.title) === want);
    if (hit) return go({ type: 'sp-album', id: hit.albumId, name: hit.album, artwork: hit.artwork || r.artwork });
  }
  if (scAvailable()) {
    const res = await api.soundcloud.search(`${main} ${r.title}`).catch(() => ({ tracks: [] }));
    const hit = res.tracks.find((x) => norm(x.title).includes(want) && isPlayable(x));
    if (hit) return playFrom([hit], 0);
  }
  toast(`Couldn't find “${r.title}” on Spotify or SoundCloud yet. Opening it on MusicBrainz.`, { ms: 3500 });
  api.openUrl(r.link);
});

// ---------------------------------------------------------------- artist page: more releases
let artistPage = null; // { id, data, def } of the Spotify artist page on screen
const moreArtistReleases = guard(async (btn) => {
  const p = artistPage;
  const group = btn.dataset.group;
  if (!p || state.view.type !== 'sp-artist' || state.view.id !== p.id || p.data.more?.[group] == null) return;
  btn.disabled = true;
  btn.textContent = 'Loading…';
  try {
    const r = await api.spotify.artistReleases(p.id, group, p.data.more[group]);
    for (const a of r.albums) if (!p.data.albums.some((x) => x.id === a.id)) p.data.albums.push({ ...a, type: group === 'compilation' ? 'compilation' : a.type });
    p.data.more[group] = r.next;
  } finally {
    if (state.view.type === 'sp-artist' && state.view.id === p.id) {
      const scroll = $('#content').scrollTop;
      $('#view-extra').innerHTML = p.def.extra();
      $('#content').scrollTop = scroll;
    }
  }
});

const refreshRadar = guard(async () => {
  await api.radar.refresh();
  toast('Checking everyone again in the background', { ms: 2500 });
  await redrawRadar();
});

async function redrawRadar() {
  if (state.view.type !== 'radar') return;
  const scroll = $('#content').scrollTop;
  radar = await api.radar.get();
  if (state.view.type !== 'radar') return;
  $('#view-extra').innerHTML = radarGrid();
  $('#content').scrollTop = scroll;
}

async function refreshRadarCount() {
  const r = await api.radar.get().catch(() => null);
  if (!r || state.view.type === 'radar') return;
  if (r.unseen !== state.radarUnseen) {
    state.radarUnseen = r.unseen;
    renderNav();
  }
}

// The background check found something (or moved on): update the page or the sidebar count.
let radarTimer = 0;
listen('radar://update', () => {
  clearTimeout(radarTimer);
  radarTimer = setTimeout(() => (state.view.type === 'radar' ? redrawRadar() : refreshRadarCount()), 1500);
});

$('#view-extra').addEventListener('click', (e) => {
  const find = e.target.closest('[data-radar-find]');
  if (find && radar) {
    const r = radar.releases.find((x) => x.id === find.dataset.radarFind);
    if (r) findRadarRelease(r);
    return;
  }
  const el = e.target.closest('[data-radar-play]');
  if (!el || !radar) return;
  const r = radar.releases.find((x) => x.id === el.dataset.radarPlay);
  if (r?.tracks.length) playFrom(r.tracks, 0);
});

function cardGrid(title, items, type, { round = false, view: toView = null } = {}) {
  if (!items?.length) return '';
  return `<section class="cards"><h3>${esc(title)}</h3><div class="card-grid">${items
    .map((a) => {
      const view = toView ? toView(a) : { type, id: a.id, name: a.name, artwork: a.artwork, kind: a.type, artist: a.artist };
      return `<button class="tile" data-open='${esc(JSON.stringify(view))}'>
        <div class="tile-art${round ? ' round' : ''}" style="background-image:${cssUrl(a.artwork)}">${a.artwork ? '' : round ? I.users : I.disc}</div>
        <div class="tile-title">${esc(a.name)}</div>
        <div class="tile-sub">${esc(a.sub ?? [a.year, a.count ? `${a.count} songs` : ''].filter(Boolean).join(' · '))}</div></button>`;
    })
    .join('')}</div></section>`;
}

/** Handles clicks on artist/album links and tiles anywhere. Returns true if it opened something. */
function openLink(e) {
  const el = e.target.closest('[data-artist-sp],[data-artist-sc],[data-artist-local],[data-album-sp],[data-album-local],[data-open],[data-tab],[data-genre],[data-tag-artist]');
  if (!el) return false;
  e.preventDefault();
  e.stopPropagation();
  const d = el.dataset;
  if (d.tab) return go({ ...state.view, tab: d.tab }, { back: true }), true;
  if (d.open) return go(JSON.parse(d.open)), true;
  if (d.genre) return go({ type: 'tag', name: d.genre }), true;
  if (d.tagArtist) return openTagArtist(d.tagArtist, d.name), true;
  if (d.artistSc !== undefined) return go({ type: 'sc-artist', id: d.artistSc, name: d.name }), true;
  if (d.artistLocal !== undefined) return go({ type: 'local-artist', name: d.artistLocal }), true;
  if (d.albumLocal !== undefined) return go({ type: 'local-album', name: d.albumLocal, artist: d.artist }), true;
  if (d.albumSp !== undefined) return go({ type: 'sp-album', id: d.albumSp, name: d.name, artwork: d.art }), true;
  if (d.artistSp !== undefined) {
    if (d.artistSp) return go({ type: 'sp-artist', id: d.artistSp, name: d.name }), true;
    findSpotifyArtist(d.name); // older mix entries don't carry the artist's id
    return true;
  }
  return false;
}

const findSpotifyArtist = guard(async (name) => {
  const r = await api.spotify.search(`artist:"${name}"`);
  const hit = r.tracks.flatMap((t) => t.artists || []).find((a) => a.name.toLowerCase() === String(name).toLowerCase());
  if (!hit) return toast(`Couldn't find ${name} on Spotify`, { error: true });
  go({ type: 'sp-artist', id: hit.id, name: hit.name });
});

$('#view-extra').addEventListener('click', openLink);
$('#view-header').addEventListener('click', openLink, true);
$('#np-artist').addEventListener('click', openLink);
$('#np-art').addEventListener('click', () => openAlbumOf(player.current));
$('#btn-back').onclick = () => goBack();
function goBack() {
  const prev = history.pop();
  if (!prev) return;
  go(prev.view, { back: true });
  requestAnimationFrame(() => ($('#content').scrollTop = prev.scroll || 0));
}
document.addEventListener('keydown', (e) => {
  if (e.target.matches?.('input, textarea')) return; // Option+← jumps by word on macOS
  if ((e.altKey && e.key === 'ArrowLeft') || (e.metaKey && e.key === '[')) {
    e.preventDefault();
    goBack();
  }
});
document.addEventListener('mouseup', (e) => {
  if (e.button === 3) {
    e.preventDefault();
    goBack();
  }
});

// ---------------------------------------------------------------- menus & dialogs
const menuEl = $('#menu');
let menuDone = null;
function openMenu(anchor, items) {
  closeMenu(null);
  menuEl.innerHTML = items
    .map((it, i) => (it.sep ? '<div class="pop-sep"></div>' : it.head ? `<div class="pop-title">${esc(it.head)}</div>` : `<button class="pop-item${it.accent ? ' accent' : ''}" data-mi="${i}">${esc(it.label)}${it.sub ? `<small>${esc(it.sub)}</small>` : ''}</button>`))
    .join('');
  menuEl.hidden = false;
  const r = anchor.getBoundingClientRect();
  const w = menuEl.offsetWidth, h = menuEl.offsetHeight;
  menuEl.style.left = `${Math.max(8, Math.min(r.right - w, innerWidth - w - 8))}px`;
  menuEl.style.top = `${r.bottom + 6 + h > innerHeight - 8 ? Math.max(8, r.top - h - 6) : r.bottom + 6}px`;
  return new Promise((resolve) => {
    menuDone = (v) => resolve(v);
    menuEl.onclick = (e) => {
      e.stopPropagation();
      const b = e.target.closest('[data-mi]');
      if (b) closeMenu(items[+b.dataset.mi].value);
    };
  });
}
function closeMenu(v) {
  if (menuEl.hidden) return;
  menuEl.hidden = true;
  const d = menuDone;
  menuDone = null;
  d?.(v);
}
document.addEventListener('mousedown', (e) => {
  if (!menuEl.hidden && !e.target.closest('#menu')) closeMenu(null);
});

function modal(html, setup) {
  const back = $('#modal'), card = $('#modal-card');
  card.className = 'modal';
  card.onclick = null;
  card.innerHTML = html;
  back.hidden = false;
  return new Promise((resolve) => {
    const done = (v) => {
      back.hidden = true;
      card.innerHTML = '';
      document.removeEventListener('keydown', onKey, true);
      resolve(v);
    };
    const onKey = (e) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        done(null);
      }
    };
    document.addEventListener('keydown', onKey, true);
    // (A handler that returns false cancels the click, so don't return the comparison.)
    back.onmousedown = (e) => {
      if (e.target === back) done(null);
    };
    card.querySelector('[data-cancel]')?.addEventListener('click', () => done(null));
    setup(card, done);
  });
}
function askText(title, { value = '', placeholder = '', ok = 'Save', note = '' } = {}) {
  return modal(
    `<h3>${esc(title)}</h3>${note ? `<p>${note}</p>` : ''}<input type="text" class="modal-input" value="${esc(value)}" placeholder="${esc(placeholder)}" />
     <div class="modal-actions"><button class="btn" data-cancel>Cancel</button><button class="btn primary" data-ok>${esc(ok)}</button></div>`,
    (card, done) => {
      const input = card.querySelector('input');
      const submit = () => input.value.trim() && done(input.value.trim());
      card.querySelector('[data-ok]').onclick = submit;
      // (Returning false from an on-handler cancels the key, so no `&&` shorthand here.)
      input.onkeydown = (e) => {
        if (e.key === 'Enter') submit();
      };
      setTimeout(() => (input.focus(), input.select()), 0);
    }
  );
}
function confirmDialog(title, text, { ok = 'OK', danger = false } = {}) {
  return modal(
    `<h3>${esc(title)}</h3><p>${text}</p>
     <div class="modal-actions"><button class="btn" data-cancel>Cancel</button><button class="btn ${danger ? 'danger' : 'primary'}" data-ok>${esc(ok)}</button></div>`,
    (card, done) => {
      card.querySelector('[data-ok]').onclick = () => done(true);
      setTimeout(() => card.querySelector('[data-ok]').focus(), 0);
    }
  ).then(Boolean);
}

// ---------------------------------------------------------------- mixes
async function refreshMixes() {
  state.mixes = await api.mixes.list();
  renderNav();
}
listen('mixes://changed', () => refreshMixes().catch(() => {}));

// ---------------------------------------------------------------- listening history
// A song counts once it has played for 30 seconds (or half of it, for very short songs), the way
// Spotify counts a play. Each play is counted once, however much it's paused or seeked.
const HISTORY_SECS = 30;
// A play is identified by the player's load token plus the track (a Spotify playlist playing as a
// whole changes track without a new load).
let historyPlay = { key: '', logged: true };
const playKey = () => `${player._token}|${player.current?.id || ''}`;
player.addEventListener('track', () => {
  if (playKey() !== historyPlay.key) historyPlay = { key: playKey(), logged: false };
});
player.addEventListener('time', (e) => {
  if (historyPlay.logged || !player.playing || player.loading) return;
  if (historyPlay.key !== playKey()) {
    historyPlay = { key: playKey(), logged: false }; // track changed without a 'track' event
    return;
  }
  const t = player.current;
  const dur = e.detail.dur || (t?.durationMs || 0) / 1000;
  if (!t || e.detail.pos < Math.min(HISTORY_SECS, dur > 0 ? dur / 2 : HISTORY_SECS)) return;
  historyPlay.logged = true;
  api.history.add(t).catch(() => {});
});

async function loadHistory() {
  const list = await api.history.list();
  return list.map((e) => ({ ...restoreMixTrack(e.track), _playedAt: e.playedAt }));
}

// ---------------------------------------------------------------- history panel
// Opens beside the queue, from the clock button in the player bar.
const historyPanel = $('#history-panel');
let historyList = [];
const HISTORY_SHOW = 200;

function closeHistoryPanel() {
  historyPanel.hidden = true;
  $('#btn-history').classList.remove('on');
}

async function renderHistoryPanel() {
  if (historyPanel.hidden) return;
  historyList = await loadHistory().catch(() => historyList);
  if (historyPanel.hidden) return;
  const shown = historyList.slice(0, HISTORY_SHOW);
  $('#history-clear').hidden = !historyList.length;
  $('#history-list').innerHTML = historyList.length
    ? `<div class="q-label">Recently played<span class="q-hint">Double-click to play</span></div>` +
      shown.map((t, i) => `<div class="q-item${t.id === player.current?.id ? ' current' : ''}" data-h="${i}">
        <div class="r-art${artAttrs(t)}" data-ha="${i}" style="background-image:${cssUrl(t.artwork)}"></div>
        <div class="q-text"><div class="q-title">${esc(t.title)}</div><div class="q-artist">${artistLinks(t)}</div></div>
        <span class="q-when">${esc(timeAgo(t._playedAt))}</span>
        ${canLike(t) ? `<button class="icon-btn r-like${isLiked(t) ? ' liked' : ''}" data-hlike="${i}" title="${isLiked(t) ? 'Remove from' : 'Save to'} ${likeWhere(t)}" aria-pressed="${isLiked(t)}">${I.heart}</button>` : ''}
        <button class="icon-btn" data-hmix="${i}" title="Add to a mix or playlist">${I.mixAdd}</button>
        <button class="icon-btn" data-hq="${i}" title="${group.role === 'guest' ? 'Suggest to the host' : 'Add to queue'}">${I.queue}</button>
        <button class="icon-btn" data-hrm="${i}" title="Remove from history">${I.trash}</button>
      </div>`).join('') +
      (historyList.length > HISTORY_SHOW ? `<p class="g-note" style="text-align:center">Showing the latest ${HISTORY_SHOW} of ${historyList.length}.</p>` : '')
    : `<div class="empty" style="padding:30px 10px">${I.clock}<p>Songs you listen to for 30 seconds or more show up here, from Spotify, SoundCloud and your own files.</p></div>`;
}

$('#btn-history').onclick = () => {
  const show = historyPanel.hidden;
  $('#queue-panel').hidden = true;
  $('#btn-queue').classList.remove('on');
  $('#group-panel').hidden = true;
  $('#btn-group').classList.remove('on');
  historyPanel.hidden = !show;
  $('#btn-history').classList.toggle('on', show);
  renderHistoryPanel();
};
$('#history-list').addEventListener('dblclick', (e) => {
  const it = e.target.closest('[data-h]');
  if (it && !e.target.closest('button')) playFrom(historyList, +it.dataset.h);
});
$('#history-list').addEventListener('click', guard(async (e) => {
  if (openLink(e)) return;
  const art = e.target.closest('.art-link[data-ha]');
  if (art) return openAlbumOf(historyList[+art.dataset.ha]);
  const hl = e.target.closest('[data-hlike]');
  if (hl) return toggleLike(historyList[+hl.dataset.hlike]);
  const hm = e.target.closest('[data-hmix]');
  if (hm) {
    const t = historyList[+hm.dataset.hmix];
    const target = await pickTarget(hm, [t._copyOf || t]);
    return target && addToTarget(target, [t._copyOf || t]);
  }
  const q = e.target.closest('[data-hq]');
  if (q) {
    const t = historyList[+q.dataset.hq];
    if (group.role === 'guest') return suggestToHost(t);
    player.addToQueue(t);
    return toast(`Added “${t.title}” to the queue`, { ms: 2000 });
  }
  const rm = e.target.closest('[data-hrm]');
  if (rm) {
    const t = historyList[+rm.dataset.hrm];
    await api.history.remove(t._playedAt);
    renderHistoryPanel();
  }
}));
$('#history-clear').onclick = () => clearHistory();
player.addEventListener('track', () => historyPanel.hidden || renderHistoryPanel());

listen('history://changed', async () => {
  renderHistoryPanel();
  if (state.view.type !== 'history' || state.filter) return;
  const token = state.viewToken;
  const tracks = await loadHistory().catch(() => null);
  if (!tracks || token !== state.viewToken) return;
  state.tracks = tracks;
  drawTracks(VIEWS.history().empty);
});

const clearHistory = guard(async () => {
  if (!(await confirmDialog('Clear your listening history?', 'Every song in History is removed. Your libraries and mixes stay as they are.', { ok: 'Clear', danger: true }))) return;
  await api.history.clear();
  renderHistoryPanel();
  if (state.view.type !== 'history') return;
  state.tracks = [];
  drawTracks(VIEWS.history().empty);
});

function timeAgo(ms) {
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return 'Just now';
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  const d = new Date(ms);
  const days = Math.floor(s / 86400);
  if (days === 1) return `Yesterday, ${d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}`;
  if (days < 7) return d.toLocaleDateString([], { weekday: 'long' });
  return d.toLocaleDateString([], { month: 'short', day: 'numeric', year: d.getFullYear() === new Date().getFullYear() ? undefined : 'numeric' });
}

// ---------------------------------------------------------------- like the playing song
// Spotify songs go to Liked Songs, SoundCloud songs to your SoundCloud likes.
const likeBtn = $('#np-like');

function renderLike() {
  const t = player.current;
  const id = likeKey(t);
  likeBtn.hidden = !id;
  if (!id) return;
  const on = likeState.get(`${t.source}:${id}`) === true;
  likeBtn.classList.toggle('liked', on);
  likeBtn.title = on ? `Remove from ${likeWhere(t)}` : `Save to ${likeWhere(t)}`;
  likeBtn.setAttribute('aria-pressed', on ? 'true' : 'false');
}

async function refreshLike() {
  const t = player.current;
  const id = likeKey(t);
  renderLike();
  if (!id || likeState.has(`${t.source}:${id}`)) return;
  if (t.source === 'spotify' && !state.sp.connected) return;
  if (t.source === 'spotify') {
    // One request for this song and the next Spotify songs in the queue whose state isn't known,
    // rather than one per song as each starts (each counts against Spotify's daily allowance).
    const ahead = [t, ...player.queue.slice(player.index + 1)]
      .filter((x) => x?.source === 'spotify' && x.id && !likeState.has(`spotify:${x.id}`));
    const ids = [...new Set(ahead.map((x) => x.id))].slice(0, 40);
    const v = await api.spotify.likedMany(ids).catch(() => null);
    if (Array.isArray(v)) ids.forEach((x, i) => typeof v[i] === 'boolean' && likeState.set(`spotify:${x}`, v[i]));
    return paintLikes(t);
  }
  const v = await api.likes.status(t.source, id).catch(() => null);
  if (typeof v === 'boolean') likeState.set(`${t.source}:${id}`, v);
  paintLikes(t);
}

likeBtn.addEventListener('click', guard(async () => {
  const t = player.current;
  if (!likeKey(t) || likeBtn.disabled) return;
  likeBtn.disabled = true;
  try {
    await toggleLike(t);
  } finally {
    likeBtn.disabled = false;
  }
}));
player.addEventListener('track', () => refreshLike());

// ---------------------------------------------------------------- add the playing song to a mix
const npMixBtn = $('#np-mix');
npMixBtn.addEventListener('click', guard(async () => {
  const t = player.current?._copyOf || player.current; // the song you chose, not its stand-in
  if (!t) return;
  const target = await pickTarget(npMixBtn, [t]);
  if (target) await addToTarget(target, [t]);
}));
player.addEventListener('track', () => (npMixBtn.hidden = !player.current));

/** Mix tracks are snapshots; local ones are refreshed from the library (paths may have moved). */
function restoreMixTrack(t) {
  if (t.source !== 'local') return t;
  const cur = state.local.find((l) => l.id === t.id);
  if (cur && t.addedAt) return { ...cur, addedAt: t.addedAt }; // keeps when it joined the mix
  return cur || { ...t, playable: false, unplayableReason: 'This file is no longer in your library.' };
}

async function newMix() {
  const name = await askText('New mix', { placeholder: 'Late night', ok: 'Create', note: 'A mix can hold songs from Spotify, SoundCloud and your own files together.' });
  if (!name) return null;
  const m = await api.mixes.create(name).catch((e) => toast(e.message, { error: true }));
  if (!m) return null;
  await refreshMixes();
  return m;
}

/** The id a service knows a song by, for adding it to one of that service's playlists. */
const serviceId = (t, source) => (t?.source === source ? likeKey(t) : null);
/** Spotify playlists you own or collaborate on, and your own SoundCloud playlists (not albums). */
const editablePlaylists = (source) =>
  source === 'spotify'
    ? (state.sp.connected ? state.sp.playlists || [] : []).filter((p) => p.readable !== false)
    : (state.sc.connected ? state.sc.playlists || [] : []).filter((p) => p.mine);

/**
 * Where to add songs: a mix, or one of your Spotify or SoundCloud playlists. Playlists are offered
 * when some of the songs come from that service (a playlist can only hold its own service's songs).
 */
async function pickTarget(anchor, tracks) {
  const items = state.mixes.map((m) => ({ label: m.name, sub: `${m.count}`, value: { kind: 'mix', id: m.id, name: m.name } }));
  if (items.length) items.push({ sep: true });
  items.push({ label: 'New mix…', value: { kind: 'new' }, accent: true });
  const services = [['spotify', 'Spotify playlists'], ['soundcloud', 'SoundCloud playlists']];
  for (const [source, head] of services) {
    if (!tracks.some((t) => serviceId(t, source))) continue;
    const lists = editablePlaylists(source);
    if (!lists.length) continue;
    items.push({ sep: true }, { head });
    for (const p of lists) items.push({ label: p.name, sub: p.count != null ? `${p.count}` : '', value: { kind: source, id: p.id, name: p.name } });
  }
  const v = await openMenu(anchor, items);
  if (v?.kind === 'new') {
    const m = await newMix();
    return m ? { kind: 'mix', id: m.id, name: m.name } : null;
  }
  return v || null;
}

/** Adds songs to what pickTarget chose, and says how it went. */
async function addToTarget(target, tracks) {
  const one = tracks.length === 1 ? tracks[0] : null;
  const songs = (n) => `${n} song${n === 1 ? '' : 's'}`;
  if (target.kind === 'mix') {
    const playable = one ? tracks : tracks.filter(canStart);
    const n = await api.mixes.add(target.id, playable);
    await refreshMixes().catch(() => {});
    if (one) return toast(n ? `Added “${one.title}” to ${target.name}` : `Already in ${target.name}`, { ms: 2000 });
    return toast(`Added ${songs(n)} to ${target.name}${n < tracks.length ? ` (${tracks.length - n} already there or unplayable)` : ''}`);
  }
  const ids = tracks.map((t) => serviceId(t, target.kind)).filter(Boolean);
  const other = tracks.length - ids.length;
  const where = target.kind === 'spotify' ? 'Spotify' : 'SoundCloud';
  if (!ids.length) return toast(`Only ${where} songs can go in a ${where} playlist.`, { error: true });
  try {
    const n = await api.playlists.add(target.kind, target.id, ids);
    const p = editablePlaylists(target.kind).find((x) => x.id === target.id);
    if (p && p.count != null) p.count += n;
    const skipped = [other ? `${other} not on ${where}` : '', ids.length - n ? `${ids.length - n} already there` : ''].filter(Boolean).join(', ');
    if (one) toast(n ? `Added “${one.title}” to ${target.name}` : `Already in ${target.name}`, { ms: 2000 });
    else toast(`Added ${songs(n)} to ${target.name}${skipped ? ` (${skipped})` : ''}`);
    // Looking at that playlist? Show the new songs.
    const v = state.view;
    if (n && v && ((v.type === 'sp-pl' && target.kind === 'spotify') || (v.type === 'sc-pl' && target.kind === 'soundcloud')) && v.id === target.id) go(v, { back: true });
  } catch (e) {
    toast(String(e?.message || e), { error: true });
  }
}

const addViewToMix = guard(async (btn) => {
  const target = await pickTarget(btn, visibleTracks());
  if (!target) return;
  const tracks = await collectView();
  await addToTarget(target, tracks.filter((t) => t.source !== 'musicbrainz'));
});

/** Every song in this view: the rest of a paged list (Spotify/SoundCloud) is fetched first, unless filtering. */
async function collectView({ max = 5000, evenFiltered = false } = {}) {
  const tracks = visibleTracks().slice();
  if ((state.filter && !evenFiltered) || state.next == null || !state.loader) return tracks;
  const loader = state.loader, viewToken = state.viewToken;
  const all = state.tracks.slice();
  const p = progressToast('Collecting songs…');
  let next = state.next;
  try {
    while (next != null && all.length < max) {
      const page = await loader(next);
      all.push(...page.tracks);
      next = page.next;
      p.set(0.5, `Collecting songs… ${all.length}`);
    }
  } finally {
    p.done('Done', 600);
  }
  if (viewToken === state.viewToken) {
    state.tracks = all;
    state.next = next;
    drawTracks();
  }
  return visibleTracks().slice();
}

const renameMix = guard(async () => {
  const v = state.view;
  const m = state.mixes.find((x) => x.id === v.id);
  const name = await askText('Rename mix', { value: m?.name || v.name });
  if (!name) return;
  await api.mixes.rename(v.id, name);
  await refreshMixes();
  state.view = { ...v, name };
  $('#view-header').innerHTML = header(VIEWS.mix(state.view));
});

const deleteMix = guard(async () => {
  const v = state.view;
  if (!(await confirmDialog('Delete this mix?', `“${esc(v.name)}” will be removed. The songs stay where they are.`, { ok: 'Delete', danger: true }))) return;
  await api.mixes.remove(v.id);
  await refreshMixes();
  go({ type: 'local' });
});

// ---------------------------------------------------------------- matching songs across services
// What each service offered for a song (best first), what this listener turned down, and lookups
// in progress, so the same song is never searched twice in a row and a wrong match has a runner-up.
const matches = new Map(); // `${song id}|${service}` -> { at, list }
const rejected = new Map(); // song id -> Set of candidate ids
const lookups = new Map(); // `${song id}|${service}` -> Promise<list>
const MATCH_TTL = 60 * 60e3, MISS_TTL = 5 * 60e3;

// What Spotify has for an ISRC (a recording's code), kept for weeks across restarts: the answer
// rarely changes, and SoundCloud label releases come up again and again (each look is a request
// against Spotify's small daily allowance). id -> { at, track (or null: Spotify doesn't have it) }
const ISRC_KEY = 'tempo.spotifyIsrc', ISRC_TTL = 21 * 24 * 3600e3, ISRC_MISS_TTL = 7 * 24 * 3600e3;
let isrcCache = null;
function isrcStore() {
  if (!isrcCache) {
    isrcCache = new Map();
    try {
      for (const [k, v] of JSON.parse(localStorage.getItem(ISRC_KEY) || '[]')) isrcCache.set(k, v);
    } catch {}
  }
  return isrcCache;
}
let isrcSaveTimer = 0;
function isrcRemember(isrc, track) {
  const m = isrcStore();
  m.delete(isrc);
  m.set(isrc, { at: Date.now(), track: track || null });
  while (m.size > 3000) m.delete(m.keys().next().value);
  clearTimeout(isrcSaveTimer);
  isrcSaveTimer = setTimeout(() => {
    try {
      localStorage.setItem(ISRC_KEY, JSON.stringify([...m]));
    } catch {}
  }, 2000);
}
/** Spotify's song for an ISRC: a track, null (it doesn't have it), or undefined (not known yet). */
function isrcKnown(isrc) {
  const hit = isrcStore().get(isrc);
  if (!hit || Date.now() - hit.at > (hit.track ? ISRC_TTL : ISRC_MISS_TTL)) return undefined;
  return hit.track;
}

/**
 * `isrcOnly`: only an exact ISRC match will do (Prefer Spotify's copy), so there's no point in a
 * second search by name when the ISRC finds nothing.
 */
function candidatesOn(source, want, { isrcOnly = false } = {}) {
  const key = `${want.id}|${source}${isrcOnly ? '|isrc' : ''}`;
  const hit = matches.get(key);
  if (hit && Date.now() - hit.at < (hit.list.length ? MATCH_TTL : MISS_TTL)) return Promise.resolve(hit.list);
  if (lookups.has(key)) return lookups.get(key);
  const job = (async () => {
    const search = source === 'spotify' ? api.spotify.search : api.soundcloud.search;
    const found = new Map();
    const add = (res) => res?.tracks?.forEach((c) => isPlayable(c) && c.access !== 'preview' && found.set(c.id, c));
    const best = () => rank(want, [...found.values()]);
    // A recording's ISRC finds it on Spotify exactly, in one request (and is remembered for weeks).
    if (source === 'spotify' && want.isrc) {
      const known = isrcKnown(want.isrc);
      if (known) found.set(known.id, known);
      else if (known === undefined) {
        const res = await search(`isrc:${want.isrc}`).catch(() => null);
        if (res) {
          const exact = res.tracks?.find((c) => c.isrc === want.isrc && isPlayable(c) && c.access !== 'preview');
          isrcRemember(want.isrc, exact || null);
        }
        add(res);
      }
    }
    let list = best();
    if (isrcOnly) {
      matches.set(key, { at: Date.now(), list: list.slice(0, 8) });
      return list;
    }
    if (!list.length) {
      add(await search(queryFor(want))); // a failure here (rate limit, offline) isn't remembered as "not found"
      list = best();
    }
    // SoundCloud's search leans on uploader names, which often aren't the artist's: try the title alone.
    if (!list.length && source === 'soundcloud') {
      add(await search(describe(want).title).catch(() => null));
      list = best();
    }
    matches.set(key, { at: Date.now(), list: list.slice(0, 8) });
    if (matches.size > 500) matches.delete(matches.keys().next().value);
    return list;
  })().finally(() => lookups.delete(key));
  lookups.set(key, job);
  return job;
}

const canPlayOn = (source) => (source === 'spotify' ? state.sp.connected : source === 'soundcloud' ? scAvailable() : true);
const playsDirectly = (t, skip) =>
  !skip.has(t.id) &&
  ((t.source === 'spotify' && !!t.uri && canPlayOn('spotify')) ||
    (t.source === 'soundcloud' && !!t.urn && t.access !== 'blocked' && canPlayOn('soundcloud')));

/**
 * Turns a track someone else shared into one this computer can play, or null: the track itself if
 * your accounts can play it, else your own copy, else the same song on your Spotify or SoundCloud.
 * `avoid`: services that just failed to play it. `reject`: a match that turned out wrong.
 */
async function resolveForMe(t, { avoid = [], reject = null } = {}) {
  if (!t) return null;
  const skip = rejected.get(t.id) || new Set();
  if (reject) rejected.set(t.id, skip.add(reject.id));
  const no = new Set(avoid);
  if (!no.has(t.source) && playsDirectly(t, skip)) return t;
  if (!no.has('local') && state.local.length) {
    const own = rank(t, state.local.filter((l) => l.playable !== false), skip)[0];
    if (own) return own;
  }
  for (const source of ['spotify', 'soundcloud']) {
    if (no.has(source) || !canPlayOn(source)) continue;
    const list = await candidatesOn(source, t).catch((e) => (console.warn('match', source, e), []));
    const pick = list.find((c) => !skip.has(c.id));
    if (pick) return pick;
  }
  return null;
}

/**
 * What this listener already knows about playing `t`, without looking anything up: 'direct',
 * the matched track, null (searched, not found), or undefined (not looked up yet).
 */
function knownMatch(t) {
  const skip = rejected.get(t.id) || new Set();
  if (playsDirectly(t, skip)) return 'direct';
  let searched = 0, usable = 0;
  for (const source of ['spotify', 'soundcloud']) {
    if (!canPlayOn(source)) continue;
    usable++;
    const hit = matches.get(`${t.id}|${source}`);
    if (!hit) continue;
    searched++;
    const pick = hit.list.find((c) => !skip.has(c.id));
    if (pick) return pick;
  }
  return usable && searched === usable ? null : undefined;
}

// ---------------------------------------------------------------- same song, your other service
// For your own playback, switching happens only for the exact same recording (sameRecording):
// a near-miss is worse than a skipped song.
const ownService = (src) => (src === 'spotify' ? state.sp.connected : src === 'soundcloud' ? state.sc.connected || !!state.sc.invite : false);

async function sameElsewhere(t) {
  for (const source of ['spotify', 'soundcloud']) {
    if (source === t.source || !ownService(source)) continue;
    const list = await candidatesOn(source, t).catch(() => []);
    const pick = list.find((c) => sameRecording(t, c));
    if (pick) return pick;
  }
  return null;
}

player.findCopy = (t) => (state.settings.sameSongFallback === false ? Promise.resolve(null) : sameElsewhere(t));
player.betterCopy = async (t) => {
  const s = state.settings;
  // SoundCloud won't stream it here (DRM-protected label release, or blocked): Spotify's copy of the
  // same recording, or a clear reason it won't play.
  if (viaSpotify(t)) {
    const list = await candidatesOn('spotify', t).catch(() => []);
    const c = list.find((x) => sameRecording(t, x));
    if (c) return { ...c, _why: 'stand-in' };
    const e = new Error(`“${t.title}” only plays on soundcloud.com, and Spotify doesn't have the exact same recording.`);
    e.fatal = true;
    throw e;
  }
  // Only SoundCloud uploads that carry an ISRC (label releases): then Spotify's copy is provably
  // the same recording, and it's one quick lookup. The artist's own lossless file still wins.
  if (!s.preferSpotifyCopy || t.source !== 'soundcloud' || !t.isrc || !state.sp.connected) return null;
  if (t.originalLossless && s.preferSoundcloudOriginals) return null;
  const list = await candidatesOn('spotify', t, { isrcOnly: true });
  return list.find((c) => c.isrc && c.isrc === t.isrc) || null;
};

const fromName = (t) => (t.source === 'local' ? 'your library' : srcName[t.source]);
let toldQuality = false, toldStandIn = false;
player.addEventListener('switched', (e) => {
  const { from, to, why } = e.detail;
  if (why === 'fallback') toast(`Couldn't play “${from.title}” from ${fromName(from)}. Playing the same recording from ${fromName(to)}.`, { ms: 5000 });
  else if (why === 'stand-in' && !toldStandIn) {
    toldStandIn = true;
    toast(`“${from.title}” is DRM-protected on SoundCloud, so it's playing Spotify's copy of the same recording.`, { ms: 4500 });
  } else if (why === 'back') toast(`Spotify couldn't play it, so back to ${fromName(to)}.`, { ms: 3000 });
  else if (why === 'quality' && !toldQuality) {
    toldQuality = true;
    toast(`Playing “${to.title}” from Spotify: the same recording, in higher quality.`, { ms: 3500 });
  }
});

/** Listeners: look up the next few songs ahead of time, so they start right away and the queue can say where they'll play from. */
let prefetching = false;
async function prefetchUpcoming() {
  if (prefetching || group.role !== 'guest') return;
  prefetching = true;
  try {
    for (const t of (group.latest?.upcoming || []).slice(0, 3)) {
      if (group.role !== 'guest') break;
      if (knownMatch(t) !== undefined) continue;
      await resolveForMe(t).catch(() => {});
      renderGroup();
      renderQueue();
    }
  } finally {
    prefetching = false;
  }
}
let prefetchTimer = 0;
group.addEventListener('change', () => {
  if (group.role !== 'guest' || prefetchTimer) return;
  prefetchTimer = setTimeout(() => {
    prefetchTimer = 0;
    prefetchUpcoming();
  }, 2000);
});

/** A small label for a session song: where it'll play from for you, or that it won't. */
function matchTag(t) {
  if (group.role !== 'guest') return '';
  const k = knownMatch(t);
  if (k === 'direct' || k === undefined) return '';
  if (k === null) return '<span class="m-tag off">Not on your services</span>';
  return `<span class="m-tag">${k.source === 'local' ? 'Your file' : `${srcName[k.source]} match`}</span>`;
}

// ---------------------------------------------------------------- listen together
const groupPanel = $('#group-panel');
const groupBody = $('#group-body');
let localRelay = null; // { localUrl, lanUrl } once Tempo is hosting the relay itself

function toggleGroupPanel(show = groupPanel.hidden) {
  groupPanel.hidden = !show;
  if (show) {
    $('#queue-panel').hidden = true;
    $('#btn-queue').classList.remove('on');
    closeHistoryPanel();
  }
  $('#btn-group').classList.toggle('on', show);
  renderGroup();
}
$('#btn-group').onclick = () => toggleGroupPanel();
$('#group-close').onclick = () => toggleGroupPanel(false);

const STATUS = {
  connecting: 'Connecting…',
  live: 'In sync',
  reconnecting: 'Reconnecting…',
  'host-away': 'Host is offline, waiting for them',
  error: 'Disconnected'
};
const srcName = { spotify: 'Spotify', soundcloud: 'SoundCloud', local: 'your library' };

function memberList() {
  if (!group.members.length) return '';
  return `<div class="q-label">In this session · ${group.members.length}</div>
    <div class="g-members">${group.members
      .map((m) => `<div class="g-member">${avatarHtml(m.name, m.avatar)}<span>${esc(m.name)}${m.id === group.clientId ? ' <small>(you)</small>' : ''}</span>${m.role === 'host' ? '<span class="badge hq">Host</span>' : ''}</div>`)
      .join('')}</div>`;
}

function renderGroup() {
  document.body.classList.toggle('guest', group.role === 'guest');
  $('#btn-group').classList.toggle('live', group.active);
  if (groupPanel.hidden) return;
  const s = state.settings;

  if (!group.active) {
    const where = s.relayUrl ? 'relay' : 'local';
    groupBody.innerHTML = `
      <div class="g-section">
        <h4>Start a session</h4>
        <p class="g-note">Friends open your link and hear what you play, in sync, on their own accounts. You stay in control; they can add songs to your queue.</p>
        <label class="g-label">Your name</label>
        <input class="g-input" id="g-name" value="${esc(s.groupName)}" placeholder="e.g. Ben" />
        ${avatarPicker()}
        <label class="g-label">Connect through</label>
        <label class="g-radio"><input type="radio" name="g-where" value="relay" ${where === 'relay' ? 'checked' : ''}/> <span>Relay server<small>Works anywhere. Deploy the free one from the README.</small></span></label>
        <input class="g-input" id="g-relay" value="${esc(s.relayUrl)}" placeholder="https://tempo-relay.onrender.com" spellcheck="false" />
        <label class="g-radio"><input type="radio" name="g-where" value="local" ${where === 'local' ? 'checked' : ''}/> <span>This computer<small>For friends on your Wi-Fi, or with port ${43118} forwarded to this PC.</small></span></label>
        <button class="btn primary g-wide" data-g="start">${I.users}Start session</button>
      </div>
      <div class="g-section">
        <h4>Join a session</h4>
        <input class="g-input" id="g-invite" placeholder="Paste an invite link" spellcheck="false" />
        <button class="btn g-wide" data-g="join">Join</button>
      </div>
      ${group.error ? `<p class="g-error">${esc(group.error)}</p>` : ''}`;
    return;
  }

  const status = `<div class="g-status ${group.status}"><i></i>${esc(STATUS[group.status] || group.status)}</div>`;

  if (group.role === 'host') {
    const link = group.inviteLink;
    const usingLocal = localRelay && group.relay === localRelay.lanUrl;
    groupBody.innerHTML = `
      ${status}
      <div class="g-code" title="Session code">${esc(group.room)}</div>
      <div class="copy g-link"><code>${esc(link)}</code><button class="icon-btn" data-copy="${esc(link)}" title="Copy invite link">${I.copy}</button></div>
      <p class="g-note">Send this link to your friends. They'll need Tempo installed. Spotify songs play on each person's own Spotify (Premium). Your local files play from their library if they have the song, otherwise Tempo finds it on their Spotify or SoundCloud.</p>
      ${usingLocal ? `<p class="g-note warn">This link works for people on your network. For friends elsewhere, forward TCP port ${localRelay.port} on your router to this PC and swap the address for your public IP, or use a relay server.</p>` : ''}
      <label class="toggle"><input type="checkbox" id="g-allow" ${s.groupAllowSuggestions ? 'checked' : ''}/> Let listeners add songs to your queue</label>
      <label class="toggle"><input type="checkbox" id="g-reorder" ${s.groupAllowReorder !== false ? 'checked' : ''}/> Let listeners drag songs to reorder the queue</label>
      <label class="toggle"><input type="checkbox" id="g-control" ${s.groupAllowControl ? 'checked' : ''}/> Let listeners skip, go back and seek</label>
      ${memberList()}
      ${blendSection()}
      <button class="btn danger g-wide" data-g="leave">End session</button>`;
    return;
  }

  // guest
  const host = group.hostName || 'the host';
  let unavailable = '';
  if (group.unavailable) {
    const t = group.unavailable;
    const have = ['spotify', 'soundcloud'].filter(canPlayOn).map((x) => srcName[x]);
    const need = have.length
      ? `Tempo couldn't find it on your ${have.join(' or ')}.${have.length < 2 ? ` Connecting ${have[0] === 'Spotify' ? 'SoundCloud' : 'Spotify'} in Settings may help.` : ''}`
      : 'Connect Spotify or SoundCloud in Settings so Tempo can play it, or find the same song, for you.';
    unavailable = `<p class="g-note warn">Can't play “${esc(t.title)}” here. ${need}</p>`;
  }
  const hostApp = !state.sp.connected
    ? `<div class="g-note">${scAvailable() ? 'Without Spotify, Tempo plays Spotify songs from SoundCloud when it finds them there. For every song in its exact version, connect <b>your own</b> Spotify (Premium)' : 'Spotify songs play on <b>your own</b> Spotify (Premium)'}. Connect it with your own free Spotify app; the guide takes about 2 minutes.
         <div class="status-line"><button class="btn primary" data-g="sp-setup">Set up Spotify</button>${group.hostMeta.spotifyClientId ? `<button class="btn" data-g="use-host-app" title="${esc(host)} must add your Spotify email under User Management (max 5 people)">Use ${esc(host)}'s app ID</button>` : ''}</div></div>`
    : '';
  // The session panel is the lobby: who's here and the settings. What's playing and what's next
  // are in the player bar and the queue panel.
  groupBody.innerHTML = `
    ${status}
    <div class="g-host">Listening with <b>${esc(host)}</b></div>
    ${unavailable}${hostApp}
    ${group.relaySoundcloud && !state.sc.connected ? `<p class="g-note">SoundCloud songs play through this session, nothing to set up. Search above to find SoundCloud songs to add.</p>` : ''}
    ${group.hostMeta.allowSuggestions !== false ? `<p class="g-note">Press ${I.queue} on any song to add it to ${esc(host)}'s queue. The queue button shows what's playing and what's next.</p>` : ''}
    ${memberList()}
    ${blendSection()}
    <button class="btn g-wide" data-g="leave">Leave session</button>`;
}

group.addEventListener('change', renderGroup);

/** SoundCloud is usable if you're signed in, or through the session's relay. */
const scAvailable = () => state.sc.connected || state.sc.invite || (group.active && group.relaySoundcloud);
let relayCtxKey = '';
group.addEventListener('change', () => {
  const ctx = group.active && group.relaySoundcloud ? { relay: group.relay, room: group.room, clientId: group.clientId } : null;
  const key = JSON.stringify(ctx);
  if (key === relayCtxKey) return;
  relayCtxKey = key;
  api.group.setContext(ctx).catch(() => {});
});
group.addEventListener('fatal', (e) => toast(e.detail, { error: true, ms: 7000 }));
group.addEventListener('warn', (e) => toast(e.detail, { ms: 5000 }));
group.addEventListener('ended', () => toast(`${group.hostName || 'The host'} ended the session`));
// ---------------------------------------------------------------- shared playback control
/**
 * For listeners: send skip / back / seek to the host. Returns true if this click was a listener's
 * (sent, or explained why it can't be), false if it's the local player's to handle.
 */
function listenerControl(action, pos) {
  if (group.role !== 'guest') return false;
  if (group.control(action, pos)) return true;
  const host = group.hostName || 'The host';
  toast(group.latest?.track ? `${host} is controlling playback. They can let listeners skip and seek in their session panel.` : 'Nothing is playing in this session yet.', { ms: 4000 });
  return true;
}

function renderControlLock() {
  const off = group.role === 'guest' && !group.canControl;
  for (const el of [$('#btn-next'), $('#btn-prev'), seek]) el.classList.toggle('ctl-off', off);
  const tip = off ? `${group.hostName || 'The host'} controls playback` : '';
  $('#btn-next').title = tip || 'Next';
  $('#btn-prev').title = tip || 'Previous';
  seek.title = tip;
}
group.addEventListener('change', renderControlLock);

group.addEventListener('control', (e) => {
  const { action, pos, from } = e.detail;
  if (!player.current) return;
  if (action === 'move') {
    if (state.settings.groupAllowReorder === false && !state.settings.groupAllowControl) return;
    // Reordering is quiet: everyone sees the new order in their queue.
    player.move(e.detail.from, e.detail.to);
    return;
  }
  if (action === 'remove') {
    if (state.settings.groupAllowReorder === false && !state.settings.groupAllowControl) return;
    player.removeAt(e.detail.at);
    toast(`${from?.name || 'A listener'} removed “${e.detail.title}”`, { ms: 2200 });
    return;
  }
  if (!state.settings.groupAllowControl) return;
  const who = from?.name || 'A listener';
  let note = '';
  if (action === 'next') {
    note = `${who} skipped`;
    player.next();
  } else if (action === 'prev') {
    note = player.livePosition() > 3 ? `${who} restarted the song` : `${who} went back`;
    player.prev();
  } else if (action === 'seek') {
    const to = player.duration ? Math.min(pos, Math.max(0, player.duration - 1)) : pos;
    note = `${who} jumped to ${fmt(to)}`;
    player.seek(to);
  }
  if (!note) return;
  toast(note, { ms: 2200 });
  group.notice(note);
});
group.addEventListener('notice', (e) => toast(e.detail, { ms: 2200 }));

group.addEventListener('suggest', guard(async (e) => {
  const { track, from, next } = e.detail;
  if (!state.settings.groupAllowSuggestions || !track) return;
  const t = await resolveForMe(track);
  if (!t) return toast(`${from?.name || 'Someone'} suggested “${track.title}”, but it isn't available on your accounts.`, { ms: 6000 });
  // A copy, so the name stays with this entry only (the same song may be in a list on screen).
  const entry = { ...t, _addedBy: from?.name || 'A listener' };
  if (next) player.playNext(entry);
  else player.addToQueue(entry);
  toast(`${from?.name || 'A listener'} added “${t.title}” ${next ? 'to play next' : 'to the queue'}`);
}));

async function suggestToHost(t, opts) {
  try {
    group.suggest(t, opts);
    toast(`Sent “${t.title}” to ${group.hostName || 'the host'}${opts?.next ? ' to play next' : ''}`, { ms: 2500 });
  } catch (e) {
    toast(e.message, { error: true });
  }
}

async function ensureName() {
  let name = (state.settings.groupName || '').trim();
  if (!name) {
    name = await askText('What should others see as your name?', { placeholder: 'e.g. Ben', ok: 'Continue' });
    if (!name) return null;
    await saveSettings({ groupName: name });
  }
  return name;
}

groupBody.addEventListener('change', guard(async (e) => {
  if (e.target.id === 'g-allow') {
    await saveSettings({ groupAllowSuggestions: e.target.checked });
    group.setAllowSuggestions(e.target.checked);
  }
  if (e.target.id === 'g-reorder') {
    await saveSettings({ groupAllowReorder: e.target.checked });
    group.setAllowReorder(e.target.checked);
  }
  if (e.target.id === 'g-control') {
    await saveSettings({ groupAllowControl: e.target.checked });
    group.setAllowControl(e.target.checked);
  }
  if (e.target.id === 'g-name') await saveSettings({ groupName: e.target.value.trim() });
  if (e.target.id === 'g-relay') await saveSettings({ relayUrl: e.target.value.trim().replace(/\/+$/, '') });
}));

groupBody.addEventListener('click', guard(async (e) => {
  const copy = e.target.closest('[data-copy]');
  if (copy) {
    await navigator.clipboard.writeText(copy.dataset.copy).catch(() => {});
    return toast('Invite link copied', { ms: 1500 });
  }
  const b = e.target.closest('[data-g]');
  if (!b) return;
  const what = b.dataset.g;
  if (what === 'blend') return startBlend();
  if (what === 'open-blend') {
    const m = state.mixes.find((x) => x.id === b.dataset.id);
    return m && go({ type: 'mix', id: m.id, name: m.name });
  }
  if (what === 'start') {
    const nameInput = $('#g-name');
    if (nameInput?.value.trim()) await saveSettings({ groupName: nameInput.value.trim() });
    const relayInput = $('#g-relay')?.value.trim().replace(/\/+$/, '') || '';
    if (relayInput !== state.settings.relayUrl) await saveSettings({ relayUrl: relayInput });
    const name = await ensureName();
    if (!name) return;
    const where = groupBody.querySelector('input[name="g-where"]:checked')?.value || 'relay';
    let relay = relayInput;
    if (where === 'local') {
      localRelay = await api.group.hostLocal();
      relay = localRelay.lanUrl || localRelay.localUrl;
    } else if (!relay) {
      return toast('Enter your relay server address, or choose “This computer”.', { error: true });
    }
    group.error = '';
    group.hostSpotifyClientId = state.settings.spotifyClientId || '';
    group.start({ relay, name, allowSuggestions: state.settings.groupAllowSuggestions, allowControl: !!state.settings.groupAllowControl, allowReorder: state.settings.groupAllowReorder !== false });
  }
  if (what === 'join') {
    const text = $('#g-invite').value;
    await joinFromInvite(text);
  }
  if (what === 'leave') {
    if (group.role === 'host' && !(await confirmDialog('End the session?', 'Everyone listening along will be disconnected.', { ok: 'End session', danger: true }))) return;
    group.leave();
  }
  if (what === 'wrong') {
    b.disabled = true;
    const now = await group.rematch({ reject: true });
    if (!now) {
      renderGroup();
      return toast('No other match found, so the current one keeps playing.', { ms: 4000 });
    }
    return toast(`Trying “${now.title}” by ${now.artist}`, { ms: 2500 });
  }
  if (what === 'sp-setup') return setupSpotify();
  if (what === 'use-host-app') {
    await saveSettings({ spotifyClientId: group.hostMeta.spotifyClientId });
    go({ type: 'settings' });
    toast('App ID filled in. Press Connect Spotify.', { ms: 4000 });
  }
}));

async function joinFromInvite(text) {
  const inv = parseInvite(text, state.settings.relayUrl);
  if (!inv) return toast('That doesn’t look like a Tempo invite link.', { error: true });
  if (group.active) {
    const msg = group.role === 'host' ? 'This ends the session you are hosting.' : 'You’ll leave the current session.';
    if (!(await confirmDialog('Join another session?', msg, { ok: 'Join' }))) return;
    group.leave();
  }
  const name = await ensureName();
  if (!name) return;
  group.error = '';
  group.join({ relay: inv.relay, room: inv.room, name });
  if (groupPanel.hidden) toggleGroupPanel(true);
}

async function handleInvite(url) {
  if (/^tempo:\/\/soundcloud/i.test(url)) {
    const sci = parseScInvite(url);
    if (sci && (await confirmDialog('Add SoundCloud to Tempo?', `You've been invited to use SoundCloud through <b>${esc(hostOf(sci.relay))}</b>. You'll be able to search and play SoundCloud, and sign in to your own account, with no keys to set up.`, { ok: 'Add SoundCloud' }))) {
      await useScInvite(sci);
    }
    return;
  }
  const inv = parseInvite(url);
  if (!inv) return;
  if (group.role === 'guest' && group.room === inv.room) return toggleGroupPanel(true);
  let host = inv.relay;
  try {
    host = new URL(inv.relay).host;
  } catch { /* keep as is */ }
  if (!group.active && !(await confirmDialog('Join a listening session?', `Session <b>${esc(inv.room)}</b> on ${esc(host)}. You'll hear what the host plays, in sync.`, { ok: 'Join' }))) return;
  await joinFromInvite(url);
}
listen('group://link', async () => {
  const link = await api.group.takeLink().catch(() => null);
  if (link) handleInvite(link);
});



// ---------------------------------------------------------------- SoundCloud settings (two modes)
async function setSoundcloudMode(mode) {
  if (mode === 'web') {
    const ok = await confirmDialog(
      'Use SoundCloud website mode?',
      `Tempo will talk to SoundCloud the way the soundcloud.com website does, using your own SoundCloud login. No API keys needed.<br><br>
       <b>This is against SoundCloud's API terms.</b> It can stop working whenever SoundCloud changes their website, and SoundCloud could act on accounts that use it. You can switch back any time.`,
      { ok: 'Use website mode' }
    );
    if (!ok) return renderSettings();
  }
  await saveSettings({ soundcloudMode: mode });
  await refreshServices();
  renderSettings();
  if (mode === 'web' && !state.sc.connected && (await confirmDialog('Sign in to SoundCloud?', 'A SoundCloud window opens. Sign in there; it closes by itself when you’re done. If Google, Apple or Facebook sign-in refuses to work in that window, use “Paste a sign-in token” in Settings instead.', { ok: 'Sign in' }))) {
    try {
      await api.soundcloud.login();
      await refreshServices();
      toast('Signed in to SoundCloud');
    } catch (e) {
      toast(e.message, { error: true });
    }
    renderSettings();
  }
}
function scOfficialSettings(s) {
  return `
      ${s.soundcloudRelayKey
        ? `<p>You have SoundCloud through an invite from <b>${esc(hostOf(s.soundcloudRelayUrl))}</b>: search and play anything, no keys needed. Connect your account to see your own likes and playlists.</p>`
        : state.sc.connected
        ? `<p>Connected with your own SoundCloud app.</p>`
        : `<p>Got a SoundCloud invite link from a friend? Paste it here. You'll be able to search, play and sign in to your own account without any keys.</p>
           <div class="field"><label>Invite link</label><div class="inline-field"><input type="text" id="sc-invite" placeholder="https://…/connect/tk1…" spellcheck="false" /><button class="btn" data-set="sc-invite">Use invite</button></div></div>`}
      <div class="status-line">${state.sc.connected
        ? `<span class="status-pill ok">Connected as ${esc(state.sc.name || '')}</span><button class="btn" data-set="sc-logout">Disconnect</button>`
        : state.sc.canSignIn ? `<button class="btn soundcloud" data-set="sc-login">Connect SoundCloud</button>${state.sc.error ? `<span class="status-pill">${esc(state.sc.error)}</span>` : ''}` : ''}
        ${s.soundcloudRelayKey ? `<button class="btn" data-set="sc-invite-remove">Remove invite</button>` : ''}</div>
      <label class="toggle" style="margin-top:14px"><input type="checkbox" id="sc-orig" ${s.preferSoundcloudOriginals ? 'checked' : ''}/> Play the artist’s original file when available</label>
      <details class="set-more" ${s.soundcloudClientId && !s.soundcloudRelayKey ? 'open' : ''}>
        <summary>Your own SoundCloud app</summary>
        <p>Only needed if you have your own SoundCloud API app (SoundCloud requires Artist Pro). Register it at <a data-href="https://soundcloud.com/you/apps">soundcloud.com/you/apps</a> and add this Redirect URI. Streams are AAC 160 kbps; when an artist enables downloads, Tempo plays their original file, often lossless WAV/FLAC.</p>
        <div class="field"><label>Redirect URI</label><div class="copy"><code>${esc(s.redirects.soundcloud)}</code><button class="icon-btn" data-copy="${esc(s.redirects.soundcloud)}">${I.copy}</button></div></div>
        <div class="field"><label>Client ID</label><input type="text" id="sc-id" value="${esc(s.soundcloudClientId)}" spellcheck="false" /></div>
        <div class="field"><label>Client Secret</label><input type="password" id="sc-secret" value="${esc(s.soundcloudClientSecret)}" spellcheck="false" /></div>
      </details>
      <details class="set-more">
        <summary>Share SoundCloud with friends</summary>
        <p>For relay owners. Gives a friend SoundCloud in Tempo through your relay (Settings → Listen together) without sharing your keys. Your relay needs <code>SOUNDCLOUD_CLIENT_ID</code>, <code>SOUNDCLOUD_CLIENT_SECRET</code> and <code>ADMIN_KEY</code> set (see the README). To cancel an invite later, add its id to <code>REVOKED_KEYS</code> on the relay.</p>
        <div class="field"><label>Relay admin key</label><input type="password" id="relay-admin" value="${esc(s.relayAdminKey)}" placeholder="The ADMIN_KEY you set on your relay" spellcheck="false" /></div>
        <div class="field"><label>Friend's name</label><div class="inline-field"><input type="text" id="inv-name" placeholder="e.g. Sam" /><button class="btn" data-set="sc-create-invite">Create invite</button></div></div>
        <div id="inv-out"></div>
      </details>
`;
}

function trimLabel(db) {
  return db === 0 ? '0 dB' : `${db > 0 ? '+' : '−'}${Math.abs(db)} dB`;
}

function loginStoreName() {
  if (state.settings.portable) return 'an encrypted file in its portable folder';
  return { windows: 'Windows Credential Manager', macos: 'your macOS Keychain', linux: 'your system keyring' }[state.settings.platform] || 'your system’s password store';
}

function scWebSettings(s) {
  return `
      <p>Sign in on SoundCloud's own page (email and password is the most reliable; Google, Apple and Facebook sometimes refuse to sign in inside app windows; if so, use “Paste a sign-in token” below). Tempo keeps the login in ${loginStoreName()} and renews it quietly when it expires. Streams are AAC (160 kbps when your account gets it). Copy-protected label releases are marked and only play on soundcloud.com.</p>
      <div class="status-line">${state.sc.connected
        ? `<span class="status-pill ok">Signed in as ${esc(state.sc.name || '')}</span><button class="btn" data-set="sc-logout">Sign out</button>`
        : `<button class="btn soundcloud" data-set="sc-login">Sign in with SoundCloud</button>${state.sc.error ? `<span class="status-pill">${esc(state.sc.error)}</span>` : ''}`}</div>
      <label class="toggle" style="margin-top:14px"><input type="checkbox" id="sc-orig" ${s.preferSoundcloudOriginals ? 'checked' : ''}/> Offer the artist’s original file when available</label>
      <details class="set-more">
        <summary>Paste a sign-in token instead</summary>
        <p>If the sign-in window doesn't work: sign in at soundcloud.com in your browser, press F12, open <b>Application → Cookies → https://soundcloud.com</b>, and copy the value of <code>oauth_token</code>. Treat it like a password.</p>
        <div class="field"><label>oauth_token</label><div class="inline-field"><input type="password" id="sc-web-token" spellcheck="false" /><button class="btn" data-set="sc-web-token">Use token</button></div></div>
      </details>`;
}

// ---------------------------------------------------------------- SoundCloud invites
const hostOf = (u) => {
  try {
    return new URL(u).host;
  } catch {
    return u || '';
  }
};

/** https://relay/connect/<key> or tempo://soundcloud?relay=..&key=.. */
function parseScInvite(text) {
  const s = String(text || '').trim();
  try {
    const u = new URL(s);
    if (u.protocol === 'tempo:') {
      const relay = u.searchParams.get('relay'), key = u.searchParams.get('key');
      return relay && key ? { relay: relay.replace(/\/+$/, ''), key } : null;
    }
    const m = u.pathname.match(/\/connect\/(tk1\.[A-Za-z0-9._-]+)\/?$/);
    if (m && /^https?:$/.test(u.protocol)) return { relay: u.origin, key: decodeURIComponent(m[1]) };
  } catch { /* not a URL */ }
  return null;
}

async function useScInvite({ relay, key }) {
  try {
    await api.soundcloud.useInvite(relay, key);
  } catch (e) {
    return toast(e.message, { error: true, ms: 7000 });
  }
  await refreshSettings();
  await refreshServices();
  if (state.view.type === 'settings') renderSettings();
  toast('SoundCloud added. Search works now.', { ms: 3000 });
  if (!state.sc.connected && (await confirmDialog('Sign in to your SoundCloud?', 'See your own likes and playlists in Tempo. You can skip this and still search and play anything.', { ok: 'Sign in' }))) {
    try {
      await api.soundcloud.login();
      await refreshServices();
      toast('Connected');
    } catch (e) {
      toast(e.message, { error: true });
    }
    if (state.view.type === 'settings') renderSettings();
  }
}

// ---------------------------------------------------------------- Spotify: setup guide & playback mode
// Spotify's in-browser player needs Widevine copy protection. Windows' WebView2 has it; Linux's
// WebKitGTK doesn't; macOS's WebKit may or may not, so it's offered there with a warning.
const inAppSupported = () => state.settings.platform !== 'linux';
function inAppNote(plat) {
  if (plat === 'linux') return 'Not available on Linux: its web view can’t play Spotify’s copy-protected audio. Use the Spotify app.';
  const base = 'No Spotify app needed. Spotify’s web quality (not lossless). Premium required.';
  return plat === 'macos' ? `${base} Experimental on macOS; if it won’t start, use the Spotify app.` : base;
}

function inAppStatusLine() {
  if (state.settings.spotifyPlayback !== 'tempo' || !inAppSupported()) return '';
  if (state.sp.connected && !state.sp.canStream) {
    return `<div class="status-line"><span class="status-pill">Reconnect Spotify once to allow in-app playback</span><button class="btn spotify" data-set="sp-reconnect">Reconnect Spotify</button></div>`;
  }
  const label = { off: 'Starts when you play a Spotify song', loading: 'Starting Spotify’s player…', ready: 'Ready. “Tempo” appears as a Spotify device', error: inApp.error }[inApp.status];
  return `<div class="status-line"><span class="status-pill${inApp.status === 'ready' ? ' ok' : ''}">${esc(label)}</span></div>`;
}

inApp.addEventListener('change', () => {
  if (state.view.type === 'settings' && !document.activeElement?.matches('input[type=text], input[type=password]')) renderSettings();
});
inApp.addEventListener('error', (e) => toast(e.detail, { error: true, ms: 8000 }));

async function setSpotifyPlayback(mode) {
  await saveSettings({ spotifyPlayback: mode });
  player.spotifyMode = mode;
  if (mode === 'tempo') {
    if (!state.sp.connected) toast('Connect Spotify to use in-app playback.', { ms: 4000 });
    else if (!state.sp.canStream) toast('Reconnect Spotify once so Tempo is allowed to play it.', { ms: 5000 });
    else inApp.enable(player.volume).catch(() => {});
  } else {
    inApp.disable();
  }
  // Move a Spotify song that's playing now to the new output, at the same spot.
  if (player.mode === 'spotify' && player.current) {
    const pos = player.livePosition();
    const wasPlaying = player.playing;
    if (mode === 'app' || inApp.status !== 'error') player.playAt(player.index, { startSecFn: () => pos, paused: !wasPlaying });
  }
  if (state.view.type === 'settings') renderSettings();
}

const SPOTIFY_ID = /^[0-9a-f]{32}$/i;

/** Step-by-step: create your own Spotify developer app, paste its Client ID, connect. */
function setupSpotify() {
  const redirect = state.settings.redirects.spotify;
  const copyRow = (label, value, note = '') =>
    `<div class="wz-field"><div class="wz-label">${esc(label)}</div><div class="copy"><code>${esc(value)}</code><button class="icon-btn" data-copy="${esc(value)}" title="Copy">${I.copy}</button></div>${note ? `<div class="wz-hint">${note}</div>` : ''}</div>`;
  const steps = [
    {
      title: 'Connect your Spotify',
      body: () => `<p>Spotify lets each developer app sign in only 5 accounts, so everyone using Tempo connects with <b>their own</b> app. It's free and takes about 2 minutes.</p>
        <ul class="wz-list"><li>You need <b>Spotify Premium</b> (Spotify requires it for developer apps and for playback control).</li>
        <li>Nothing is shared with anyone: the app lives in your own Spotify account.</li></ul>`,
      next: 'Start'
    },
    {
      title: 'Create the app',
      body: () => `<p>Open the dashboard, log in, and click <b>Create app</b>. Fill it in like this:</p>
        <div class="status-line" style="margin:0 0 14px"><button class="btn spotify" data-wz="open">Open Spotify dashboard</button></div>
        ${copyRow('App name', 'Tempo')}
        ${copyRow('App description', 'My music player')}
        ${copyRow('Redirect URI', redirect, 'Paste it, then click <b>Add</b>. It must match exactly.')}
        <div class="wz-field"><div class="wz-label">Which API/SDKs are you planning to use?</div><div class="wz-hint">Tick <b>Web API</b> and <b>Web Playback SDK</b>.</div></div>
        <div class="wz-hint">Accept the terms and click <b>Save</b>.</div>`,
      next: 'I created it'
    },
    {
      title: 'Copy your Client ID',
      body: () => `<p>On your new app's page, open <b>Settings</b>. Under <b>Basic Information</b>, copy the <b>Client ID</b> and paste it here. (You don't need the Client secret.)</p>
        <input class="modal-input" id="wz-id" placeholder="32 letters and numbers" spellcheck="false" value="${esc(state.settings.spotifyClientId)}" />
        <div class="wz-error" id="wz-err"></div>`,
      next: 'Next',
      validate: async (card) => {
        const v = card.querySelector('#wz-id').value.trim();
        if (!SPOTIFY_ID.test(v)) {
          card.querySelector('#wz-err').textContent = 'That doesn’t look like a Client ID. It’s 32 characters, letters a–f and numbers.';
          return false;
        }
        if (v !== state.settings.spotifyClientId && state.sp.connected) await api.spotify.logout();
        await saveSettings({ spotifyClientId: v });
        return true;
      }
    },
    {
      title: 'Sign in',
      body: () => state.sp.connected
        ? `<p class="wz-ok">Connected as <b>${esc(state.sp.name || '')}</b>.</p><p>Spotify songs now play on your account, including in Listen together sessions.</p>`
        : `<p>Click <b>Connect</b> and approve Tempo in your browser.</p>
           <div class="status-line" style="margin:0 0 10px"><button class="btn spotify" data-wz="connect">Connect Spotify</button></div>
           <div class="wz-hint" id="wz-wait" hidden>Waiting for your browser… If it shows <b>INVALID_CLIENT: Invalid redirect URI</b>, the Redirect URI in step 2 doesn't match: fix it in your app's settings, then <a data-wz="cancel">cancel</a> and try again.</div>
           ${state.sp.error ? `<div class="wz-error">${esc(state.sp.error)}</div>` : ''}`,
      next: () => (state.sp.connected ? 'Done' : null)
    }
  ];

  return modal('', (card, done) => {
    card.classList.add('wide');
    let i = SPOTIFY_ID.test(state.settings.spotifyClientId || '') && !state.sp.connected ? 3 : 0;
    if (state.sp.connected) i = 3;
    let busy = false;
    const draw = () => {
      const st = steps[i];
      const next = typeof st.next === 'function' ? st.next() : st.next;
      card.innerHTML = `<div class="wz-steps">${steps.map((_, k) => `<i class="${k < i ? 'done' : k === i ? 'on' : ''}"></i>`).join('')}</div>
        <h3>${esc(st.title)}</h3>${st.body()}
        <div class="modal-actions">
          ${i > 0 && !state.sp.connected ? '<button class="btn" data-wz="back">Back</button>' : '<button class="btn" data-wz="close">Close</button>'}
          ${next ? `<button class="btn primary" data-wz="next">${esc(next)}</button>` : ''}
        </div>`;
    };
    card.onclick = async (e) => {
      const copy = e.target.closest('[data-copy]');
      if (copy) {
        await navigator.clipboard.writeText(copy.dataset.copy).catch(() => {});
        return toast('Copied', { ms: 1200 });
      }
      const b = e.target.closest('[data-wz]');
      if (!b || busy) return;
      const a = b.dataset.wz;
      if (a === 'open') return api.openUrl('https://developer.spotify.com/dashboard');
      if (a === 'close') return done(state.sp.connected);
      if (a === 'back') return ((i = Math.max(0, i - 1)), draw());
      if (a === 'cancel') return api.cancelSignIn();
      if (a === 'next') {
        if (i === steps.length - 1) return done(true);
        if (steps[i].validate && !(await steps[i].validate(card))) return;
        i++;
        return draw();
      }
      if (a === 'connect') {
        busy = true;
        b.disabled = true;
        b.textContent = 'Waiting for browser…';
        card.querySelector('#wz-wait').hidden = false;
        let loginErr = '';
        try {
          await api.spotify.login();
        } catch (err) {
          loginErr = err.message;
        }
        busy = false;
        await refreshServices();
        if (!state.sp.connected && loginErr) state.sp.error = loginErr;
        if (state.sp.connected && player.spotifyMode === 'tempo') inApp.enable(player.volume).catch(() => {});
        if (state.view.type === 'settings') renderSettings();
        renderGroup();
        draw();
      }
    };
    draw();
  });
}

// Closing Tempo pauses Spotify if Tempo has it playing (the Spotify app would play on otherwise).
let spHere = '';
function reportSpotifyPlaying() {
  const on = player.mode === 'spotify' && player.playing;
  const dev = on ? player._sp?.deviceId || null : null;
  const key = on ? `on|${dev}` : 'off';
  if (key === spHere) return;
  spHere = key;
  api.spotify.playingHere(on, dev).catch(() => {});
}
for (const ev of ['state', 'track']) player.addEventListener(ev, reportSpotifyPlaying);

// ---------------------------------------------------------------- Discord status
// What's playing, as your Discord status. Rust owns the connection to the Discord app and
// spaces the updates out; here we only say what should show, when it changes.
let listenedText = '';
async function refreshListened() {
  const s = await api.stats.get().catch(() => null);
  if (!s) return;
  const min = Math.floor((s.spotifySecs + s.soundcloudSecs + s.localSecs) / 60);
  listenedText = min > 0 ? `${min.toLocaleString()} minute${min === 1 ? '' : 's'} listened on Tempo` : '';
}

function discordActivity() {
  const s = state.settings;
  const t = player.current;
  if (s.discordStatus === false || !t || !player.playing) return null;
  if ((t.source === 'spotify' && s.discordSkipSpotify) || (t.source === 'local' && s.discordHideLocal)) return null;
  const where = { spotify: 'Spotify', soundcloud: 'SoundCloud' }[t.source] || 'their own files';
  const art = /^https:\/\//.test(t.artwork || '') ? t.artwork : '';
  const link = /^https:\/\//.test(t.link || '') && t.source !== 'local' ? t.link : '';
  const listened = s.discordListeningTime !== false ? listenedText : '';
  const start = Date.now() - Math.round(player.livePosition() * 1000);
  return {
    details: t.title,
    state: t.artist ? `by ${t.artist}` : 'Tempo',
    statusDisplay: s.discordStatusLine === 'app' ? 'app' : 'song',
    start,
    end: t.durationMs ? start + t.durationMs : undefined,
    largeImage: art || 'tempo',
    largeText: art ? t.album || `On ${where}` : listened || 'Tempo',
    smallImage: art ? 'tempo' : undefined,
    smallText: art ? [`Playing from ${where}`, listened].filter(Boolean).join(' · ') : undefined,
    buttons: [
      // In a Listen together session: the session's invite page, which opens it in Tempo.
      s.discordJoinButton !== false && group.active && /^https:\/\//.test(group.inviteLink) ? { label: 'Listen along', url: group.inviteLink } : null,
      link ? { label: `Open on ${where}`, url: link } : null
    ].filter(Boolean)
  };
}

let discordSent = 'none', discordTimer = 0;
function updateDiscord() {
  clearTimeout(discordTimer);
  discordTimer = setTimeout(() => {
    const a = discordActivity();
    // Same song, same state and about the same position: nothing to tell Discord.
    const key = a ? JSON.stringify({ ...a, start: Math.round(a.start / 3000), end: undefined }) : 'none';
    if (key === discordSent) return;
    discordSent = key;
    api.discord.set(a).catch(() => {});
  }, 400);
}
for (const ev of ['state', 'seeked']) player.addEventListener(ev, updateDiscord);
group.addEventListener('change', updateDiscord); // joining or leaving a session adds or removes Listen along
player.addEventListener('track', () => refreshListened().then(updateDiscord));
refreshListened();

// ---------------------------------------------------------------- where you left off
// The queue, the song in it and how far in are saved as you listen, and put back (paused) when
// Tempo starts: press play to continue.
let resumeReady = false;
async function restoreSession() {
  try {
    const r = await api.resume.get();
    if (!r?.queue?.length) return;
    const cur = r.queue[r.index]?.id;
    // Your own files come from the library as it is now; ones that are gone are left out.
    const queue = r.queue.map(restoreMixTrack).filter((t) => t.source !== 'local' || t.playable !== false);
    let index = queue.findIndex((t) => t.id === cur);
    let position = r.position;
    if (index < 0) {
      index = Math.min(Math.max(0, r.index), queue.length - 1);
      position = 0;
    }
    player.restore({ ...r, queue, index, position });
  } catch (e) {
    console.warn('resume', e);
  } finally {
    resumeReady = true;
  }
}

let resumeTimer = 0;
function saveSession(delay = 1500) {
  if (!resumeReady) return;
  clearTimeout(resumeTimer);
  resumeTimer = setTimeout(() => {
    const snap = player.snapshot();
    if (snap) api.resume.set(snap).catch((e) => console.warn('resume save', e));
  }, delay);
}
for (const ev of ['queue', 'track', 'modes', 'state', 'seeked']) player.addEventListener(ev, () => saveSession());
// The position, every so often while playing (unchanged saves don't touch the disk).
setInterval(() => player.playing && saveSession(0), 15_000);
window.addEventListener('pagehide', () => saveSession(0));

// ---------------------------------------------------------------- keyboard
document.addEventListener('keydown', (e) => {
  if (e.target.matches('input, textarea')) return;
  if (e.code === 'Space') {
    e.preventDefault();
    player.toggle();
  } else if (e.code === 'ArrowRight' && (e.ctrlKey || e.metaKey)) $('#btn-next').click();
  else if (e.code === 'ArrowLeft' && (e.ctrlKey || e.metaKey)) $('#btn-prev').click();
  else if ((e.ctrlKey || e.metaKey) && e.key === 'f') {
    e.preventDefault();
    $('#search').focus();
  }
});


// ---------------------------------------------------------------- updates
// Tempo looks for a new version a little after launch and every 6 hours (unless turned off in
// Settings). A new one shows a small card: what's new, and Update and restart.
let update = null; // the last check: { available, version, notes, canInstall, page, ... }
let updateError = '';
let updateTimer = 0;
const SKIP_KEY = 'tempo.skipUpdate';

function updateStatusText() {
  if (updateError) return updateError;
  if (!update) return '';
  return update.available ? `Tempo ${update.version} is available.` : 'You have the latest version.';
}

async function checkForUpdate({ quiet = true } = {}) {
  try {
    update = await api.update.check();
    updateError = '';
  } catch (e) {
    updateError = quiet ? '' : e.message;
    if (!quiet) toast(e.message, { error: true });
    return;
  } finally {
    if ($('#update-status')) $('#update-status').textContent = updateStatusText();
  }
  if (!update.available) return;
  // "Later" hides it until the next version, unless you check by hand.
  if (quiet && localStorage.getItem(SKIP_KEY) === update.version) return;
  showUpdateCard();
}

function scheduleUpdateChecks() {
  clearInterval(updateTimer);
  if (state.settings.autoUpdateCheck === false) return;
  updateTimer = setInterval(() => checkForUpdate(), 6 * 3600e3);
}

/** Release notes are short markdown: bullets, **bold** and links. */
function notesHtml(md) {
  const inline = (t) => esc(t).replace(/\*\*(.+?)\*\*/g, '<b>$1</b>').replace(/\[([^\]]+)\]\((https:[^)\s]+)\)/g, '<a data-href="$2">$1</a>');
  const out = [];
  let list = false;
  for (const line of String(md || '').split('\n')) {
    const item = line.match(/^\s*[-*]\s+(.*)/);
    if (item) {
      if (!list) out.push('<ul>'), (list = true);
      out.push(`<li>${inline(item[1])}</li>`);
      continue;
    }
    if (list) out.push('</ul>'), (list = false);
    const h = line.match(/^#+\s+(.*)/);
    if (h) out.push(`<h4>${inline(h[1])}</h4>`);
    else if (line.trim()) out.push(`<p>${inline(line)}</p>`);
  }
  if (list) out.push('</ul>');
  return out.join('');
}

function showUpdateCard() {
  $('#update-card-pop')?.remove();
  const u = update;
  const el = document.createElement('div');
  el.className = 'update-pop';
  el.id = 'update-card-pop';
  el.innerHTML = `<div class="up-head"><b>Tempo ${esc(u.version)} is available</b><span>You have ${esc(u.current)}</span></div>
    ${u.notes ? `<details class="up-notes"><summary>What's new</summary><div>${notesHtml(u.notes)}</div></details>` : ''}
    ${u.canInstall ? '' : '<p class="up-why">This portable copy doesn’t update itself: download the new zip and unzip it over this one. Your data folder stays.</p>'}
    <div class="up-actions">
      ${u.canInstall ? '<button class="btn primary" data-up="install">Update and restart</button>' : '<button class="btn primary" data-up="page">Download</button>'}
      <button class="btn" data-up="later">Later</button>
    </div>`;
  document.body.appendChild(el);
}

document.addEventListener('click', async (e) => {
  const b = e.target.closest('[data-up]');
  if (b) {
    const what = b.dataset.up;
    if (what === 'later') {
      localStorage.setItem(SKIP_KEY, update?.version || '');
      return $('#update-card-pop')?.remove();
    }
    if (what === 'page') return api.openUrl(update.page);
    if (what === 'install') return installUpdate(b);
  }
  const link = e.target.closest('.update-pop [data-href]');
  if (link) api.openUrl(link.dataset.href);
  if (e.target.closest('[data-set="update-check"]')) {
    $('#update-status').textContent = 'Checking…';
    await checkForUpdate({ quiet: false });
  }
});

async function installUpdate(btn) {
  btn.disabled = true;
  btn.textContent = 'Downloading…';
  $('#update-card-pop [data-up="later"]')?.setAttribute('disabled', '');
  const off = await listen('update://progress', ({ done, total }) => {
    btn.textContent = total ? `Downloading ${Math.min(100, Math.round((done / total) * 100))}%` : `Downloading ${(done / 1e6).toFixed(1)} MB`;
    if (total && done >= total) btn.textContent = 'Installing…';
  });
  try {
    // Remember the queue and the spot in the song, so Tempo reopens where it was.
    const snap = player.snapshot();
    if (snap) await api.resume.set(snap).catch(() => {});
    await api.update.install(); // Tempo restarts when this succeeds
  } catch (e) {
    toast(e.message, { error: true, ms: 8000 });
    btn.disabled = false;
    btn.textContent = 'Try again';
    $('#update-card-pop [data-up="later"]')?.removeAttribute('disabled');
  } finally {
    off?.();
  }
}

// ---------------------------------------------------------------- size
// Everything is drawn bigger or smaller with the webview's own zoom (like a browser's), so the
// layout reflows instead of just being stretched.
const SCALES = [[0.8, '80%'], [0.9, '90%'], [1, '100%'], [1.1, '110%'], [1.25, '125%'], [1.5, '150%']];
const setScale = guard(async (v) => {
  const scale = Math.min(1.5, Math.max(0.8, Math.round(v * 20) / 20));
  state.settings.uiScale = scale;
  document.documentElement.style.setProperty('--zoom', scale);
  await api.window.zoom(scale);
  await api.settings.set({ uiScale: scale });
  document.querySelectorAll('input[name="ui-scale"]').forEach((r) => (r.checked = Math.abs(+r.value - scale) < 0.01));
});
document.addEventListener('keydown', (e) => {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
  const cur = +state.settings?.uiScale || 1;
  const steps = SCALES.map(([v]) => v);
  if (e.key === '=' || e.key === '+') setScale(steps.find((v) => v > cur + 0.001) ?? 1.5);
  else if (e.key === '-' || e.key === '_') setScale([...steps].reverse().find((v) => v < cur - 0.001) ?? 0.8);
  else if (e.key === '0') setScale(1);
  else return;
  e.preventDefault();
});

// ---------------------------------------------------------------- title bar
// The window has no system frame (unless Settings → Appearance asks for the system's title bar),
// so Tempo draws its own: a draggable strip with minimize, maximize and close on Windows and
// Linux; on macOS the system's traffic lights sit on it.
const appWindow = window.__TAURI__?.window?.getCurrentWindow?.();

function titleBarKind(s = state.settings) {
  if (s.systemTitleBar) return 'system';
  return s.platform === 'macos' ? 'mac' : 'frameless';
}

function setupTitleBar() {
  const kind = titleBarKind();
  const root = document.documentElement.classList;
  root.remove('tb-frameless', 'tb-mac');
  if (kind !== 'system') root.add(`tb-${kind}`);
  try { localStorage.setItem('tempo.titlebar', kind); } catch {}
  syncMaximized();
}

async function syncMaximized() {
  const max = await appWindow?.isMaximized?.().catch(() => false);
  document.documentElement.classList.toggle('tb-maximized', !!max);
  const b = $('[data-win="max"]');
  if (b) b.title = max ? 'Restore' : 'Maximize', b.setAttribute('aria-label', b.title);
}
appWindow?.onResized?.(() => syncMaximized());
// The bar is see-through: once the page scrolls, it gets a soft backdrop (styles.css).
$('#content').addEventListener('scroll', (e) => document.documentElement.classList.toggle('content-scrolled', e.target.scrollTop > 4), { passive: true });

$('#titlebar').addEventListener('click', (e) => {
  const b = e.target.closest('[data-win]');
  if (!b || !appWindow) return;
  if (b.dataset.win === 'min') appWindow.minimize();
  if (b.dataset.win === 'max') appWindow.toggleMaximize();
  if (b.dataset.win === 'close') appWindow.close();
});

// ---------------------------------------------------------------- resizable sidebar and panels
// Drag the inner edge of the sidebar or of the queue / history / Listen together panel (they share
// one width). Double-click the edge for the usual width. Widths are saved in settings.
const PANES = {
  side: { key: 'sidebarWidth', css: '--side-w', usual: 248, min: 180, max: 440 },
  panel: { key: 'panelWidth', css: '--panel-w', usual: 340, min: 260, max: 640 }
};
const MAIN_MIN = 700; // the song list keeps room for all its columns
const paneWant = {}; // what you dragged to; the window may be too narrow to show it all
const paneShown = (k) => {
  const el = k === 'side' ? $('.sidebar') : [...document.querySelectorAll('.side-panel')].find((p) => !p.hidden);
  return el ? el.getBoundingClientRect().width : 0;
};
function applyPaneWidths() {
  for (const k of Object.keys(PANES)) {
    const p = PANES[k];
    const want = paneWant[k] || p.usual;
    const room = innerWidth - paneShown(k === 'side' ? 'panel' : 'side') - MAIN_MIN;
    document.documentElement.style.setProperty(p.css, `${Math.round(Math.max(p.min, Math.min(want, room)))}px`);
  }
}
function setupResizers() {
  for (const k of Object.keys(PANES)) paneWant[k] = +state.settings[PANES[k].key] || 0;
  const hosts = [[$('.sidebar'), 'side'], ...[...document.querySelectorAll('.side-panel')].map((el) => [el, 'panel'])];
  for (const [host, k] of hosts) {
    const h = document.createElement('div');
    h.className = 'resizer';
    h.dataset.resize = k;
    h.title = 'Drag to resize · double-click for the usual width';
    host.appendChild(h);
  }
  let drag = null;
  const save = (k) => api.settings.set({ [PANES[k].key]: paneWant[k] || 0 }).catch(() => {});
  document.addEventListener('pointerdown', (e) => {
    const h = e.target.closest('.resizer');
    if (!h || e.button !== 0) return;
    e.preventDefault();
    const k = h.dataset.resize, host = h.parentElement.getBoundingClientRect();
    drag = { k, h, edge: k === 'side' ? host.left : host.right };
    h.setPointerCapture(e.pointerId);
    h.classList.add('dragging');
    document.body.classList.add('resizing');
  });
  document.addEventListener('pointermove', (e) => {
    if (!drag) return;
    const p = PANES[drag.k];
    const w = drag.k === 'side' ? e.clientX - drag.edge : drag.edge - e.clientX;
    const other = drag.k === 'side' ? paneShown('panel') : paneShown('side');
    drag.moved = true;
    paneWant[drag.k] = Math.round(Math.max(p.min, Math.min(p.max, w, innerWidth - other - MAIN_MIN)));
    applyPaneWidths();
  });
  const end = () => {
    if (!drag) return;
    drag.h.classList.remove('dragging');
    document.body.classList.remove('resizing');
    if (drag.moved) save(drag.k);
    drag = null;
  };
  document.addEventListener('pointerup', end);
  document.addEventListener('pointercancel', end);
  document.addEventListener('dblclick', (e) => {
    const h = e.target.closest('.resizer');
    if (!h) return;
    paneWant[h.dataset.resize] = 0;
    applyPaneWidths();
    save(h.dataset.resize);
  });
  addEventListener('resize', applyPaneWidths);
  // Opening a panel in a narrow window can squeeze the list, so widths are checked again.
  const mo = new MutationObserver(applyPaneWidths);
  document.querySelectorAll('.side-panel').forEach((el) => mo.observe(el, { attributes: true, attributeFilter: ['hidden'] }));
  applyPaneWidths();
}

// ---------------------------------------------------------------- boot
(async function boot() {
  await refreshSettings();
  applyTheme(state.settings.theme);
  setupResizers();
  document.documentElement.style.setProperty('--zoom', +state.settings.uiScale || 1);
  setupTitleBar();
  document.body.classList.add(state.settings.platform === 'macos' ? 'darwin' : state.settings.platform);
  player.volume = state.settings.volume ?? 1;
  player.spotifyDeviceId = state.settings.spotifyDeviceId || '';
  vol.value = Math.round(player.volume * 100);
  setRange(vol, vol.value, 100);
  state.local = (await api.library.list()).map(localNorm);
  state.mixes = await api.mixes.list().catch(() => []);
  await restoreSession();
  renderAutoplayButton();
  go({ type: 'local' });
  player.spotifyMode = state.settings.spotifyPlayback === 'tempo' && inAppSupported() ? 'tempo' : 'app';
  refreshServices().then(() => {
    // Warm up the in-app player so the first Spotify song starts quickly.
    if (player.spotifyMode === 'tempo' && state.sp.connected && state.sp.canStream) inApp.enable(player.volume).catch(() => {});
  });
  const link = await api.group.takeLink().catch(() => null);
  if (link) handleInvite(link);
  if (state.settings.autoUpdateCheck !== false) setTimeout(() => checkForUpdate(), 8000);
  scheduleUpdateChecks();
})().catch((e) => toast(`Startup failed: ${e.message}`, { error: true, ms: 10000 }));
