// Thin wrapper over Tauri's IPC. Every call returns a Promise; errors reject with a readable string.
const T = window.__TAURI__;
const invoke = (cmd, args) => T.core.invoke(cmd, args).catch((e) => {
  throw new Error(typeof e === 'string' ? e : e?.message || String(e));
});

export const listen = (event, cb) => T.event.listen(event, (e) => cb(e.payload));
export const coverUrl = (file) => (file ? T.core.convertFileSrc(file, 'cover') : '');

// Artist and album pages are expensive for Spotify (up to a dozen requests, and Spotify's daily
// allowance for apps like Tempo is small) and rarely change: keep them so Back and revisits are
// instant. Spotify's for hours, SoundCloud's for a few minutes.
const cache = new Map();
const TTL = 5 * 60 * 1000;
const SPOTIFY_PAGE_TTL = 6 * 60 * 60 * 1000;
function cached(key, fn, ttl = TTL) {
  const hit = cache.get(key);
  if (hit && Date.now() - hit.at < ttl) return hit.value;
  const value = fn();
  cache.set(key, { at: Date.now(), value });
  value.catch(() => cache.delete(key)); // don't keep failures
  if (cache.size > 200) cache.delete(cache.keys().next().value);
  return value;
}

/**
 * Pages of a long Spotify list (Liked Songs, a playlist), kept so opening it again, or All likes,
 * doesn't fetch every page again. Opening it fetches the first page; if that's unchanged, the
 * rest are reused (for up to a few hours). Liking or adding a song here starts afresh.
 */
function pagedList(fresh, maxAge) {
  const lists = new Map(); // key -> { at, first: ids of page 1, pages: Map(cursor -> page) }
  const ids = (p) => p.tracks.map((t) => t.id).join(',');
  const copy = (p) => ({ ...p, tracks: p.tracks.slice() });
  return {
    async get(key, cursor, load) {
      let l = lists.get(key);
      const c = cursor ?? '';
      if (c === '') {
        if (l && Date.now() - l.checked < fresh) return copy(l.pages.get(''));
        const page = await load(cursor);
        if (!l || l.first !== ids(page) || Date.now() - l.at > maxAge) {
          l = { at: Date.now(), first: ids(page), pages: new Map() };
          lists.set(key, l);
          if (lists.size > 30) lists.delete(lists.keys().next().value);
        }
        l.checked = Date.now();
        l.pages.set('', page);
        return copy(page);
      }
      const k = JSON.stringify(c);
      if (l?.pages.has(k)) return copy(l.pages.get(k));
      const page = await load(cursor);
      if (l && lists.get(key) === l) l.pages.set(k, page);
      return copy(page);
    },
    forget(key) {
      lists.delete(key);
    }
  };
}
const savedPages = pagedList(10 * 60 * 1000, 6 * 60 * 60 * 1000);
const playlistPages = pagedList(10 * 60 * 1000, 6 * 60 * 60 * 1000);

export const api = {
  settings: {
    get: () => invoke('settings_get'),
    set: (patch) => invoke('settings_set', { patch })
  },
  openUrl: (url) => invoke('open_url', { url }),
  cancelSignIn: () => invoke('oauth_cancel'),
  reveal: (path) => invoke('reveal', { path }),

  library: {
    list: () => invoke('library_list'),
    importDialog: () => invoke('library_import_dialog'),
    importPaths: (paths) => invoke('library_import', { paths }),
    addFolder: () => invoke('library_add_folder'),
    removeFolder: (dir) => invoke('library_remove_folder', { dir }),
    remove: (id) => invoke('library_remove', { id }),
    rescan: () => invoke('library_rescan'),
    chooseDir: () => invoke('library_choose_dir')
  },

  spotify: {
    usage: () => invoke('sp_usage'),
    likedMany: (ids) => invoke('sp_liked_many', { ids }),
    status: () => invoke('sp_status'),
    login: () => invoke('sp_login'),
    logout: () => invoke('sp_logout'),
    saved: (cursor) => savedPages.get('', cursor, (c) => invoke('sp_saved', { cursor: c })),
    playlists: () => invoke('sp_playlists'),
    playlist: (id, cursor) => playlistPages.get(id, cursor, (c) => invoke('sp_playlist', { id, cursor: c })),
    search: (q, cursor) => invoke('sp_search', { q, cursor }),
    devices: () => invoke('sp_devices'),
    play: (deviceId, uris, positionMs = 0) => invoke('sp_play', { deviceId, uris, positionMs }),
    resume: (deviceId) => invoke('sp_resume', { deviceId }),
    playContext: (deviceId, contextUri, shuffle, offset) => invoke('sp_play_context', { deviceId, contextUri, shuffle, offset }),
    skip: (forward, deviceId) => invoke('sp_skip', { forward, deviceId }),
    pause: (deviceId) => invoke('sp_pause', { deviceId }),
    playingHere: (playing, deviceId) => invoke('sp_playing_here', { playing, deviceId }),
    seek: (ms, deviceId) => invoke('sp_seek', { ms: Math.max(0, Math.round(ms)), deviceId }),
    volume: (percent, deviceId) => invoke('sp_volume', { percent: Math.round(percent), deviceId }),
    state: () => invoke('sp_state'),
    token: () => invoke('sp_token'),
    artist: (id) => cached(`sp:${id}`, () => invoke('sp_artist', { id }), SPOTIFY_PAGE_TTL),
    artistReleases: (id, group, offset) => invoke('sp_artist_releases', { id, group, offset }),
    album: (id, cursor) => cached(`spa:${id}:${cursor ?? ''}`, () => invoke('sp_album', { id, cursor }), SPOTIFY_PAGE_TTL),
    moreLike: (artistIds) => invoke('sp_more_like', { artistIds })
  },

  soundcloud: {
    status: () => invoke('sc_status'),
    login: () => invoke('sc_login'),
    logout: () => invoke('sc_logout'),
    likes: (cursor) => invoke('sc_likes', { cursor }),
    mine: (cursor) => invoke('sc_mine', { cursor }),
    playlists: () => invoke('sc_playlists'),
    playlist: (urn, cursor) => invoke('sc_playlist', { urn, cursor }),
    search: (q, cursor) => invoke('sc_search', { q, cursor }),
    saveOriginal: (track) => invoke('sc_save_original', { track }),
    useInvite: (relay, key) => invoke('sc_relay_set', { relay, key }),
    removeInvite: () => invoke('sc_relay_clear'),
    createInvite: (name) => invoke('sc_create_invite', { name }),
    useWebToken: (token) => invoke('sc_web_token', { token }),
    artist: (urn) => cached(`sc:${urn}`, () => invoke('sc_artist', { urn })),
    related: (urn) => invoke('sc_related', { urn }),
    artistTracks: (urn, cursor) => invoke('sc_artist_tracks', { urn, cursor }),
    artistLikes: (urn, cursor) => invoke('sc_artist_likes', { urn, cursor }),
    albumOf: (urn, artist) => invoke('sc_album_of', { urn, artist }),
    artistReposts: (urn, cursor) => invoke('sc_artist_reposts', { urn, cursor })
  },

  history: {
    list: () => invoke('history_list'),
    add: (track) => invoke('history_add', { track }),
    remove: (playedAt) => invoke('history_remove', { playedAt }),
    clear: () => invoke('history_clear')
  },

  resume: {
    get: () => invoke('resume_get'),
    set: (resume) => invoke('resume_set', { resume })
  },
  stats: {
    get: () => invoke('stats_get'),
    add: (source, secs) => invoke('stats_add', { source, secs }),
    reset: () => invoke('stats_reset')
  },

  playlists: {
    add: (source, id, tracks) => invoke('playlist_add', { source, id, tracks }).finally(() => playlistPages.forget(id))
  },

  likes: {
    status: (source, id) => invoke('like_status', { source, id }),
    set: (source, id, liked) => invoke('like_set', { source, id, liked }).finally(() => source === 'spotify' && savedPages.forget(''))
  },

  media: {
    update: (now) => invoke('media_update', { now })
  },

  discord: {
    set: (activity) => invoke('discord_set', { activity }),
    status: () => invoke('discord_status')
  },

  genres: {
    artistTags: (source, id, name, link) => invoke('genres_artist_tags', { source, id, name, link: link || null }),
    tagArtists: (tag) => invoke('genres_tag_artists', { tag }),
    open: (mbid, name) => invoke('genres_open', { mbid, name }),
    tagAlbums: (tag) => invoke('genres_tag_albums', { tag }),
    tagSongs: (tag) => invoke('genres_tag_songs', { tag }),
    all: () => invoke('genres_all'),
    mine: () => invoke('genres_mine')
  },

  window: {
    theme: (dark, background, text) => invoke('window_theme', { dark, background, text }),
    zoom: (scale) => invoke('window_zoom', { scale })
  },

  update: {
    check: () => invoke('update_check'),
    install: () => invoke('update_install')
  },

  radar: {
    get: (check = false) => invoke('radar_get', { check }),
    seen: () => invoke('radar_seen'),
    refresh: () => invoke('radar_refresh'),
    checkSpotify: () => invoke('radar_check_spotify')
  },

  follows: {
    status: (source, id) => invoke('follow_status', { source, id }),
    set: (source, id, follow) => invoke('follow_set', { source, id, follow }),
    list: (source) => invoke('followed_artists', { source })
  },

  mixes: {
    list: () => invoke('mix_list'),
    get: (id) => invoke('mix_get', { id }),
    create: (name) => invoke('mix_create', { name }),
    rename: (id, name) => invoke('mix_rename', { id, name }),
    remove: (id) => invoke('mix_delete', { id }),
    add: (id, tracks) => invoke('mix_add', { id, tracks }),
    removeTracks: (id, trackIds) => invoke('mix_remove', { id, trackIds }),
    move: (id, from, to) => invoke('mix_move', { id, from, to })
  },

  group: {
    takeLink: () => invoke('group_take_link'),
    hostLocal: (port) => invoke('group_host_local', { port }),
    setContext: (ctx) => invoke('group_set_context', { ctx })
  },

  engine: {
    play: (req) => invoke('engine_play', { req }),
    pause: () => invoke('engine_pause'),
    resume: () => invoke('engine_resume'),
    stop: () => invoke('engine_stop'),
    seek: (secs) => invoke('engine_seek', { secs }),
    volume: (volume) => invoke('engine_volume', { volume }),
    status: () => invoke('engine_status'),
    devices: () => invoke('engine_devices')
  }
};
