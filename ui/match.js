// Finding the same song on another service (Spotify ↔ SoundCloud ↔ your library).
//
// SoundCloud is full of near-misses: sped-up and slowed edits, nightcore, remixes, covers, fan
// re-uploads titled "Artist - Song (Official Audio)", label channels whose name isn't the artist.
// So a candidate scores on title, artist, length and ISRC, and loses heavily for being a different
// version of the song than the one asked for.

export const norm = (s) =>
  String(s || '')
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[̀-ͯ]/g, '')
    .replace(/[’`]/g, "'")
    .replace(/\((feat|ft|with)\.?\s[^)]*\)|\[(feat|ft|with)\.?\s[^\]]*\]|\s(feat|ft)\.?\s.*$/g, '')
    .replace(/\s-\s.*(remaster|version).*$/g, '')
    .replace(/[^a-z0-9]+/g, ' ')
    .trim();

// Words that make it a different recording from the one asked for.
const VARIANTS = [
  ['remix', /\b(remix|rmx|re-?work|refix)\b/],
  ['sped', /\b(sped|speed)\s?up\b|\bspeedup\b|\bnightcore\b/],
  ['slowed', /\bslowed\b|\breverb\b|\bchopped\b|\bscrewed\b/],
  ['cover', /\bcover\b/],
  ['live', /\blive\b(?!\s?(forever|your|my|it|and|in|the|a)\b)|\(live/],
  ['acoustic', /\bacoustic\b|\bunplugged\b/],
  ['instrumental', /\binstrumental\b|\binst\b|\btype beat\b|\bkaraoke\b/],
  ['acapella', /\ba\s?capp?ella\b/],
  ['bootleg', /\bbootleg\b|\bmash\s?up\b|\bflip\b|\bvip\b/],
  ['8d', /\b8d\b|\bbass\s?boost(ed)?\b/],
  ['extended', /\bextended\b|\bclub mix\b|\bdub mix\b/],
  ['loop', /\bloop\b|\bsnippet\b|\bpreview\b/]
];
const variantsOf = (s) => {
  const l = String(s || '').toLowerCase();
  return new Set(VARIANTS.filter(([, re]) => re.test(l)).map(([k]) => k));
};

// Packaging that SoundCloud uploads add to titles.
const NOISE =
  /[([](official\s*(music\s*)?(audio|video|visuali[sz]er|lyric video)?|lyrics?( video)?|audio|hq|hd|explicit|clean|free\s*(dl|download)|out now|prod\.?[^)\]]*|produced by[^)\]]*)[)\]]/gi;
const stripNoise = (s) => String(s || '').replace(NOISE, ' ').replace(/\s+/g, ' ').trim();

const splitArtists = (a) =>
  String(a || '')
    .split(/,|&|\s+x\s+|\s+and\s+|\s+feat\.?\s+|\s+ft\.?\s+|\s+with\s+/i)
    .map(norm)
    .filter((x) => x.length > 1);

/**
 * What a track is, as plainly as possible: its title without packaging, and every artist it
 * credits. A SoundCloud upload titled "Artist - Song" by a label channel becomes {Song, [Artist]}.
 */
export function describe(t) {
  let title = stripNoise(t.title);
  const artists = new Set([...splitArtists(t.artist), ...splitArtists(t.pubArtist)]);
  for (const a of t.artists || []) if (a?.name) splitArtists(a.name).forEach((x) => artists.add(x));
  let main = splitArtists(t.pubArtist)[0] || '';
  const dash = title.match(/^(.{1,80}?)\s+[-–—]\s+(.+)$/);
  if (dash && t.source !== 'spotify') {
    const left = splitArtists(dash[1]);
    // "Artist - Song": the left side names an artist (credited, or simply not part of the song title).
    if (left.some((x) => artists.has(x)) || !artists.size || t.source === 'soundcloud') {
      left.forEach((x) => artists.add(x));
      main ||= left[0] || '';
      title = dash[2];
    }
  }
  main ||= splitArtists(t.artist)[0] || [...artists][0] || '';
  return { title: norm(title), artists: [...artists], main, variants: variantsOf(t.title), isrc: t.isrc || '' };
}

/** The search text to find `t` elsewhere: main artist and title. */
export function queryFor(t) {
  const d = describe(t);
  return `${d.main} ${d.title}`.trim();
}

/**
 * How likely `c` is the same recording as `want`: 100 = same ISRC, 6 and up = a match. Different
 * ISRCs prove nothing (a single and its album version often have their own), so they just don't help.
 */
export function matchScore(want, c) {
  const w = typeof want.title === 'string' && want.variants ? want : describe(want);
  const d = describe(c);
  if (w.isrc && w.isrc === d.isrc) return 100;
  let score = 0;
  if (w.title && d.title) {
    if (w.title === d.title) score += 4;
    else {
      const [s, l] = w.title.length < d.title.length ? [w.title, d.title] : [d.title, w.title];
      if (l.includes(s) && s.length >= l.length * 0.5) score += 2;
      else return -10; // a different song
    }
  }
  const credited = norm(`${c.artist} ${c.pubArtist || ''} ${c.title}`);
  if (w.artists.some((a) => d.artists.includes(a) || ` ${credited} `.includes(` ${a} `))) score += 3;
  const dw = want.durationMs || 0, dc = c.durationMs || 0;
  if (dw && dc) {
    const off = Math.abs(dw - dc);
    if (off <= 3000) score += 2;
    else if (off <= 10000) score += 1;
    else if (off > 30000) score -= 3;
  }
  for (const v of d.variants) if (!w.variants.has(v)) score -= 5;
  for (const v of w.variants) if (!d.variants.has(v)) score -= 3;
  return score;
}

export const GOOD = 6;

/**
 * Candidates that pass, best first. Ties go to the more-played upload (the official one, usually).
 * `skip`: ids already turned down.
 */
export function rank(want, candidates, skip = new Set()) {
  const w = describe(want);
  return candidates
    .filter((c) => c && !skip.has(c.id) && c.id !== want.id)
    .map((c) => ({ c, s: matchScore({ ...w, durationMs: want.durationMs }, c) + Math.log10((c.plays || 0) + 1) / 20 }))
    .filter((x) => x.s >= GOOD)
    .sort((a, b) => b.s - a.s)
    .map((x) => x.c);
}

export const SURE = 9;

/**
 * Strictly the same recording, for switching on its own without asking: the same ISRC; or, when
 * the ISRCs aren't both known, the exact same title and artist, a length within 3 seconds, and no
 * sign of being another version (remix, sped up, live…). Two different ISRCs never pass, even
 * though they're sometimes the same audio: a remaster, a clean edit or a re-recording all get
 * their own ISRC too.
 */
export function sameRecording(want, c) {
  if (!want || !c) return false;
  if (want.isrc && c.isrc) return want.isrc === c.isrc;
  return matchScore(want, c) >= SURE;
}
