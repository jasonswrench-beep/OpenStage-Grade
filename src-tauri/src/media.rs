// SPDX-License-Identifier: Apache-2.0
//! Audio and video work. In an unlocked course the window plays the copy in the course folder directly. In a locked course the file
//! is unsealed into memory once and served to the window's player through the app's own `osgmedia` scheme, which never leaves the
//! app (it is not a network address) and is never written to disk. The player asks for byte ranges as it seeks, so the handler answers
//! Range requests, a few megabytes at a time.

use std::sync::Arc;

/// The most one response carries when the player asks for "everything from here on". Players ask again for the rest.
pub const CHUNK: usize = 4 * 1024 * 1024;

/// The media types the built-in player is offered for, by extension. What actually plays is up to the window's player: MP3, AAC (M4A),
/// WAV, Ogg and Opus audio, and H.264 MP4 and WebM video play on Windows; other codecs inside a .mov or .mp4 may not.
pub fn mime_of(ext: &str) -> Option<&'static str> {
    Some(match ext.to_lowercase().as_str() {
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        _ => return None,
    })
}

/// The one media file held unsealed in memory for a locked course, under a random token the window's address carries.
pub struct Held {
    pub token: String,
    pub mime: String,
    pub bytes: Arc<Vec<u8>>,
}

/// A random token for the address: 128 bits from the system's randomness, as hex.
pub fn token() -> String {
    crate::crypto::random::<16>().iter().map(|b| format!("{b:02x}")).collect()
}

/// The answer to one request: status, headers and body.
#[derive(Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

fn reply(status: u16, headers: Vec<(&'static str, String)>, body: Vec<u8>) -> Reply {
    Reply { status, headers, body }
}

/// Answers a request for `path` (the token, with or without a leading slash) with an optional Range header.
pub fn respond(held: Option<&Held>, path: &str, range: Option<&str>) -> Reply {
    let want = path.trim_start_matches('/');
    let Some(h) = held.filter(|h| !want.is_empty() && h.token == want) else {
        return reply(404, vec![("Content-Type", "text/plain".into())], b"Not found".to_vec());
    };
    let len = h.bytes.len();
    let base = |extra: Vec<(&'static str, String)>| {
        let mut v = vec![("Content-Type", h.mime.clone()), ("Accept-Ranges", "bytes".into()), ("Cache-Control", "no-store".into())];
        v.extend(extra);
        v
    };
    let Some(spec) = range.map(str::trim).filter(|r| !r.is_empty()) else {
        let end = len.min(CHUNK);
        if end == len {
            return reply(200, base(vec![("Content-Length", len.to_string())]), h.bytes.to_vec());
        }
        // A plain request for a large file gets the first chunk as a partial reply, so the player switches to ranges.
        return reply(206, base(vec![("Content-Range", format!("bytes 0-{}/{len}", end - 1)), ("Content-Length", end.to_string())]), h.bytes[..end].to_vec());
    };
    let unsatisfiable = || reply(416, base(vec![("Content-Range", format!("bytes */{len}"))]), Vec::new());
    let Some(set) = spec.strip_prefix("bytes=") else { return unsatisfiable() };
    // Only the first range of a set is answered; players ask for one at a time.
    let first = set.split(',').next().unwrap_or("").trim();
    let Some((a, b)) = first.split_once('-') else { return unsatisfiable() };
    let (start, end_incl) = match (a.trim(), b.trim()) {
        ("", "") => return unsatisfiable(),
        ("", n) => {
            let Ok(n) = n.parse::<usize>() else { return unsatisfiable() };
            if n == 0 || len == 0 {
                return unsatisfiable();
            }
            (len.saturating_sub(n), len - 1)
        }
        (s, e) => {
            let Ok(s) = s.parse::<usize>() else { return unsatisfiable() };
            if s >= len {
                return unsatisfiable();
            }
            let e = if e.is_empty() {
                (s + CHUNK).min(len) - 1
            } else {
                match e.parse::<usize>() {
                    Ok(e) if e >= s => e.min(len - 1),
                    _ => return unsatisfiable(),
                }
            };
            (s, e)
        }
    };
    let body = h.bytes[start..=end_incl].to_vec();
    reply(206, base(vec![("Content-Range", format!("bytes {start}-{end_incl}/{len}")), ("Content-Length", body.len().to_string())]), body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(n: usize) -> Held {
        Held { token: "abc".into(), mime: "video/mp4".into(), bytes: Arc::new((0..n).map(|i| (i % 251) as u8).collect()) }
    }
    fn header<'a>(r: &'a Reply, k: &str) -> Option<&'a str> {
        r.headers.iter().find(|h| h.0 == k).map(|h| h.1.as_str())
    }

    #[test]
    fn only_the_held_token_is_served() {
        let h = held(10);
        assert_eq!(respond(Some(&h), "/nope", None).status, 404);
        assert_eq!(respond(Some(&h), "/", None).status, 404);
        assert_eq!(respond(None, "/abc", None).status, 404);
        let r = respond(Some(&h), "/abc", None);
        assert_eq!((r.status, r.body.len()), (200, 10));
        assert_eq!(header(&r, "Content-Type"), Some("video/mp4"));
        assert_eq!(header(&r, "Cache-Control"), Some("no-store"));
    }

    #[test]
    fn ranges_as_players_ask_for_them() {
        let h = held(100);
        let r = respond(Some(&h), "abc", Some("bytes=10-19"));
        assert_eq!((r.status, header(&r, "Content-Range")), (206, Some("bytes 10-19/100")));
        assert_eq!(r.body, h.bytes[10..20].to_vec());
        let r = respond(Some(&h), "abc", Some("bytes=90-"));
        assert_eq!((header(&r, "Content-Range"), r.body.len()), (Some("bytes 90-99/100"), 10));
        let r = respond(Some(&h), "abc", Some("bytes=-5"));
        assert_eq!(header(&r, "Content-Range"), Some("bytes 95-99/100"));
        let r = respond(Some(&h), "abc", Some("bytes=95-500"));
        assert_eq!(header(&r, "Content-Range"), Some("bytes 95-99/100"));
        for bad in ["bytes=100-", "bytes=5-2", "bytes=-0", "items=0-1", "bytes=x-"] {
            let r = respond(Some(&h), "abc", Some(bad));
            assert_eq!((r.status, header(&r, "Content-Range")), (416, Some("bytes */100")), "{bad}");
        }
    }

    #[test]
    fn large_files_come_a_chunk_at_a_time() {
        let h = held(CHUNK * 2 + 7);
        let r = respond(Some(&h), "abc", None);
        assert_eq!((r.status, r.body.len()), (206, CHUNK));
        let r = respond(Some(&h), "abc", Some("bytes=0-"));
        assert_eq!(header(&r, "Content-Range"), Some(format!("bytes 0-{}/{}", CHUNK - 1, CHUNK * 2 + 7).as_str()));
        let r = respond(Some(&h), "abc", Some(&format!("bytes={}-", CHUNK * 2)));
        assert_eq!(r.body.len(), 7);
    }

    #[test]
    fn media_types() {
        assert_eq!(mime_of("MP3"), Some("audio/mpeg"));
        assert_eq!(mime_of("m4a"), Some("audio/mp4"));
        assert_eq!(mime_of("mp4"), Some("video/mp4"));
        assert_eq!(mime_of("docx"), None);
        assert_eq!(token().len(), 32);
        assert_ne!(token(), token());
    }
}
