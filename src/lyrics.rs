use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;

const UA: &str = "FloatingLyrics/0.1 (local desktop app)";

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub at: Duration,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<Line>,
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn line_at(&self, pos: Duration) -> Option<(Option<&str>, &str, Option<&str>)> {
        if self.lines.is_empty() {
            return None;
        }
        let idx = self.lines.partition_point(|l| l.at <= pos);
        if idx == 0 {
            return None;
        }
        let i = idx - 1;
        Some((
            (i > 0).then(|| self.lines[i - 1].text.as_str()),
            self.lines[i].text.as_str(),
            self.lines.get(i + 1).map(|l| l.text.as_str()),
        ))
    }
}

pub fn parse_time(tag: &str) -> Option<Duration> {
    let (m, rest) = tag.split_once(':')?;
    let minutes: u64 = m.trim().parse().ok()?;
    let seconds: f64 = rest.trim().parse().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some(Duration::from_millis(
        minutes * 60_000 + (seconds * 1000.0).round() as u64,
    ))
}

pub fn parse_lrc(src: &str) -> Lyrics {
    let mut offset_ms: i64 = 0;
    for line in src.lines() {
        if let Some(rest) = line.trim_start().strip_prefix('[') {
            if let Some(end) = rest.find(']') {
                if let Some(v) = rest[..end].strip_prefix("offset:") {
                    offset_ms = v.trim().parse().unwrap_or(0);
                }
            }
        }
    }

    let mut out = Vec::new();
    for line in src.lines() {
        let mut rest = line.trim_start();
        let mut times = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            rest = &stripped[end + 1..];
            if let Some(t) = parse_time(tag) {
                times.push(t);
            }
        }
        let text = rest.trim();
        if times.is_empty() || text.is_empty() {
            continue;
        }
        for t in times {
            let ms = (t.as_millis() as i64 + offset_ms).max(0) as u64;
            out.push(Line {
                at: Duration::from_millis(ms),
                text: text.to_string(),
            });
        }
    }
    out.sort_by_key(|l| l.at);
    Lyrics { lines: out }
}

const NOISE: &[&str] = &[
    "official",
    "lyrics",
    "lyric",
    "audio",
    "video",
    "m/v",
    "mv",
    "4k",
    "8k",
    "hd",
    "hq",
    "remaster",
    "visualizer",
    "performance",
    "live",
];

fn strip_noise_brackets(s: &str) -> String {
    let mut out = String::new();
    let mut buf = String::new();
    let mut depth = 0u8;
    for ch in s.chars() {
        match ch {
            '(' | '[' => {
                depth += 1;
                buf.clear();
            }
            ')' | ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let lower = buf.to_lowercase();
                    if !NOISE.iter().any(|n| lower.contains(n)) {
                        out.push(' ');
                        out.push_str(&buf);
                        out.push(' ');
                    }
                }
            }
            _ if depth > 0 => buf.push(ch),
            _ => out.push(ch),
        }
    }
    out
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn clean_title(raw: &str) -> (String, Option<String>) {
    let mut s = raw.trim().to_string();
    for suffix in [" - youtube music", " - youtube", " | youtube"] {
        if s.to_lowercase().ends_with(suffix) {
            s.truncate(s.len() - suffix.len());
        }
    }
    s = strip_noise_brackets(&s);

    let mut split = None;
    for sep in [" - ", " – ", " — "] {
        if let Some(i) = s.find(sep) {
            split = Some((i, i + sep.len()));
            break;
        }
    }

    let (artist, mut title) = match split {
        Some((i, after)) => (Some(s[..i].to_string()), s[after..].to_string()),
        None => (None, s),
    };

    let artist = artist.map(|a| {
        let a = a.trim().to_string();
        if a.to_lowercase().ends_with(" - topic") {
            a[..a.len() - 8].trim().to_string()
        } else {
            a
        }
    });

    title = squash(title.trim_matches(['-', '|', ' ']).trim());
    let artist = artist
        .map(|a| squash(&a))
        .filter(|a| !a.is_empty());

    if title.eq_ignore_ascii_case("topic") {
        if let Some(a) = artist {
            return (a, None);
        }
    }
    if title.is_empty() {
        title = squash(raw);
    }
    (title, artist)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub track_name: String,
    #[serde(default)]
    pub artist_name: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub synced_lyrics: Option<String>,
}

pub fn pick_best(records: &[Record], duration_s: Option<u64>) -> Option<Record> {
    let with_sync: Vec<&Record> = records
        .iter()
        .filter(|r| r.synced_lyrics.as_deref().is_some_and(|s| !s.is_empty()))
        .collect();
    match duration_s {
        None => with_sync.first().map(|r| (*r).clone()),
        Some(d) => with_sync
            .into_iter()
            .map(|r| ((r.duration - d as f64).abs(), r))
            .filter(|(diff, _)| *diff <= 5.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, r)| r.clone()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TrackKey {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_s: Option<u64>,
}

impl TrackKey {
    fn strkey(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.title,
            self.artist,
            self.album,
            self.duration_s.unwrap_or(0)
        )
    }
}

fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h
}

pub fn cache_path(key: &TrackKey) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("floating-lyrics")
        .join("cache")
        .join(format!("{:016x}.lrc", fnv1a(&key.strkey())))
}

fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(5)))
        .user_agent(UA)
        .build()
        .into()
}

fn request(agent: &ureq::Agent, url: &str) -> Option<(u16, String)> {
    let mut retried = false;
    loop {
        let resp = agent.get(url).call().ok()?;
        let status = resp.status().as_u16();
        if status == 429 && !retried {
            retried = true;
            let wait = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(2)
                .min(60);
            std::thread::sleep(Duration::from_secs(wait));
            continue;
        }
        let mut body = resp.into_body();
        let text = body.read_to_string().ok()?;
        return Some((status, text));
    }
}

fn store_cache(key: &TrackKey, lrc: &str) {
    let path = cache_path(key);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, lrc);
}

pub fn fetch_lyrics(key: &TrackKey) -> Option<Lyrics> {
    let path = cache_path(key);
    if let Ok(cached) = std::fs::read_to_string(&path) {
        let l = parse_lrc(&cached);
        if !l.is_empty() {
            return Some(l);
        }
    }

    let agent = agent();
    let mut url = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}",
        enc(&key.title),
        enc(&key.artist)
    );
    if !key.album.is_empty() {
        url.push_str(&format!("&album_name={}", enc(&key.album)));
    }
    if let Some(d) = key.duration_s {
        url.push_str(&format!("&duration={d}"));
    }

    if let Some((200, body)) = request(&agent, &url) {
        if let Ok(rec) = serde_json::from_str::<Record>(&body) {
            if let Some(lrc) = rec.synced_lyrics.filter(|s| !s.is_empty()) {
                store_cache(key, &lrc);
                return Some(parse_lrc(&lrc));
            }
        }
    }

    let q = if key.artist.is_empty() {
        key.title.clone()
    } else {
        format!("{} {}", key.title, key.artist)
    };
    let search = format!("https://lrclib.net/api/search?q={}", enc(&q));
    if let Some((200, body)) = request(&agent, &search) {
        if let Ok(recs) = serde_json::from_str::<Vec<Record>>(&body) {
            if let Some(best) = pick_best(&recs, key.duration_s) {
                if let Some(lrc) = best.synced_lyrics.filter(|s| !s.is_empty()) {
                    store_cache(key, &lrc);
                    return Some(parse_lrc(&lrc));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_centiseconds_and_millis() {
        let l = parse_lrc("[00:12.34] a\n[01:02.345] b\n");
        assert_eq!(l.lines[0].at, Duration::from_millis(12_340));
        assert_eq!(l.lines[1].at, Duration::from_millis(62_345));
    }

    #[test]
    fn multiple_tags_make_multiple_lines() {
        let l = parse_lrc("[00:01.00][00:03.00] chorus\n");
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[1].at, Duration::from_secs(3));
    }

    #[test]
    fn ignores_plain_text_and_metadata() {
        let l = parse_lrc("[ar: X]\nno timestamp here\n[00:05.00] real\n");
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.lines[0].text, "real");
    }

    #[test]
    fn applies_offset_tag() {
        let l = parse_lrc("[offset:-500]\n[00:10.00] late\n");
        assert_eq!(l.lines[0].at, Duration::from_millis(9_500));
    }

    #[test]
    fn line_at_returns_neighbours() {
        let l = parse_lrc("[00:01.00] one\n[00:02.00] two\n");
        let (p, c, n) = l.line_at(Duration::from_millis(2_500)).unwrap();
        assert_eq!((p, c, n), (Some("one"), "two", None));
    }

    #[test]
    fn parses_m_ss_format() {
        let l = parse_lrc("[1:05] one\n");
        assert_eq!(l.lines[0].at, Duration::from_secs(65));
    }

    #[test]
    fn strips_artist_title_and_noise() {
        assert_eq!(
            clean_title("Tulus - Hati-Hati di Jalan (Official Video)"),
            ("Hati-Hati di Jalan".into(), Some("Tulus".into()))
        );
        assert_eq!(
            clean_title("Great clouds roll over the hills - YouTube"),
            ("Great clouds roll over the hills".into(), None)
        );
        assert_eq!(
            clean_title("Nadin Amizah - Sorai [Official Lyric Video]"),
            ("Sorai".into(), Some("Nadin Amizah".into()))
        );
        assert_eq!(
            clean_title("Coldplay - Topic"),
            ("Coldplay".into(), None)
        );
        assert_eq!(
            clean_title("A - B (4K Remastered)"),
            ("B".into(), Some("A".into()))
        );
    }

    const RESULTS: &str = r#"[
     {"trackName":"A","artistName":"X","duration":200,"syncedLyrics":null},
     {"trackName":"A","artistName":"X","duration":201,"syncedLyrics":"[00:01.00] hi"},
     {"trackName":"A","artistName":"X","duration":260,"syncedLyrics":"[00:01.00] wrong"}
    ]"#;

    fn recs() -> Vec<Record> {
        serde_json::from_str(RESULTS).unwrap()
    }

    #[test]
    fn picks_closest_with_synced_lyrics() {
        let best = pick_best(&recs(), Some(202)).unwrap();
        assert_eq!(best.duration, 201.0);
    }

    #[test]
    fn rejects_far_duration_match() {
        assert!(pick_best(&recs(), Some(400)).is_none());
    }

    #[test]
    fn ignores_records_without_synced() {
        let best = pick_best(&recs(), None).unwrap();
        assert!(best.synced_lyrics.is_some());
    }

    #[test]
    fn cache_key_is_stable_and_distinct() {
        let a = TrackKey {
            title: "A".into(),
            artist: "B".into(),
            album: String::new(),
            duration_s: Some(200),
        };
        let mut b = a.clone();
        assert_eq!(cache_path(&a), cache_path(&b));
        b.duration_s = Some(201);
        assert_ne!(cache_path(&a), cache_path(&b));
    }
}
