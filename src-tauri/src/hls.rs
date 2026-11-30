//! Minimal HLS support for SoundCloud's AAC streams (std-only, unit-tested).
//!
//! SoundCloud serves `hls_aac_160_url` as an HLS playlist. Depending on the packaging, segments are
//! fragmented MP4 (with an `#EXT-X-MAP` init segment), MPEG-TS, or raw ADTS. We download the whole
//! track (a 4-minute track at 160 kbps is ~5 MB) and hand symphonia one contiguous stream:
//!   fMP4 -> init + segments concatenated (a valid fragmented MP4 file)
//!   TS   -> AAC elementary stream extracted from the PES packets (ADTS frames)
//!   ADTS -> concatenated as-is

#[derive(Debug, PartialEq)]
pub enum Playlist {
    /// Variant streams: (bandwidth, absolute url)
    Master(Vec<(u64, String)>),
    Media(MediaPlaylist),
}

#[derive(Debug, PartialEq, Default)]
pub struct MediaPlaylist {
    pub init: Option<String>,
    pub segments: Vec<String>,
    pub encrypted: bool,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Packaging {
    Fmp4,
    Ts,
    Adts,
    Mp3,
}

impl MediaPlaylist {
    pub fn packaging(&self) -> Packaging {
        if self.init.is_some() {
            return Packaging::Fmp4;
        }
        let first =
            self.segments.first().map(|s| s.split('?').next().unwrap_or("").to_ascii_lowercase()).unwrap_or_default();
        if first.ends_with(".ts") {
            Packaging::Ts
        } else if first.ends_with(".aac") {
            Packaging::Adts
        } else if first.ends_with(".mp3") {
            Packaging::Mp3
        } else if first.ends_with(".m4s") || first.ends_with(".mp4") || first.ends_with(".m4a") {
            Packaging::Fmp4
        } else {
            Packaging::Ts // most common default; content is sniffed again in `detect`
        }
    }
}

/// Sniffs segment bytes when the URL doesn't say what they are.
pub fn detect(data: &[u8]) -> Option<Packaging> {
    if data.len() >= 188 * 2 && data[0] == 0x47 && data[188] == 0x47 {
        return Some(Packaging::Ts);
    }
    if data.len() >= 8 && (&data[4..8] == b"ftyp" || &data[4..8] == b"styp" || &data[4..8] == b"moof") {
        return Some(Packaging::Fmp4);
    }
    if data.len() >= 2 && data[0] == 0xFF && (data[1] & 0xF6) == 0xF0 {
        return Some(Packaging::Adts);
    }
    if data.len() >= 3 && &data[0..3] == b"ID3" {
        return Some(Packaging::Mp3);
    }
    None
}

pub fn resolve(base: &str, reference: &str) -> String {
    if reference.starts_with("http://") || reference.starts_with("https://") {
        return reference.to_string();
    }
    let base_no_query = base.split(['?', '#']).next().unwrap_or(base);
    if let Some(rest) = reference.strip_prefix("//") {
        let scheme = base_no_query.split("://").next().unwrap_or("https");
        return format!("{scheme}://{rest}");
    }
    if reference.starts_with('/') {
        // scheme://host + absolute path
        if let Some(idx) = base_no_query.find("://") {
            let after = &base_no_query[idx + 3..];
            let host_end = after.find('/').map(|i| idx + 3 + i).unwrap_or(base_no_query.len());
            return format!("{}{}", &base_no_query[..host_end], reference);
        }
        return reference.to_string();
    }
    match base_no_query.rfind('/') {
        Some(i) => format!("{}{}", &base_no_query[..=i], reference),
        None => reference.to_string(),
    }
}

fn attr<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    // Parses KEY=VALUE or KEY="VALUE" from an attribute list.
    let mut rest = line;
    while let Some(pos) = rest.find(name) {
        let before_ok = pos == 0 || matches!(rest.as_bytes()[pos - 1], b',' | b':' | b' ');
        let after = &rest[pos + name.len()..];
        if before_ok && after.starts_with('=') {
            let v = &after[1..];
            return Some(if let Some(q) = v.strip_prefix('"') {
                &q[..q.find('"').unwrap_or(q.len())]
            } else {
                &v[..v.find(',').unwrap_or(v.len())]
            });
        }
        rest = &rest[pos + name.len()..];
    }
    None
}

pub fn parse(text: &str, base_url: &str) -> Result<Playlist, String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next() != Some("#EXTM3U") {
        return Err("Not an HLS playlist".into());
    }
    let mut variants = Vec::new();
    let mut media = MediaPlaylist::default();
    let mut pending_bw: Option<u64> = None;

    for line in lines {
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            pending_bw = Some(attr(rest, "BANDWIDTH").and_then(|v| v.parse().ok()).unwrap_or(0));
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = attr(rest, "URI") {
                media.init = Some(resolve(base_url, uri));
            }
        } else if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            if attr(rest, "METHOD").map(|m| m != "NONE").unwrap_or(false) {
                media.encrypted = true;
            }
        } else if line.starts_with('#') {
            continue;
        } else if let Some(bw) = pending_bw.take() {
            variants.push((bw, resolve(base_url, line)));
        } else {
            media.segments.push(resolve(base_url, line));
        }
    }

    if !variants.is_empty() {
        variants.sort_by(|a, b| b.0.cmp(&a.0)); // best first
        return Ok(Playlist::Master(variants));
    }
    if media.segments.is_empty() {
        return Err("HLS playlist has no segments".into());
    }
    Ok(Playlist::Media(media))
}

/// Extracts the first audio elementary stream (AAC/ADTS or MPEG audio) from MPEG-TS data.
pub fn ts_extract_audio(data: &[u8], state: &mut TsState) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    // resync to first sync byte
    while i < data.len() && data[i] != 0x47 {
        i += 1;
    }
    while i + 188 <= data.len() {
        let p = &data[i..i + 188];
        i += 188;
        if p[0] != 0x47 {
            continue;
        }
        let pusi = p[1] & 0x40 != 0;
        let pid = ((p[1] as u16 & 0x1F) << 8) | p[2] as u16;
        let afc = (p[3] >> 4) & 0x3;
        let mut off = 4usize;
        if afc == 2 || afc == 0 {
            continue; // no payload
        }
        if afc == 3 {
            off += 1 + p[4] as usize;
        }
        if off >= 188 {
            continue;
        }
        let payload = &p[off..];

        if pid == 0 {
            // PAT
            if let Some(sec) = psi_section(payload, pusi) {
                // entries start at 8, end before CRC (4 bytes)
                let len = section_len(sec);
                let mut j = 8;
                while j + 4 <= len.saturating_sub(4) + 3 && j + 4 <= sec.len() {
                    let program = ((sec[j] as u16) << 8) | sec[j + 1] as u16;
                    let pmt = ((sec[j + 2] as u16 & 0x1F) << 8) | sec[j + 3] as u16;
                    if program != 0 {
                        state.pmt_pid = Some(pmt);
                        break;
                    }
                    j += 4;
                }
            }
        } else if Some(pid) == state.pmt_pid {
            if let Some(sec) = psi_section(payload, pusi) {
                let len = section_len(sec);
                if sec.len() >= 12 {
                    let prog_info_len = (((sec[10] as usize) & 0x0F) << 8) | sec[11] as usize;
                    let mut j = 12 + prog_info_len;
                    let end = (3 + len).saturating_sub(4).min(sec.len());
                    while j + 5 <= end {
                        let stype = sec[j];
                        let epid = ((sec[j + 1] as u16 & 0x1F) << 8) | sec[j + 2] as u16;
                        let es_info = (((sec[j + 3] as usize) & 0x0F) << 8) | sec[j + 4] as usize;
                        // 0x0F = AAC ADTS, 0x11 = AAC LATM, 0x03/0x04 = MPEG audio
                        if matches!(stype, 0x0F | 0x03 | 0x04) && state.audio_pid.is_none() {
                            state.audio_pid = Some(epid);
                        }
                        j += 5 + es_info;
                    }
                }
            }
        } else if Some(pid) == state.audio_pid {
            if pusi {
                // PES header: 00 00 01 stream_id len(2) flags(2) header_len(1)
                if payload.len() >= 9 && payload[0] == 0 && payload[1] == 0 && payload[2] == 1 {
                    let hdr = 9 + payload[8] as usize;
                    if hdr <= payload.len() {
                        out.extend_from_slice(&payload[hdr..]);
                    }
                }
            } else {
                out.extend_from_slice(payload);
            }
        }
    }
    out
}

#[derive(Default, Debug)]
pub struct TsState {
    pmt_pid: Option<u16>,
    audio_pid: Option<u16>,
}

fn psi_section(payload: &[u8], pusi: bool) -> Option<&[u8]> {
    if !pusi || payload.is_empty() {
        return None;
    }
    let ptr = payload[0] as usize;
    payload.get(1 + ptr..)
}

fn section_len(sec: &[u8]) -> usize {
    if sec.len() < 3 {
        return 0;
    }
    (((sec[1] as usize) & 0x0F) << 8) | sec[2] as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_urls() {
        let base = "https://cdn.example.com/a/b/playlist.m3u8?sig=1";
        assert_eq!(resolve(base, "seg1.ts"), "https://cdn.example.com/a/b/seg1.ts");
        assert_eq!(resolve(base, "/x/seg.ts?t=2"), "https://cdn.example.com/x/seg.ts?t=2");
        assert_eq!(resolve(base, "https://other/s.ts"), "https://other/s.ts");
        assert_eq!(resolve(base, "//other/s.ts"), "https://other/s.ts");
    }

    #[test]
    fn parses_fmp4_media_playlist() {
        let text = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:10\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:10.0,\nseg-1.m4s\n#EXTINF:10.0,\nseg-2.m4s\n#EXT-X-ENDLIST\n";
        let p = parse(text, "https://h/t/aac_160k/playlist.m3u8?x=1").unwrap();
        match p {
            Playlist::Media(m) => {
                assert_eq!(m.init.as_deref(), Some("https://h/t/aac_160k/init.mp4"));
                assert_eq!(m.segments.len(), 2);
                assert_eq!(m.packaging(), Packaging::Fmp4);
                assert!(!m.encrypted);
            }
            _ => panic!("expected media playlist"),
        }
    }

    #[test]
    fn parses_master_and_detects_encryption() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=96000,CODECS=\"mp4a.40.2\"\nlow.m3u8\n#EXT-X-STREAM-INF:CODECS=\"mp4a.40.2\",BANDWIDTH=160000\nhigh.m3u8\n";
        match parse(master, "https://h/m.m3u8").unwrap() {
            Playlist::Master(v) => assert_eq!(v[0], (160000, "https://h/high.m3u8".into())),
            _ => panic!(),
        }
        let enc = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:5,\na.ts\n";
        match parse(enc, "https://h/p.m3u8").unwrap() {
            Playlist::Media(m) => {
                assert!(m.encrypted);
                assert_eq!(m.packaging(), Packaging::Ts);
            }
            _ => panic!(),
        }
        assert!(parse("garbage", "x").is_err());
    }

    fn ts_packet(pid: u16, pusi: bool, payload: &[u8]) -> Vec<u8> {
        let mut p = vec![0x47, ((pusi as u8) << 6) | ((pid >> 8) as u8 & 0x1F), pid as u8];
        let room = 184;
        if payload.len() < room {
            // adaptation field stuffing
            let stuff = room - payload.len() - 1;
            p.push(0x30);
            p.push(stuff as u8);
            if stuff > 0 {
                p.push(0x00);
                p.extend(std::iter::repeat(0xFF).take(stuff - 1));
            }
        } else {
            p.push(0x10);
        }
        p.extend_from_slice(payload);
        assert_eq!(p.len(), 188);
        p
    }

    #[test]
    fn extracts_adts_from_ts() {
        // PAT -> program 1 at PMT pid 0x100
        let pat = [0x00, 0x00, 0xB0, 0x0D, 0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01, 0xE1, 0x00, 0, 0, 0, 0];
        // PMT: section_length 0x12, PCR pid, no program info, one ES: type 0x0F pid 0x101
        let pmt = [
            0x00, 0x02, 0xB0, 0x12, 0x00, 0x01, 0xC1, 0x00, 0x00, 0xE1, 0x01, 0xF0, 0x00, 0x0F, 0xE1, 0x01, 0xF0, 0x00,
            0, 0, 0, 0,
        ];
        let adts1 = [0xFF, 0xF1, 0x50, 0x80, 0x01, 0x1F, 0xFC, 0xAA, 0xBB];
        let mut pes = vec![0x00, 0x00, 0x01, 0xC0, 0x00, 0x00, 0x80, 0x80, 0x05, 1, 2, 3, 4, 5];
        pes.extend_from_slice(&adts1);
        let cont = [0xCC; 184];

        let mut data = Vec::new();
        data.extend(ts_packet(0, true, &pat));
        data.extend(ts_packet(0x100, true, &pmt));
        data.extend(ts_packet(0x101, true, &pes));
        data.extend(ts_packet(0x101, false, &cont));
        data.extend(ts_packet(0x1FFF, false, &[0xFF; 184])); // null packet, ignored

        let mut st = TsState::default();
        let es = ts_extract_audio(&data, &mut st);
        assert_eq!(&es[..adts1.len()], &adts1);
        assert_eq!(es.len(), adts1.len() + 184);
        assert_eq!(detect(&data), Some(Packaging::Ts));
        assert_eq!(detect(&adts1), Some(Packaging::Adts));
    }
}
