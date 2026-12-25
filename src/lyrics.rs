use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

mod kugou;
mod ytmusic;

const UA: &str = "FloatingLyrics/0.1 (local desktop app)";

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// Waktu mulai kata (absolute, sudah termasuk offset).
    pub at: Duration,
    /// Waktu selesai kata dari provider (akhir nada), bila ada.
    pub end: Option<Duration>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub at: Duration,
    /// Waktu selesai baris dari provider (`<p end>`), bila ada.
    pub end: Option<Duration>,
    pub text: String,
    /// Kata-kata dengan timestamp (TTML/KPOE). Kosong = line-sync saja.
    pub words: Vec<Word>,
    /// Romanisasi resmi dari provider TTML (`ttm:role="x-roman"`), bila ada.
    /// Lebih akurat daripada transliterasi kamus untuk kanji.
    pub roman: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    /// Nama sumber lirik (mis. "Boidu", "AMLL", "LRCLIB", "File .lrc").
    pub source: String,
}

/// Hasil lookup lirik untuk satu lagu. `Missing` dan `Failed` sengaja
/// dibedakan supaya panel bisa menyarankan hal yang tepat.
#[derive(Debug)]
pub enum Lookup {
    Loading,
    Found(Lyrics),
    Missing,
    Failed,
}

pub fn parse_checked(lrc: &str) -> Option<Lyrics> {
    let trimmed = lrc.trim_start_matches('\u{feff}').trim();
    // TTML (dari provider kata-per-kata) punya jalur parser sendiri.
    if trimmed.starts_with("<tt") || trimmed.starts_with("<?xml") {
        let l = crate::ttml::parse_ttml(trimmed);
        return (!l.lines.is_empty()).then_some(l);
    }
    let l = parse_lrc(trimmed);
    (!l.lines.is_empty()).then_some(l)
}

impl Lyrics {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Indeks baris yang sedang aktif pada `pos`.
    pub fn index_at(&self, pos: Duration) -> Option<usize> {
        let idx = self.lines.partition_point(|l| l.at <= pos);
        (idx > 0).then(|| idx - 1)
    }

    /// Perkiraan waktu baris `idx` berhenti ditampilkan: awal baris berikutnya,
    /// kecuali sisa jeda setelah baris selesai dinyanyikan cukup panjang
    /// (titik-titik akan tampil 3 dtk atau lebih) — baru baris diganti
    /// titik-titik. Untuk baris terakhir, pakai jarak ke baris sebelumnya
    /// (dibatasi 3–10 dtk) supaya outro tidak membeku.
    pub fn line_end(&self, idx: usize) -> Option<Duration> {
        let line = self.lines.get(idx)?;
        // Waktu selesai sungguhan (akhir kata terakhir): nada panjang seperti
        // "dirimuuu" tetap tampil sampai nadanya habis.
        let actual = self.lines[idx]
            .words
            .iter()
            .filter_map(|w| w.end)
            .max()
            .filter(|e| *e > line.at)
            .or(line.end.filter(|e| *e > line.at));
        if let Some(next) = self.lines.get(idx + 1) {
            if let Some(end) = actual {
                // Titik hanya kalau akan tampil >= 3 dtk; kalau cuma 1–2 dtk,
                // baris tetap dipertahankan sampai baris berikutnya mulai.
                let start = end + TAIL;
                return Some(if next.at.saturating_sub(start) >= DOTS_MIN {
                    start.min(next.at)
                } else {
                    next.at
                });
            }
            let est = match line.words.last() {
                // Ada timestamp kata: akhir kata terakhir + ekor ~1,2 dtk.
                Some(w) => w
                    .at
                    .saturating_sub(line.at)
                    .saturating_add(Duration::from_millis(1200))
                    .max(Duration::from_secs(3)),
                None => est_line_len(&line.text),
            };
            let gap = next.at.saturating_sub(line.at);
            return Some(if gap.saturating_sub(est) >= DOTS_MIN {
                line.at + est
            } else {
                next.at
            });
        }
        if let Some(end) = actual {
            return Some(end + TAIL);
        }
        let n = self.lines.len();
        if idx + 1 == n && n >= 2 {
            let gap = self.lines[n - 1]
                .at
                .saturating_sub(self.lines[n - 2].at)
                .clamp(Duration::from_secs(3), Duration::from_secs(10));
            return Some(self.lines[n - 1].at + gap);
        }
        None
    }
}

/// Lama tampil minimal titik-titik supaya baris pendek < 3 dtk tidak diganti
/// titik-titik; baris tetap tampil sampai baris berikutnya mulai.
const DOTS_MIN: Duration = Duration::from_secs(3);
/// Ekor napas setelah nada terakhir sebelum titik muncul.
const TAIL: Duration = Duration::from_millis(500);

/// Perkiraan lama satu baris dinyanyikan dari jumlah karakter non-spasi:
/// 1,5 dtk + 0,35 dtk/karakter, dibatasi 3–10 dtk.
fn est_line_len(text: &str) -> Duration {
    let chars = text.chars().filter(|c| !c.is_whitespace()).count() as f32;
    Duration::from_secs_f32((1.5 + chars * 0.35).clamp(3.0, 10.0))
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
                end: None,
                text: text.to_string(),
                words: Vec::new(),
                roman: None,
            });
        }
    }
    out.sort_by_key(|l| l.at);
    Lyrics {
        lines: out,
        source: String::new(),
    }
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

    let artist = artist.and_then(|a| clean_artist(&a));

    title = squash(title.trim_matches(['-', '|', ' ']).trim());
    let artist = artist.filter(|a| !a.is_empty());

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

/// Pisahkan judul dari nama seri bila ada penanda OST/Soundtrack/Theme Song.
/// `Digimon OST - Butterfly`, `Butterfly - Digimon OST`, `Butterfly (Digimon OST)`
/// → `("Butterfly", Some("Digimon"))`. Tanpa penanda → `(title, None)`.
pub fn parse_ost_title(title: &str) -> (String, Option<String>) {
    let s = squash(title.trim());
    // Grup kurung mana pun yang memuat penanda (boleh diikuti bracket lain).
    for (open, close) in bracket_groups(&s) {
        let Some(series) = ost_series(&s[open + 1..close]) else {
            continue;
        };
        let rest = format!("{}{}", &s[..open], &s[close + 1..]);
        let rest = squash(&strip_noise_brackets(&rest));
        if !rest.is_empty() {
            return (rest, Some(series));
        }
    }
    for sep in [" - ", " – ", " — "] {
        let parts: Vec<&str> = s.split(sep).collect();
        if parts.len() < 2 {
            continue;
        }
        for (i, part) in parts.iter().enumerate() {
            let Some(series) = ost_series(part) else {
                continue;
            };
            let rest: Vec<&str> = parts
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, p)| p.trim())
                .collect();
            let rest = squash(&strip_noise_brackets(&rest.join(" ")));
            if !rest.is_empty() {
                return (rest, Some(series));
            }
        }
    }
    (title.to_string(), None)
}

/// Rentang (buka, tutup) tiap grup kurung di string.
fn bracket_groups(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for (i, ch) in s.char_indices() {
        match ch {
            '(' | '[' => stack.push(i),
            ')' | ']' => {
                if let Some(open) = stack.pop() {
                    out.push((open, i));
                }
            }
            _ => {}
        }
    }
    out
}

/// Nama seri di segmen bila ada penanda OST/Soundtrack/Theme Song (kata utuh).
fn ost_series(seg: &str) -> Option<String> {
    let tokens: Vec<&str> = seg
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let has = |w: &str| tokens.iter().any(|t| t.eq_ignore_ascii_case(w));
    let theme_song = tokens.windows(2).any(|w| {
        w[0].eq_ignore_ascii_case("theme") && w[1].eq_ignore_ascii_case("song")
    });
    if !(has("ost") || has("soundtrack") || theme_song) {
        return None;
    }
    let name: Vec<&str> = tokens
        .iter()
        .copied()
        .filter(|t| {
            !["ost", "soundtrack", "theme", "song"]
                .iter()
                .any(|m| t.eq_ignore_ascii_case(m))
        })
        .collect();
    (!name.is_empty()).then(|| name.join(" "))
}

/// Bersihkan nama artis SMTC: YouTube Music menaruh "- Topic" sebagai nama
/// channel auto-generated, bukan bagian nama artis. Kembali `None` kalau
/// hasilnya kosong atau cuma "Topic".
pub fn clean_artist(raw: &str) -> Option<String> {
    let a = raw.trim();
    if a.is_empty() {
        return None;
    }
    let a = if a.to_lowercase().ends_with(" - topic") {
        a[..a.len() - 8].trim()
    } else {
        a
    };
    let a = squash(a);
    (!a.is_empty() && !a.eq_ignore_ascii_case("topic")).then_some(a)
}

/// Nama artis dari channel SMTC/YouTube. Channel generik → `None`; channel
/// resmi (akhiran "Official YouTube Channel", "VEVO", "- Topic") → nama artis.
pub fn parse_channel_artist(channel: &str) -> Option<String> {
    let mut s = squash(channel);
    if s.is_empty() {
        return None;
    }
    let mut vevo = false;
    loop {
        let lower = s.to_lowercase();
        let Some(suffix) = ["official youtube channel", "vevo", "- topic"]
            .into_iter()
            .find(|x| lower.ends_with(*x))
        else {
            break;
        };
        s.truncate(s.len() - suffix.len());
        s = s.trim().trim_end_matches('-').trim().to_string();
        vevo |= suffix == "vevo";
        if s.is_empty() {
            break;
        }
    }
    if s.is_empty() || s.eq_ignore_ascii_case("topic") {
        return None;
    }
    let s = if vevo { split_camel(&s) } else { s };
    let s = squash(&s);
    let last = s.rsplit([' ', '-']).next().unwrap_or("");
    if s.is_empty()
        || s.eq_ignore_ascii_case("various artists")
        || last.eq_ignore_ascii_case("soundtrack")
        || last.eq_ignore_ascii_case("ost")
    {
        return None;
    }
    Some(s)
}

fn split_camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    let mut prev_lower = false;
    for ch in s.chars() {
        if ch.is_uppercase() && prev_lower {
            out.push(' ');
        }
        out.push(ch);
        prev_lower = ch.is_lowercase();
    }
    out
}

/// Judul + artis final dari metadata SMTC. Channel lirik di YouTube sering
/// membalik urutan ("Judul - Artis (Lyrics)"). Kalau segmen kedua cocok dengan
/// nama artis SMTC, tukar supaya judul dan artis tidak tertukar.
pub fn parse_track(title_raw: &str, artist_raw: &str) -> (String, String) {
    let (title, artist, _) = parse_track_full(title_raw, artist_raw);
    (title, artist)
}

/// Pecah kueri bebas jadi variasi: "Judul - Artis" -> ["Judul Artis", "Judul", "Artis"].
/// Tanpa " - " -> [kueri asli]. Dedup, pertahankan urutan.
pub fn parse_query(query: &str) -> Vec<String> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let mut raw = Vec::new();
    if let Some((title, artist)) = q.split_once(" - ") {
        let (title, artist) = (title.trim(), artist.trim());
        if !title.is_empty() && !artist.is_empty() {
            raw.push(format!("{title} {artist}"));
            raw.push(title.to_string());
            raw.push(artist.to_string());
        }
    }
    if raw.is_empty() {
        raw.push(q.to_string());
    }
    let mut out: Vec<String> = Vec::new();
    for s in raw {
        if !out.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
            out.push(s);
        }
    }
    out
}

/// Variasi kueri dari kolom judul dan artis yang terpisah.
/// Keduanya terisi -> ["Judul Artis", "Judul", "Artis"]; satu terisi -> [isi].
pub fn parse_fields(title: &str, artist: &str) -> Vec<String> {
    let (title, artist) = (title.trim(), artist.trim());
    let mut raw = Vec::new();
    if !title.is_empty() && !artist.is_empty() {
        raw.push(format!("{title} {artist}"));
        raw.push(title.to_string());
        raw.push(artist.to_string());
    } else if !title.is_empty() {
        raw.push(title.to_string());
    } else if !artist.is_empty() {
        raw.push(artist.to_string());
    }
    let mut out: Vec<String> = Vec::new();
    for s in raw {
        if !out.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
            out.push(s);
        }
    }
    out
}

/// Seperti `parse_track`, plus seri OST yang dipisahkan dari judul mentah
/// supaya `score` tetap bisa memakainya sebagai pengganti artis kosong.
pub fn parse_track_full(title_raw: &str, artist_raw: &str) -> (String, String, Option<String>) {
    let (ost_title, series) = parse_ost_title(title_raw);
    let raw = if series.is_some() { ost_title.as_str() } else { title_raw };
    let (title, from_title) = clean_title(raw);
    let hint = parse_channel_artist(artist_raw);
    let (title, artist) = match (from_title, hint) {
        (Some(first), Some(hint)) => {
            if mentions(&hint, &title) && !mentions(&hint, &first) {
                (first, title)
            } else {
                (title, first)
            }
        }
        (Some(first), None) => (title, first),
        (None, Some(hint)) => (title, hint),
        (None, None) => (title, String::new()),
    };
    (title, artist, series)
}

/// Nama artis SMTC menyebut segmen ini? Minimal 3 huruf supaya kata pendek
/// seperti "the" tidak memicu tebakan.
fn mentions(hint: &str, seg: &str) -> bool {
    let seg = seg.trim().to_lowercase();
    seg.chars().count() >= 3 && hint.to_lowercase().contains(&seg)
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub track_name: String,
    #[serde(default)]
    pub artist_name: String,
    #[serde(default)]
    pub album_name: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub synced_lyrics: Option<String>,
    #[serde(default)]
    pub plain_lyrics: Option<String>,
    /// Hasil pencarian AMLL; liriknya diambil terpisah berdasarkan id ini.
    #[serde(default)]
    pub amll_id: Option<String>,
    /// Hasil pencarian QQ Music; lirik diambil terpisah berdasarkan songmid.
    #[serde(default)]
    pub qq_mid: Option<String>,
    /// Hasil pencarian NetEase; lirik diambil terpisah berdasarkan id.
    #[serde(default)]
    pub netease_id: Option<u64>,
    /// Hasil pencarian YouTube Music; lirik diambil terpisah berdasarkan videoId.
    #[serde(default)]
    pub yt_video_id: Option<String>,
    /// Hasil pencarian KuGou; lirik diambil terpisah berdasarkan hash.
    #[serde(default)]
    pub kugou_hash: Option<String>,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            track_name: String::new(),
            artist_name: String::new(),
            album_name: String::new(),
            duration: 0.0,
            synced_lyrics: None,
            plain_lyrics: None,
            amll_id: None,
            qq_mid: None,
            netease_id: None,
            yt_video_id: None,
            kugou_hash: None,
        }
    }
}

impl Record {
    /// Lirik yang bisa dipakai overlay: hanya yang punya timestamp.
    pub fn synced(&self) -> Option<&str> {
        self.synced_lyrics
            .as_deref()
            .filter(|s| !s.trim().is_empty())
    }

    pub fn plain(&self) -> Option<&str> {
        self.plain_lyrics
            .as_deref()
            .filter(|s| !s.trim().is_empty())
    }

    /// Bisa dipakai overlay: line-sync (synced), karaoke AMLL, atau id sumber lain.
    pub fn usable(&self) -> bool {
        self.synced().is_some()
            || self.amll_id.is_some()
            || self.qq_mid.is_some()
            || self.netease_id.is_some()
            || self.yt_video_id.is_some()
            || self.kugou_hash.is_some()
    }

    /// Hanya teks biasa: tanpa timestamp dan tanpa id sumber remote.
    pub fn plain_only(&self) -> bool {
        self.synced().is_none()
            && self.amll_id.is_none()
            && self.qq_mid.is_none()
            && self.netease_id.is_none()
            && self.yt_video_id.is_none()
            && self.kugou_hash.is_none()
            && self.plain().is_some()
    }

    /// Baris untuk panel pratinjau: waktu (kosong untuk teks biasa) + teks.
    pub fn preview(&self) -> Vec<(String, String)> {
        if self.synced().is_none() && self.amll_id.is_some() {
            return vec![(String::new(), "Lirik karaoke dari AMLL".into())];
        }
        if self.synced().is_none() && self.qq_mid.is_some() {
            return vec![(String::new(), "Lirik QQ Music diambil saat dipilih".into())];
        }
        if self.synced().is_none() && self.netease_id.is_some() {
            return vec![(String::new(), "Lirik NetEase diambil saat dipilih".into())];
        }
        if self.synced().is_none() && self.yt_video_id.is_some() {
            return vec![(String::new(), "Lirik YouTube Music diambil saat dipilih".into())];
        }
        if self.synced().is_none() && self.kugou_hash.is_some() {
            return vec![(String::new(), "Lirik KuGou diambil saat dipilih".into())];
        }
        if let Some(lrc) = self.synced() {
            return preview_lines(lrc);
        }
        self.plain()
            .map(|s| {
                s.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(|l| (String::new(), l.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn fmt_time(at: Duration) -> String {
    let secs = at.as_secs();
    format!("{:02}:{:02}.{:02}", secs / 60, secs % 60, at.subsec_millis() / 10)
}

/// Baris pratinjau (waktu, teks) dari LRC/TTML; kosong bila tidak valid.
pub fn preview_lines(lrc: &str) -> Vec<(String, String)> {
    parse_checked(lrc)
        .map(|l| {
            l.lines
                .into_iter()
                .map(|l| (fmt_time(l.at), l.text))
                .collect()
        })
        .unwrap_or_default()
}

/// Kata alfanumerik lowercase ("GO!!!" → ["go"]).
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Kata query cocok dengan kata field? Kata utuh selalu; kata ≥ 4 huruf boleh
/// cocok sebagai bagian kata (judul CJK/panjang yang dipotong berbeda).
fn word_hit(have: &[String], w: &str) -> bool {
    have.iter()
        .any(|h| h == w || (w.chars().count() >= 4 && h.contains(w)))
}

/// Cocokkan satu field teks dengan query: 1.0 bila sama persis
/// (case-insensitive), selain itu fraksi kata query yang muncul sebagai kata
/// utuh di field (tanda baca diabaikan).
fn field_match(field: &str, query: &str) -> f32 {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return 0.0;
    }
    if field.trim().to_lowercase() == q {
        return 1.0;
    }
    let want = words(&q);
    if want.is_empty() {
        return 0.0;
    }
    let have = words(field);
    let hits = want.iter().filter(|w| word_hit(&have, w)).count();
    hits as f32 / want.len() as f32
}

/// Durasi ≤ 2 dtk = 1.0; ≥ 15 dtk = 0.0; di antaranya interpolasi linear.
fn duration_match(rec_s: f64, want_s: u64) -> f32 {
    let diff = (rec_s - want_s as f64).abs();
    if diff <= 2.0 {
        1.0
    } else if diff >= 15.0 {
        0.0
    } else {
        ((15.0 - diff) / 13.0) as f32
    }
}

/// Fraksi kata seri yang muncul di judul, album, atau artis record.
fn series_match(rec: &Record, series: &str) -> f32 {
    let want = words(series);
    if want.is_empty() {
        return 0.0;
    }
    let mut have = words(&rec.track_name);
    have.extend(words(&rec.album_name));
    have.extend(words(&rec.artist_name));
    let hits = want.iter().filter(|w| word_hit(&have, w)).count();
    hits as f32 / want.len() as f32
}

/// Skor kecocokan: judul 0.5 / artis 0.25 / durasi 0.25, bonus synced +0.03
/// (bisa sedikit di atas 1.0). Artis kosong + ada seri OST → seri menggantikan
/// artis; artis & seri kosong → judul 0.75 / durasi 0.25. Durasi/record tak
/// diketahui → komponennya dibuang dan bobot dinormalisasi ulang.
pub fn score(
    rec: &Record,
    title: &str,
    artist: &str,
    series: Option<&str>,
    duration_s: Option<u64>,
) -> f32 {
    let (q_title, own_series) = parse_ost_title(title);
    let series = series.or(own_series.as_deref());
    let no_artist = artist.trim().is_empty();
    let title_w = if no_artist && series.is_none() {
        0.75
    } else {
        0.5
    };
    let mut total = field_match(&rec.track_name, &q_title) * title_w;
    let mut weight = title_w;
    if !no_artist {
        total += field_match(&rec.artist_name, artist) * 0.25;
        weight += 0.25;
    } else if let Some(series) = series.as_deref() {
        total += series_match(rec, series) * 0.25;
        weight += 0.25;
    }
    if let (Some(d), true) = (duration_s, rec.duration > 0.0) {
        total += duration_match(rec.duration, d) * 0.25;
        weight += 0.25;
    }
    let mut s = if weight > 0.0 { total / weight } else { 0.0 };
    if rec.synced().is_some() {
        s += 0.03;
    }
    s
}

/// Kecocokan judul saja; auto-fetch menolak record yang judulnya tidak
/// berbagi satu kata pun dengan query walau artis + durasi pas.
fn title_match(rec: &Record, title: &str) -> f32 {
    field_match(&rec.track_name, &parse_ost_title(title).0)
}

/// Auto-fetch: skor tertinggi di antara record bersinkron; seri skor → durasi
/// terdekat (kalau diketahui), lalu yang lebih awal; tolak skor < 0.5 atau
/// judul tanpa kata cocok.
pub fn pick_best(records: &[Record], key: &TrackKey) -> Option<Record> {
    let dist = |r: &Record| match key.duration_s {
        Some(d) if r.duration > 0.0 => (r.duration - d as f64).abs(),
        _ => f64::INFINITY,
    };
    records
        .iter()
        .filter(|r| r.synced().is_some())
        .map(|r| (score(r, &key.title, &key.artist, key.series.as_deref(), key.duration_s), r))
        .filter(|(s, r)| *s >= 0.5 && title_match(r, &key.title) > 0.0)
        .fold(None, |best: Option<(f32, &Record)>, cur| match best {
            None => Some(cur),
            Some((bs, br)) => {
                let ord = cur
                    .0
                    .total_cmp(&bs)
                    .then_with(|| dist(br).total_cmp(&dist(cur.1)));
                if ord.is_gt() { Some(cur) } else { Some((bs, br)) }
            }
        })
        .map(|(_, r)| r.clone())
}

/// Urutkan hasil cari manual berdasar skor menurun. Query "Judul - Artis"
/// dipecah jadi judul/artis; tanpa pemisah seluruhnya dianggap judul.
pub fn rank_records(records: &mut [Record], query: &str, duration_s: Option<u64>) {
    let (title, artist) = match query.split_once(" - ") {
        Some((t, a)) => (t.trim(), a.trim()),
        None => (query.trim(), ""),
    };
    records.sort_by(|a, b| {
        score(b, title, artist, None, duration_s)
            .total_cmp(&score(a, title, artist, None, duration_s))
            .then_with(|| a.track_name.cmp(&b.track_name))
    });
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TrackKey {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_s: Option<u64>,
    /// Seri OST dari judul mentah; untuk `score`, bukan identitas cache.
    pub series: Option<String>,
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

fn data_base() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("floating-lyrics")
}

pub fn cache_dir() -> PathBuf {
    data_base().join("cache")
}

pub fn manual_dir() -> PathBuf {
    data_base().join("manual")
}

fn draft_dir() -> PathBuf {
    data_base().join("drafts")
}

/// Identitas lagu stabil untuk lirik manual & draft (tanpa album/durasi).
fn stable_id(key: &TrackKey) -> String {
    format!("{}|{}", key.title.to_lowercase(), key.artist.to_lowercase())
}

fn cache_path_in(dir: &Path, key: &TrackKey) -> PathBuf {
    dir.join(format!(
        "{:016x}.lrc",
        fnv1a(&format!("v2|{}", key.strkey()))
    ))
}

pub fn cache_path(key: &TrackKey) -> PathBuf {
    // v2: sumber berprioritas; cache lama (LRCLIB polos tanpa back-vocal)
    // tidak dipakai lagi.
    cache_path_in(&cache_dir(), key)
}

fn manual_path_in(dir: &Path, key: &TrackKey) -> PathBuf {
    dir.join(format!(
        "{:016x}.lrc",
        fnv1a(&format!("manual|{}", stable_id(key)))
    ))
}

pub fn manual_path(key: &TrackKey) -> PathBuf {
    manual_path_in(&manual_dir(), key)
}

fn draft_path_in(dir: &Path, key: &TrackKey) -> PathBuf {
    dir.join(format!(
        "{:016x}.json",
        fnv1a(&format!("draft|{}", stable_id(key)))
    ))
}

fn store_at(path: &Path, lrc: &str, source: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, lrc);
    if !source.is_empty() {
        let _ = std::fs::write(path.with_extension("src"), source);
    }
}

fn read_at(path: &Path) -> Option<(String, Option<String>)> {
    let lrc = std::fs::read_to_string(path).ok()?;
    let src = std::fs::read_to_string(path.with_extension("src"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Some((lrc, src))
}

fn lookup_stored(path: &Path, default_source: &str) -> Option<Lookup> {
    let (cached, src) = read_at(path)?;
    let mut l = parse_checked(&cached)?;
    l.source = src.unwrap_or_else(|| default_source.into());
    Some(Lookup::Found(l))
}

fn local_lookup(key: &TrackKey, manual: &Path, cache: &Path) -> Option<Lookup> {
    lookup_stored(&manual_path_in(manual, key), "Manual")
        .or_else(|| lookup_stored(&cache_path_in(cache, key), "Cache"))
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
    request_with(agent, url, None)
}

fn request_with_referer(
    agent: &ureq::Agent,
    url: &str,
    referer: &str,
) -> Option<(u16, String)> {
    request_with(agent, url, Some(referer))
}

fn request_with(
    agent: &ureq::Agent,
    url: &str,
    referer: Option<&str>,
) -> Option<(u16, String)> {
    let mut retried = false;
    loop {
        let mut req = agent.get(url);
        if let Some(referer) = referer {
            req = req.header("Referer", referer);
        }
        let resp = req.call().ok()?;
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

fn store_cache(key: &TrackKey, lrc: &str, source: &str) {
    store_at(&cache_path(key), lrc, source);
}

fn save_manual_in(dir: &Path, key: &TrackKey, lrc: &str, source: &str) {
    store_at(&manual_path_in(dir, key), lrc, source);
}

/// Simpan lirik manual; lookup selalu memeriksa manual sebelum cache otomatis.
pub fn save_manual(key: &TrackKey, lrc: &str, source: &str) {
    save_manual_in(&manual_dir(), key, lrc, source);
}

pub fn manual_exists(key: &TrackKey) -> bool {
    manual_path(key).is_file()
}

fn clear_manual_in(dir: &Path, key: &TrackKey) -> bool {
    let path = manual_path_in(dir, key);
    let removed = std::fs::remove_file(&path).is_ok();
    let _ = std::fs::remove_file(path.with_extension("src"));
    removed
}

/// Hapus lirik manual lagu ini saja; cache otomatis dibiarkan.
pub fn clear_manual(key: &TrackKey) -> bool {
    clear_manual_in(&manual_dir(), key)
}

/// Respons `/api/get`: satu record (atau 404). Mengembalikan state plus teks
/// mentah yang perlu disimpan ke cache saat ketemu.
#[cfg(test)]
fn lookup_from_get(res: Option<(u16, String)>) -> (Lookup, Option<String>) {
    let Some((status, body)) = res else {
        return (Lookup::Failed, None);
    };
    if status != 200 {
        return (Lookup::Missing, None);
    }
    let Ok(rec) = serde_json::from_str::<Record>(&body) else {
        return (Lookup::Missing, None);
    };
    match rec.synced().map(str::to_string) {
        Some(lrc) => match parse_checked(&lrc) {
            Some(l) => (Lookup::Found(l), Some(lrc)),
            None => (Lookup::Missing, None),
        },
        None => (Lookup::Missing, None),
    }
}

/// Satu sumber lirik. Balikan pertama = ada respons jaringan (bukan gagal
/// koneksi), kedua = LRC mentah kalau ketemu.
type Provider = fn(&ureq::Agent, &TrackKey) -> (bool, Option<String>);

/// Urutan = prioritas. Kata-per-kata dulu, lalu LRCMux yang membawa baris
/// back-vocal ("La-la-la") seperti Apple Music, baru LRCLIB polos.
const PROVIDERS: &[(&str, Provider)] = &[
    ("Boidu", boidu_get),
    ("LyricsPlus", lyricsplus_get),
    ("AMLL", amll_get),
    ("LRCMux", lrcmux_get),
    ("YouTube Music", youtube_music_get),
    ("KuGou", kugou_get),
    ("LRCLIB", lrclib_get),
    ("LRCLIB", lrclib_search),
    ("Netease", netease_get),
    ("QQ Music", qq_get),
];

fn search_query(key: &TrackKey) -> String {
    if key.artist.is_empty() {
        key.title.clone()
    } else {
        format!("{} {}", key.title, key.artist)
    }
}

fn youtube_music_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    ytmusic::provider_get(agent, key)
}

fn kugou_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    kugou::provider_get(agent, key)
}

pub fn search_youtube_music(query: &str) -> Option<Vec<Record>> {
    ytmusic::search(query)
}

pub fn search_kugou(query: &str) -> Option<Vec<Record>> {
    kugou::search(query)
}

fn lrclib_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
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
    let Some((status, body)) = request(agent, &url) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    let lrc = serde_json::from_str::<Record>(&body)
        .ok()
        .and_then(|r| r.synced().map(str::to_string));
    (true, lrc)
}

fn lrclib_search(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    let url = format!(
        "https://lrclib.net/api/search?q={}",
        enc(&search_query(key))
    );
    let Some((status, body)) = request(agent, &url) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    let lrc = serde_json::from_str::<Vec<Record>>(&body)
        .ok()
        .and_then(|recs| pick_best(&recs, key))
        .and_then(|r| r.synced().map(str::to_string));
    (true, lrc)
}

/// LRCMux memakai bentuk respons LRCLIB, jadi `Record` bisa dipakai langsung.
fn lrcmux_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    let url = format!(
        "https://api.lrcmux.dev/compat/lrclib/api/get?track_name={}&artist_name={}&duration={}",
        enc(&key.title),
        enc(&key.artist),
        key.duration_s.unwrap_or(0)
    );
    let Some((status, body)) = request(agent, &url) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    let lrc = serde_json::from_str::<Record>(&body)
        .ok()
        .and_then(|r| r.synced().map(str::to_string));
    (true, lrc)
}

// ===== Provider kata-per-kata (TTML / KPOE) =====
//
// Semua mengembalikan string TTML atau LRC biasa; `parse_checked` yang
// memilih jalur parser. Jaringan gagal -> (false, None) supaya panel
// menampilkan "tidak bisa menghubungi", bukan "tidak ditemukan".

/// Ambil isi field JSON bersarang mana pun yang ber-string TTML/LRC.
fn json_find_string(v: &serde_json::Value, keys: &[&str]) -> Option<String> {
    match v {
        serde_json::Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        }
        serde_json::Value::Object(o) => keys
            .iter()
            .find_map(|k| o.get(*k).and_then(|inner| json_find_string(inner, keys))),
        _ => None,
    }
}

/// Boidu: satu endpoint, langsung TTML jadi. Provider paling murah.
fn boidu_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    let url = format!(
        "https://lyrics-api.boidu.dev/getLyrics?s={}&a={}&al={}&d={}",
        enc(&key.title),
        enc(&key.artist),
        enc(&key.album),
        key.duration_s.unwrap_or(0)
    );
    let Some((status, body)) = request(agent, &url) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    let json: serde_json::Value = match serde_json::from_str(&body) {
        Ok(j) => j,
        Err(_) => return (true, None),
    };
    (true, json_find_string(&json, &["ttml", "syncedLyrics", "lyrics"]))
}

/// AMLL: search -> ambil id -> get TTML. Dua langkah, satu thread.
fn amll_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    let search = format!(
        "https://api.amll.dev/v1/lyrics/search?q={}",
        enc(&search_query(key))
    );
    let Some((status, body)) = request(agent, &search) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) else {
        return (true, None);
    };
    let Some(id) = json
        .pointer("/data/items/0/id")
        .map(|v| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string().trim_matches('"').to_string(),
        })
        .filter(|s| !s.is_empty() && s != "null")
    else {
        return (true, None);
    };
    let url = format!("https://api.amll.dev/v1/lyrics/get?id={id}");
    let Some((status, body)) = request(agent, &url) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    let json: serde_json::Value = match serde_json::from_str(&body) {
        Ok(j) => j,
        Err(_) => return (true, None),
    };
    (true, json_find_string(&json, &["lyrics", "ttml", "syncedLyrics"]))
}

/// LyricsPlus: responsnya array KPOE -> konversi ke TTML.
fn lyricsplus_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    let url = format!(
        "https://lyricsplus.prjktla.my.id/v2/lyrics/get?title={}&artist={}&album={}&duration={}",
        enc(&key.title),
        enc(&key.artist),
        enc(&key.album),
        key.duration_s.unwrap_or(0)
    );
    let Some((status, body)) = request(agent, &url) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    let json: serde_json::Value = match serde_json::from_str(&body) {
        Ok(j) => j,
        Err(_) => return (true, None),
    };
    // TTML utuh di "ttml" langsung pakai; kalau tidak, coba array KPOE.
    if let Some(ttml) = json_find_string(&json, &["ttml"]) {
        if ttml.contains("<tt") {
            return (true, Some(ttml));
        }
    }
    // Array KPOE bisa langsung di "lyrics"/"lines" atau bersembunyi di
    // string "syncedLyrics".
    let kpoe: Option<Vec<serde_json::Value>> = json
        .get("lyrics")
        .and_then(|v| v.as_array())
        .or_else(|| json.get("lines").and_then(|v| v.as_array()))
        .map(|a| a.to_vec())
        .or_else(|| {
            json.get("syncedLyrics")
                .and_then(|v| v.as_str())
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                .and_then(|v| v.as_array().cloned())
        });
    let ttml = kpoe.as_deref().and_then(crate::ttml::kpoe_to_ttml);
    (true, ttml.or_else(|| json_find_string(&json, &["syncedLyrics"])))
}

#[derive(Deserialize)]
struct NeteaseSearch {
    result: Option<NeteaseResult>,
}

#[derive(Deserialize)]
struct NeteaseResult {
    songs: Option<Vec<NeteaseSong>>,
}

#[derive(Deserialize)]
struct NeteaseSong {
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, alias = "ar")]
    artists: Vec<NeteaseArtist>,
    #[serde(default, alias = "al")]
    album: Option<NeteaseAlbum>,
    #[serde(default, alias = "dt")]
    duration: Option<u64>,
}

#[derive(Deserialize)]
struct NeteaseArtist {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct NeteaseAlbum {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct NeteaseLyric {
    lrc: Option<NeteaseLrc>,
}

#[derive(Deserialize)]
struct NeteaseLrc {
    lyric: Option<String>,
}

fn netease_id(body: &str) -> Option<u64> {
    serde_json::from_str::<NeteaseSearch>(body)
        .ok()?
        .result?
        .songs?
        .first()
        .map(|s| s.id)
}

fn netease_lrc(body: &str) -> Option<String> {
    serde_json::from_str::<NeteaseLyric>(body)
        .ok()?
        .lrc?
        .lyric
        .filter(|s| !s.trim().is_empty())
}

fn parse_netease_search(body: &str) -> Option<Vec<Record>> {
    let songs = serde_json::from_str::<NeteaseSearch>(body)
        .ok()?
        .result?
        .songs?;
    Some(
        songs
            .into_iter()
            .filter_map(|song| {
                let track_name = song.name?.trim().to_string();
                if track_name.is_empty() {
                    return None;
                }
                let artist_name = song
                    .artists
                    .iter()
                    .filter_map(|a| a.name.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                let album_name = song
                    .album
                    .and_then(|a| a.name)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                Some(Record {
                    track_name,
                    artist_name,
                    album_name,
                    duration: song.duration.unwrap_or(0) as f64 / 1000.0,
                    synced_lyrics: None,
                    plain_lyrics: None,
                    amll_id: None,
                    qq_mid: None,
                    netease_id: Some(song.id),
                    yt_video_id: None,
                    kugou_hash: None,
                })
            })
            .collect(),
    )
}

pub fn search_netease(query: &str) -> Option<Vec<Record>> {
    let agent = agent();
    let url = format!(
        "https://music.163.com/api/cloudsearch/pc?s={}&type=1&offset=0&limit=10",
        enc(query)
    );
    let (status, body) = request(&agent, &url)?;
    if status != 200 {
        return None;
    }
    parse_netease_search(&body)
}

fn netease_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    let search = format!(
        "https://music.163.com/api/cloudsearch/pc?s={}&type=1&offset=0&limit=1",
        enc(&search_query(key))
    );
    let Some((status, body)) = request(agent, &search) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    let Some(id) = netease_id(&body) else {
        return (true, None);
    };
    let url = format!("https://music.163.com/api/song/lyric?id={id}&lv=1&kv=1&tv=-1");
    let Some((status, body)) = request(agent, &url) else {
        return (true, None);
    };
    if status != 200 {
        return (true, None);
    }
    (true, netease_lrc(&body))
}

/// Jalankan semua provider bersamaan. Provider berprioritas lebih tinggi
/// (indeks kecil) diberi waktu singkat (`grace`) untuk menyalip hasil yang
/// sudah masuk, jadi sumber cepat tapi miskin tidak otomatis menang.
fn race_providers(key: &TrackKey) -> (bool, Option<(String, String)>) {
    let agent = agent();
    let (tx, rx) = mpsc::channel::<(usize, bool, Option<String>)>();
    for (idx, (_, provider)) in PROVIDERS.iter().enumerate() {
        let tx = tx.clone();
        let agent = agent.clone();
        let key = key.clone();
        let provider = *provider;
        std::thread::spawn(move || {
            let (ok, lrc) = provider(&agent, &key);
            let _ = tx.send((idx, ok, lrc));
        });
    }
    drop(tx);

    let (reached, picked) = collect_best_idx(
        &rx,
        PROVIDERS.len(),
        Duration::from_millis(800),
        Instant::now() + Duration::from_secs(6),
        |lrc| parse_checked(lrc).is_some(),
    );
    (
        reached,
        picked.map(|(idx, lrc)| (PROVIDERS[idx].0.to_string(), lrc)),
    )
}

/// Pilih hasil valid berprioritas tertinggi (indeks terkecil). Setelah ada
/// hasil, provider di atasnya masih boleh menang selama `grace`.
#[cfg(test)]
fn collect_best(
    rx: &mpsc::Receiver<(usize, bool, Option<String>)>,
    total: usize,
    grace: Duration,
    deadline: Instant,
    valid: impl Fn(&str) -> bool,
) -> (bool, Option<String>) {
    let (reached, best) = collect_best_idx(rx, total, grace, deadline, valid);
    (reached, best.map(|(_, lrc)| lrc))
}

fn collect_best_idx(
    rx: &mpsc::Receiver<(usize, bool, Option<String>)>,
    total: usize,
    grace: Duration,
    deadline: Instant,
    valid: impl Fn(&str) -> bool,
) -> (bool, Option<(usize, String)>) {
    let mut reached = false;
    let mut left = total;
    let mut best: Option<(usize, String)> = None;
    let mut wait_until = deadline;
    while left > 0 {
        let wait = wait_until.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            break;
        }
        let Ok((idx, ok, lrc)) = rx.recv_timeout(wait) else {
            break;
        };
        left -= 1;
        reached |= ok;
        let Some(lrc) = lrc.filter(|l| valid(l)) else {
            continue;
        };
        if best.as_ref().is_none_or(|(b, _)| idx < *b) {
            best = Some((idx, lrc));
            if idx == 0 {
                break;
            }
            wait_until = (Instant::now() + grace).min(deadline);
        }
    }
    (reached, best)
}

pub fn fetch_lyrics(key: &TrackKey) -> Lookup {
    if let Some(found) = local_lookup(key, &manual_dir(), &cache_dir()) {
        return found;
    }

    let (reached, hit) = race_providers(key);
    if let Some((src, lrc)) = hit {
        store_cache(key, &lrc, &src);
        if let Some(mut l) = parse_checked(&lrc) {
            l.source = src;
            return Lookup::Found(l);
        }
    }
    if reached { Lookup::Missing } else { Lookup::Failed }
}

/// Manual search: seluruh hasil LRCLIB, untuk daftar di jendela Cari Lagu.
pub fn search_records(query: &str) -> Option<Vec<Record>> {
    let agent = agent();
    let url = format!("https://lrclib.net/api/search?q={}", enc(query));
    let (status, body) = request(&agent, &url)?;
    if status != 200 {
        return None;
    }
    serde_json::from_str::<Vec<Record>>(&body).ok()
}

/// Hasil pencarian manual LRCMux (agregator Deezer/KuGou/YT Music).
/// Endpoint compat LRCLIB tapi butuh judul + artis terpisah, bukan teks bebas.
pub fn search_lrcmux(title: &str, artist: &str) -> Option<Vec<Record>> {
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    let agent = agent();
    let url = format!(
        "https://api.lrcmux.dev/compat/lrclib/api/search?track_name={}&artist_name={}",
        enc(title),
        enc(artist)
    );
    let (status, body) = request(&agent, &url)?;
    if status != 200 {
        return None;
    }
    serde_json::from_str::<Vec<Record>>(&body).ok()
}

/// Hasil pencarian AMLL (kata-per-kata). Bentuk item berbeda dari LRCLIB,
/// jadi dipetakan ke `Record` dengan `amll_id` terisi.
pub fn search_amll(query: &str) -> Option<Vec<Record>> {
    let agent = agent();
    let url = format!("https://api.amll.dev/v1/lyrics/search?q={}", enc(query));
    let (status, body) = request(&agent, &url)?;
    if status != 200 {
        return None;
    }
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;
    let items = json.pointer("/data/items")?.as_array()?;
    let text = |v: Option<&serde_json::Value>| -> String {
        match v {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join(", "),
            _ => String::new(),
        }
    };
    Some(
        items
            .iter()
            .filter_map(|it| {
                let id = match it.get("id")? {
                    serde_json::Value::String(s) => s.clone(),
                    v => v.to_string(),
                };
                let title = text(
                    it.get("trackName")
                        .or_else(|| it.get("name"))
                        .or_else(|| it.get("title")),
                );
                if title.is_empty() {
                    return None;
                }
                Some(Record {
                    track_name: title,
                    artist_name: text(it.get("artistName").or_else(|| it.get("artists"))),
                    album_name: text(it.get("albumName").or_else(|| it.get("album"))),
                    duration: it.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    synced_lyrics: None,
                    plain_lyrics: None,
                    amll_id: Some(id),
                    qq_mid: None,
                    netease_id: None,
                    yt_video_id: None,
                    kugou_hash: None,
                })
            })
            .collect(),
    )
}

fn qq_search_url(query: &str) -> String {
    format!(
        "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg?key={}&format=json&g_tk=5381",
        enc(query)
    )
}

fn qq_lyric_url(mid: &str) -> String {
    format!(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={}&format=json&nobase64=1&g_tk=5381",
        enc(mid)
    )
}

fn parse_qq_search(body: &str) -> Option<Vec<Record>> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let list = json
        .pointer("/data/song/itemlist")
        .or_else(|| json.pointer("/data/song/list"))?
        .as_array()?;
    Some(
        list.iter()
            .filter_map(|it| {
                let text = |v: Option<&serde_json::Value>| {
                    v.and_then(|v| v.as_str()).unwrap_or("").trim().to_string()
                };
                let mid = text(it.get("songmid").or_else(|| it.get("mid")));
                let track_name = text(
                    it.get("songname")
                        .or_else(|| it.get("name"))
                        .or_else(|| it.get("title")),
                );
                if mid.is_empty() || track_name.is_empty() {
                    return None;
                }
                let artist_name = match it.get("singer").or_else(|| it.get("singers")) {
                    Some(serde_json::Value::Array(list)) => list
                        .iter()
                        .filter_map(|s| s.get("name").and_then(|n| n.as_str()))
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(", "),
                    Some(serde_json::Value::String(s)) => s.trim().to_string(),
                    _ => String::new(),
                };
                let mut album_name = text(it.get("albumname"));
                if album_name.is_empty() {
                    album_name = text(it.get("album").and_then(|a| a.get("name")));
                }
                let duration = it
                    .get("interval")
                    .and_then(|v| v.as_f64())
                    .or_else(|| it.get("duration").and_then(|v| v.as_f64()))
                    .unwrap_or(0.0);
                Some(Record {
                    track_name,
                    artist_name,
                    album_name,
                    duration,
                    synced_lyrics: None,
                    plain_lyrics: None,
                    amll_id: None,
                    qq_mid: Some(mid),
                    netease_id: None,
                    yt_video_id: None,
                    kugou_hash: None,
                })
            })
            .collect(),
    )
}

fn parse_qq_lyric(body: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let raw = json
        .get("lyric")
        .or_else(|| json.get("lyric_t"))
        .and_then(|v| v.as_str())?;
    let text = decode_entities(raw)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string();
    (!text.is_empty()).then_some(text)
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(pos) = s[i..].find('&') {
        let start = i + pos;
        out.push_str(&s[i..start]);
        let rest = &s[start..];
        let Some(end) = rest
            .char_indices()
            .skip(1)
            .take(10)
            .find(|&(_, c)| c == ';')
            .map(|(idx, _)| idx)
        else {
            out.push('&');
            i = start + 1;
            continue;
        };
        let ent = &rest[1..end];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => {
                ent[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(c) = decoded {
            out.push(c);
            i = start + end + 1;
        } else {
            out.push('&');
            i = start + 1;
        }
    }
    out.push_str(&s[i..]);
    out
}

fn qq_search_agent(agent: &ureq::Agent, query: &str) -> (bool, Option<Vec<Record>>) {
    let Some((status, body)) =
        request_with_referer(agent, &qq_search_url(query), "https://y.qq.com/")
    else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    (true, parse_qq_search(&body))
}

pub fn search_qq(query: &str) -> Option<Vec<Record>> {
    qq_search_agent(&agent(), query).1
}

fn qq_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    let (mut reached, mut recs) = qq_search_agent(agent, &search_query(key));
    if recs.as_ref().is_none_or(|r| r.is_empty()) && !key.artist.is_empty() {
        let (r, found) = qq_search_agent(agent, &key.title);
        reached |= r;
        recs = found;
    }
    if !reached {
        return (false, None);
    }
    let Some(recs) = recs else {
        return (true, None);
    };
    let best = recs
        .iter()
        .filter(|r| title_match(r, &key.title) > 0.0)
        .map(|r| {
            (
                score(r, &key.title, &key.artist, key.series.as_deref(), key.duration_s),
                r,
            )
        })
        .filter(|(s, _)| *s >= 0.5)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, r)| r);
    let Some(mid) = best.and_then(|r| r.qq_mid.as_deref()) else {
        return (true, None);
    };
    let Some((status, body)) = request_with_referer(agent, &qq_lyric_url(mid), "https://y.qq.com/")
    else {
        return (true, None);
    };
    if status != 200 {
        return (true, None);
    }
    (true, parse_qq_lyric(&body))
}

/// Ambil LRC NetEase berdasarkan id (untuk pratinjau/pilihan manual).
pub fn fetch_netease_lrc(id: u64) -> Option<String> {
    let agent = agent();
    let url = format!("https://music.163.com/api/song/lyric?id={id}&lv=1&kv=1&tv=-1");
    let (status, body) = request(&agent, &url)?;
    if status != 200 {
        return None;
    }
    netease_lrc(&body)
}

/// Ambil LRC QQ Music berdasarkan songmid (untuk pratinjau/pilihan manual).
pub fn fetch_qq_lrc(mid: &str) -> Option<String> {
    let agent = agent();
    let (status, body) =
        request_with_referer(&agent, &qq_lyric_url(mid), "https://y.qq.com/")?;
    if status != 200 {
        return None;
    }
    parse_qq_lyric(&body)
}

/// Ambil TTML/LRC AMLL berdasarkan id (untuk pratinjau/pilihan manual).
pub fn fetch_amll_lrc(id: &str) -> Option<String> {
    let agent = agent();
    let url = format!("https://api.amll.dev/v1/lyrics/get?id={id}");
    let (status, body) = request(&agent, &url)?;
    if status != 200 {
        return None;
    }
    let json = serde_json::from_str::<serde_json::Value>(&body).ok()?;
    json_find_string(&json, &["lyrics", "ttml", "syncedLyrics"])
}

/// Ambil teks lirik untuk record sumber remote (NetEase/QQ/AMLL) tanpa
/// menyimpan; dipakai untuk mengisi pratinjau di jendela Cari Lagu.
pub fn fetch_remote_lrc(rec: &Record) -> Option<String> {
    if let Some(id) = &rec.amll_id {
        fetch_amll_lrc(id)
    } else if let Some(mid) = &rec.qq_mid {
        fetch_qq_lrc(mid)
    } else if let Some(id) = rec.netease_id {
        fetch_netease_lrc(id)
    } else if let Some(vid) = &rec.yt_video_id {
        ytmusic::fetch_lyrics(vid)
    } else if rec.kugou_hash.is_some() {
        kugou::fetch_record(rec)
    } else {
        None
    }
}

/// (jumlah file, total byte) cache lirik di disk.
pub fn cache_stats() -> (usize, u64) {
    let Ok(entries) = std::fs::read_dir(cache_dir()) else {
        return (0, 0);
    };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .fold((0, 0), |(n, b), m| (n + 1, b + m.len()))
}

fn clear_dir(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let files: Vec<_> = entries
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.path())
        .collect();
    let mut removed = 0;
    for path in files {
        if std::fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Hapus semua file cache lirik otomatis; lirik manual tidak tersentuh.
pub fn clear_cache() -> usize {
    clear_dir(&cache_dir())
}

/// Semua pasangan (nama file, isi) dari satu folder (.lrc dan sidecar .src).
pub fn dir_dump(dir: &Path) -> BTreeMap<String, String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_lrc = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lrc") || e.eq_ignore_ascii_case("src"));
        if !is_lrc || !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Ok(text) = std::fs::read_to_string(&path) {
            out.insert(name.to_string(), text);
        }
    }
    out
}

/// Tulis semua pasangan (nama file, isi) ke folder; buat folder bila belum ada.
pub fn dir_restore(dir: &Path, files: &BTreeMap<String, String>) -> usize {
    if std::fs::create_dir_all(dir).is_err() {
        return 0;
    }
    let mut written = 0;
    for (name, text) in files {
        let Some(fname) = Path::new(name).file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if fname != name || name.is_empty() {
            continue;
        }
        if std::fs::write(dir.join(name), text).is_ok() {
            written += 1;
        }
    }
    written
}

fn prune_dir(dir: &Path, now: SystemTime, max_age: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let files: Vec<_> = entries
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.path())
        .collect();
    let mut removed = 0;
    for path in files {
        let Ok(modified) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
            continue;
        };
        let Ok(age) = now.duration_since(modified) else {
            continue;
        };
        if age > max_age && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Hapus file cache otomatis ber-mtime > 30 hari. Manual tidak tersentuh.
pub fn prune_cache() -> usize {
    prune_dir(
        &cache_dir(),
        SystemTime::now(),
        Duration::from_secs(30 * 24 * 60 * 60),
    )
}

const DRAFT_TTL_MS: u64 = 7 * 24 * 60 * 60 * 1000;

#[derive(Serialize, Deserialize)]
struct Draft {
    updated_at: u64,
    text: String,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn save_draft_at(dir: &Path, key: &TrackKey, text: &str, now_ms: u64) {
    let path = draft_path_in(dir, key);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let draft = Draft {
        updated_at: now_ms,
        text: text.to_string(),
    };
    if let Ok(json) = serde_json::to_string(&draft) {
        let _ = std::fs::write(path, json);
    }
}

fn load_draft_at(dir: &Path, key: &TrackKey, now_ms: u64) -> Option<String> {
    let path = draft_path_in(dir, key);
    let json = std::fs::read_to_string(&path).ok()?;
    let draft: Draft = match serde_json::from_str(&json) {
        Ok(d) => d,
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            return None;
        }
    };
    if now_ms.saturating_sub(draft.updated_at) > DRAFT_TTL_MS {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    Some(draft.text)
}

fn clear_draft_at(dir: &Path, key: &TrackKey) {
    let _ = std::fs::remove_file(draft_path_in(dir, key));
}

pub fn save_draft(key: &TrackKey, text: &str) {
    save_draft_at(&draft_dir(), key, text, now_ms());
}

pub fn load_draft(key: &TrackKey) -> Option<String> {
    load_draft_at(&draft_dir(), key, now_ms())
}

pub fn clear_draft(key: &TrackKey) {
    clear_draft_at(&draft_dir(), key);
}

fn fetch_provider(name: &str, key: &TrackKey) -> (Lookup, Option<(String, String)>) {
    let agent = agent();
    let (label, provider): (&str, Provider) = match name {
        "boidu" => ("Boidu", boidu_get),
        "amll" => ("AMLL", amll_get),
        _ => ("LRCLIB", lrclib_get),
    };
    let (reached, lrc) = provider(&agent, key);
    if let Some(lrc) = lrc {
        if let Some(mut l) = parse_checked(&lrc) {
            l.source = label.into();
            return (Lookup::Found(l), Some((lrc, label.to_string())));
        }
    }
    (if reached { Lookup::Missing } else { Lookup::Failed }, None)
}

/// Ambil ulang lirik dari satu sumber saja (pilihan manual), lalu simpan ke
/// cache lagu ini supaya menang atas hasil otomatis berikutnya.
pub fn fetch_from(name: &str, key: &TrackKey) -> Lookup {
    let (got, hit) = fetch_provider(name, key);
    if let Some((lrc, label)) = hit {
        store_cache(key, &lrc, &label);
    }
    got
}

/// Seperti `fetch_from`, tapi tidak menimpa cache (dipakai probe romanisasi).
pub fn fetch_from_uncached(name: &str, key: &TrackKey) -> Lookup {
    fetch_provider(name, key).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fl-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn test_key(title: &str) -> TrackKey {
        TrackKey {
            title: title.into(),
            artist: "Artis".into(),
            album: String::new(),
            duration_s: Some(200),
            series: None,
        }
    }

    #[test]
    fn manual_wins_over_auto_cache() {
        let root = test_dir("manual-wins");
        let manual = root.join("manual");
        let cache = root.join("cache");
        let key = test_key("Butterfly");
        store_at(&cache_path_in(&cache, &key), "[00:01.00] otomatis", "LRCLIB");
        save_manual_in(&manual, &key, "[00:01.00] manual", "Manual");

        match local_lookup(&key, &manual, &cache).expect("harus menemukan lirik") {
            Lookup::Found(l) => {
                assert_eq!(l.lines[0].text, "manual");
                assert_eq!(l.source, "Manual");
            }
            _ => panic!("harus Found"),
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_cache_keeps_manual_and_manual_can_be_removed() {
        let root = test_dir("clear-cache");
        let manual = root.join("manual");
        let cache = root.join("cache");
        let key = test_key("Butterfly");
        store_at(&cache_path_in(&cache, &key), "[00:01.00] otomatis", "LRCLIB");
        save_manual_in(&manual, &key, "[00:01.00] manual", "Manual");

        assert_eq!(clear_dir(&cache), 2);
        assert!(read_at(&cache_path_in(&cache, &key)).is_none());
        assert!(read_at(&manual_path_in(&manual, &key)).is_some());

        assert!(clear_manual_in(&manual, &key));
        assert!(!manual_path_in(&manual, &key).exists());
        assert!(!clear_manual_in(&manual, &key));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_dump_restore_roundtrips_identically() {
        let root = test_dir("backup");
        let src = root.join("cache");
        let dst = root.join("restore");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("aaaaaaaaaaaaaaaa.lrc"), "[00:01.00] satu").unwrap();
        std::fs::write(src.join("bbbbbbbbbbbbbbbb.lrc"), "[00:02.00] dua").unwrap();
        std::fs::write(src.join("aaaaaaaaaaaaaaaa.src"), "LRCLIB").unwrap();

        let dump = dir_dump(&src);
        assert_eq!(dump.len(), 3);
        assert_eq!(
            dump.get("aaaaaaaaaaaaaaaa.src").map(String::as_str),
            Some("LRCLIB")
        );
        assert_eq!(dir_restore(&dst, &dump), 3);
        assert_eq!(dir_dump(&dst), dump);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prune_removes_old_cache_keeps_fresh_and_manual() {
        let root = test_dir("prune");
        let cache = root.join("cache");
        let manual = root.join("manual");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&manual).unwrap();
        let old = cache.join("old.lrc");
        let fresh = cache.join("fresh.lrc");
        let manual_old = manual.join("old.lrc");
        for p in [&old, &fresh, &manual_old] {
            std::fs::write(p, "[00:01.00] x").unwrap();
        }
        let now = SystemTime::now();
        let old_time = now - Duration::from_secs(40 * 24 * 60 * 60);
        for p in [&old, &manual_old] {
            std::fs::OpenOptions::new()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(old_time)
                .unwrap();
        }

        assert_eq!(
            prune_dir(&cache, now, Duration::from_secs(30 * 24 * 60 * 60)),
            1
        );
        assert!(!old.exists());
        assert!(fresh.exists());
        assert!(manual_old.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn draft_roundtrips_and_expires_after_seven_days() {
        let root = test_dir("draft");
        let key = test_key("Draft");
        assert_eq!(load_draft_at(&root, &key, 10), None);

        save_draft_at(&root, &key, "[00:01.00] halo", 1_000);
        assert_eq!(
            load_draft_at(&root, &key, 2_000).as_deref(),
            Some("[00:01.00] halo")
        );

        save_draft_at(&root, &key, "[00:02.00] baru", 3_000);
        assert_eq!(
            load_draft_at(&root, &key, 4_000).as_deref(),
            Some("[00:02.00] baru")
        );
        assert_eq!(
            load_draft_at(&root, &key, 3_000 + DRAFT_TTL_MS).as_deref(),
            Some("[00:02.00] baru")
        );
        assert_eq!(load_draft_at(&root, &key, 3_000 + DRAFT_TTL_MS + 1), None);
        assert!(!draft_path_in(&root, &key).exists());

        save_draft_at(&root, &key, "x", 10);
        clear_draft_at(&root, &key);
        assert_eq!(load_draft_at(&root, &key, 11), None);
        let _ = std::fs::remove_dir_all(&root);
    }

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
    fn index_at_picks_active_line() {
        let l = parse_lrc("[00:01.00] one\n[00:02.00] two\n");
        assert_eq!(l.index_at(Duration::from_millis(2_500)), Some(1));
        assert_eq!(l.index_at(Duration::from_millis(500)), None);
        assert_eq!(Lyrics::default().index_at(Duration::from_secs(1)), None);
    }

    #[test]
    fn line_end_uses_next_start_then_last_gap() {
        let l = parse_lrc("[00:01.00] one\n[00:04.00] two\n");
        assert_eq!(l.line_end(0), Some(Duration::from_secs(4)));
        // Baris terakhir: jarak 3 dtk ke baris sebelumnya (batas 3–10 dtk).
        assert_eq!(l.line_end(1), Some(Duration::from_secs(7)));
        assert_eq!(l.line_end(2), None);
        // Lirik satu baris: tidak ada perkiraan durasi.
        let single = parse_lrc("[00:05.00] only\n");
        assert_eq!(single.line_end(0), None);
    }

    #[test]
    fn line_end_fills_long_mid_song_gap() {
        // Jeda 20 dtk setelah baris pendek: baris dianggap selesai setelah
        // perkiraan durasinya (1,5 + 5*0,35 = 3,25 dtk), bukan menunggu 20 dtk.
        let l = parse_lrc("[00:01.00] short\n[00:21.00] next\n");
        assert_eq!(l.line_end(0), Some(Duration::from_millis(4_250)));
        // Jeda normal (5 dtk) tetap menunggu baris berikutnya.
        let short_gap = parse_lrc("[00:01.00] short\n[00:06.00] next\n");
        assert_eq!(short_gap.line_end(0), Some(Duration::from_secs(6)));
    }

    #[test]
    fn line_end_waits_for_held_last_note_before_dots() {
        // "dirimuuu": suku kata terakhir ditahan sampai 7,5 dtk, baris
        // berikutnya baru di 14 dtk. Dulu baris dianggap selesai di ~3 dtk
        // (titik muncul saat masih dinyanyikan); sekarang pakai `end` kata.
        let l = parse_checked(
            "<tt><body><div>\
             <p begin=\"00:01.000\" end=\"00:08.500\">\
             <span begin=\"00:01.000\" end=\"00:02.000\">di</span>\
             <span begin=\"00:02.000\" end=\"00:05.500\">ri</span>\
             <span begin=\"00:05.500\" end=\"00:07.500\">mu</span></p>\
             <p begin=\"00:14.000\"><span begin=\"00:14.000\">next</span></p>\
             </div></body></tt>",
        )
        .unwrap();
        assert_eq!(l.line_end(0), Some(Duration::from_millis(8_000)));
        // Titik yang cuma akan tampil 2,5 dtk (< 3 dtk) tidak ditampilkan:
        // baris tetap tampil sampai baris berikutnya mulai.
        let short_gap = parse_checked(
            "<tt><body><div>\
             <p begin=\"00:01.000\"><span begin=\"00:01.000\" end=\"00:03.000\">a</span></p>\
             <p begin=\"00:06.000\"><span begin=\"00:06.000\">b</span></p>\
             </div></body></tt>",
        )
        .unwrap();
        assert_eq!(short_gap.line_end(0), Some(Duration::from_secs(6)));
        // Pas 3 dtk titik boleh tampil (batasnya >= 3 dtk).
        let exactly = parse_checked(
            "<tt><body><div>\
             <p begin=\"00:01.000\"><span begin=\"00:01.000\" end=\"00:03.000\">a</span></p>\
             <p begin=\"00:06.500\"><span begin=\"00:06.500\">b</span></p>\
             </div></body></tt>",
        )
        .unwrap();
        assert_eq!(exactly.line_end(0), Some(Duration::from_millis(3_500)));
        // Tanpa `end` kata (lane-sync), jeda panjang tetap pakai perkiraan.
        let plain = parse_lrc("[00:01.00] short\n[00:21.00] next\n");
        assert_eq!(plain.line_end(0), Some(Duration::from_millis(4_250)));
    }

    #[test]
    fn line_end_clamps_provider_end_to_next_line() {
        let l = parse_checked(
            "<tt><body><div>\
             <p begin=\"00:01.000\"><span begin=\"00:01.000\" end=\"00:03.000\">a</span></p>\
             <p begin=\"00:03.000\"><span begin=\"00:03.000\" end=\"00:04.000\">b</span></p>\
             </div></body></tt>",
        )
        .unwrap();
        // 3,0 dtk + ekor 0,5 dtk melewati baris berikutnya -> potong di 3,0.
        assert_eq!(l.line_end(0), Some(Duration::from_secs(3)));
        assert_eq!(l.line_end(1), Some(Duration::from_millis(4_500)));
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

    #[test]
    fn parsers_ost_title_dan_seri() {
        assert_eq!(
            parse_ost_title("Digimon OST - Butterfly"),
            ("Butterfly".to_string(), Some("Digimon".to_string()))
        );
        assert_eq!(
            parse_ost_title("Butterfly - Digimon OST"),
            ("Butterfly".to_string(), Some("Digimon".to_string()))
        );
        assert_eq!(
            parse_ost_title("Butterfly (Digimon OST)"),
            ("Butterfly".to_string(), Some("Digimon".to_string()))
        );
        assert_eq!(
            parse_ost_title("Butterfly"),
            ("Butterfly".to_string(), None)
        );
    }

    #[test]
    fn parse_track_full_membawa_seri_ost() {
        let (t, a, s) = parse_track_full("Digimon OST - Butterfly", "Kouji Wada");
        assert_eq!(
            (t.as_str(), a.as_str(), s.as_deref()),
            ("Butterfly", "Kouji Wada", Some("Digimon"))
        );
        let (t, a, s) = parse_track_full("Butterfly - Digimon OST", "FLOW Official YouTube Channel");
        assert_eq!(
            (t.as_str(), a.as_str(), s.as_deref()),
            ("Butterfly", "FLOW", Some("Digimon"))
        );
        let (t, a, s) = parse_track_full("Butterfly (Digimon OST)", "Animania Soundtrack");
        assert_eq!(
            (t.as_str(), a.as_str(), s.as_deref()),
            ("Butterfly", "", Some("Digimon"))
        );
        // Tanpa penanda OST: perilaku parse_track lama.
        let (t, a, s) = parse_track_full("Tulus - Hati-Hati di Jalan (Official Video)", "");
        assert_eq!(
            (t.as_str(), a.as_str(), s.as_deref()),
            ("Hati-Hati di Jalan", "Tulus", None)
        );
    }

    #[test]
    fn parse_track_abaikan_channel_generik_dan_pakai_channel_resmi() {
        assert_eq!(
            parse_track("vampire", "Animania Soundtrack"),
            ("vampire".to_string(), String::new())
        );
        assert_eq!(
            parse_track("vampire", "FLOW Official YouTube Channel"),
            ("vampire".to_string(), "FLOW".to_string())
        );
    }

    #[test]
    fn parsers_artis_dari_channel_smtc() {
        assert_eq!(parse_channel_artist("Animania Soundtrack"), None);
        assert_eq!(parse_channel_artist("Anime OST"), None);
        assert_eq!(parse_channel_artist("Various Artists"), None);
        assert_eq!(
            parse_channel_artist("FLOW Official YouTube Channel"),
            Some("FLOW".to_string())
        );
        assert_eq!(
            parse_channel_artist("FLOW - Topic"),
            Some("FLOW".to_string())
        );
        assert_eq!(
            parse_channel_artist("ArianaGrandeVEVO"),
            Some("Ariana Grande".to_string())
        );
        assert_eq!(
            parse_channel_artist("ArtistVEVO - Topic"),
            Some("Artist".to_string())
        );
        assert_eq!(parse_channel_artist("Vevo Official YouTube Channel"), None);
    }

    #[test]
    fn parsers_ost_title_penanda_lain_dan_bracket_noise() {
        assert_eq!(
            parse_ost_title("Naruto Soundtrack - Wind"),
            ("Wind".to_string(), Some("Naruto".to_string()))
        );
        assert_eq!(
            parse_ost_title("Wind (Naruto Theme Song)"),
            ("Wind".to_string(), Some("Naruto".to_string()))
        );
        assert_eq!(
            parse_ost_title("butterfly (digimon ost)"),
            ("butterfly".to_string(), Some("digimon".to_string()))
        );
        assert_eq!(
            parse_ost_title("Butterfly (Digimon OST) (Live)"),
            ("Butterfly".to_string(), Some("Digimon".to_string()))
        );
        assert_eq!(
            parse_ost_title("Butterfly (Official Video)"),
            ("Butterfly (Official Video)".to_string(), None)
        );
    }

    #[test]
    fn track_title_first_gets_swapped_for_lyrics_channel() {
        // Channel lirik: "Judul - Artis (Lyrics)", nama channel memuat artis.
        let (t, a) = parse_track(
            "The Cure - Olivia Rodrigo (Lyrics)",
            "Olivia Rodrigo Melodies World",
        );
        assert_eq!((t.as_str(), a.as_str()), ("The Cure", "Olivia Rodrigo"));
        // Format biasa tidak dibalik.
        let (t, a) = parse_track("Olivia Rodrigo - The Cure", "Olivia Rodrigo");
        assert_eq!((t.as_str(), a.as_str()), ("The Cure", "Olivia Rodrigo"));
        // "- Topic" juga kekenal.
        let (t, a) = parse_track(
            "The Cure - Olivia Rodrigo (Lyrics)",
            "Olivia Rodrigo - Topic",
        );
        assert_eq!((t.as_str(), a.as_str()), ("The Cure", "Olivia Rodrigo"));
        // Tanpa pemisah: judul apa adanya.
        let (t, a) = parse_track("vampire", "Olivia Rodrigo");
        assert_eq!((t.as_str(), a.as_str()), ("vampire", "Olivia Rodrigo"));
    }

    #[test]
    fn ranks_title_matches_before_artist_then_duration() {
        let mut list: Vec<Record> = serde_json::from_str(
            r#"[
             {"trackName":"The Cure","artistName":"Olivia Rodrigo","duration":400,"syncedLyrics":"[00:01.00] a"},
             {"trackName":"deja vu","artistName":"Olivia Rodrigo","duration":200,"syncedLyrics":"[00:01.00] b"},
             {"trackName":"The Cure","artistName":"Olivia Rodrigo","duration":205,"syncedLyrics":"[00:01.00] c"}
            ]"#,
        )
        .unwrap();
        rank_records(&mut list, "the cure", Some(200));
        assert_eq!(list[0].duration, 205.0);
        assert_eq!(list[1].duration, 400.0);
        assert_eq!(list[2].track_name, "deja vu");
    }

    #[test]
    fn strips_topic_from_smtc_artist() {
        assert_eq!(clean_artist("Goliath - Topic"), Some("Goliath".into()));
        assert_eq!(clean_artist("Goliath"), Some("Goliath".into()));
        assert_eq!(clean_artist("Topic"), None);
        assert_eq!(clean_artist("  "), None);
    }

    const RESULTS: &str = r#"[
     {"trackName":"A","artistName":"X","duration":200,"syncedLyrics":null},
     {"trackName":"A","artistName":"X","duration":201,"syncedLyrics":"[00:01.00] hi"},
     {"trackName":"A","artistName":"X","duration":260,"syncedLyrics":"[00:01.00] wrong"}
    ]"#;

    fn recs() -> Vec<Record> {
        serde_json::from_str(RESULTS).unwrap()
    }

    fn key(title: &str, artist: &str, duration_s: Option<u64>) -> TrackKey {
        TrackKey {
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration_s,
            series: None,
        }
    }

    #[test]
    fn picks_closest_with_synced_lyrics() {
        let best = pick_best(&recs(), &key("A", "X", Some(202))).unwrap();
        assert_eq!(best.duration, 201.0);
    }

    #[test]
    fn falls_back_to_nearest_duration() {
        let best = pick_best(&recs(), &key("A", "X", Some(400))).unwrap();
        assert_eq!(best.duration, 260.0);
    }

    #[test]
    fn pick_best_seri_pilih_durasi_terdekat_apa_pun_urutannya() {
        let mut recs = recs();
        recs.reverse();
        let best = pick_best(&recs, &key("A", "X", Some(300))).unwrap();
        assert_eq!(best.duration, 260.0);
    }

    #[test]
    fn ignores_records_without_synced() {
        let best = pick_best(&recs(), &key("A", "X", None)).unwrap();
        assert!(best.synced_lyrics.is_some());
    }

    #[test]
    fn skor_berbobot_judul_artis_durasi() {
        let a: Record = serde_json::from_str(
            r#"{"trackName":"Butterfly","artistName":"Kouji Wada","duration":180,"syncedLyrics":"[00:01.00] a"}"#,
        )
        .unwrap();
        let b: Record = serde_json::from_str(
            r#"{"trackName":"Butterfly","artistName":"Artis Salah","duration":180,"syncedLyrics":"[00:01.00] b"}"#,
        )
        .unwrap();
        let k = key("Butterfly", "Kouji Wada", Some(180));
        assert!(
            score(&a, &k.title, &k.artist, k.series.as_deref(), k.duration_s)
                > score(&b, &k.title, &k.artist, k.series.as_deref(), k.duration_s)
        );
    }

    #[test]
    fn seri_ost_menggantikan_artis_kosong() {
        let a: Record = serde_json::from_str(
            r#"{"trackName":"Butterfly","artistName":"Kouji Wada","albumName":"Digimon Adventure","duration":180,"syncedLyrics":"[00:01.00] a"}"#,
        )
        .unwrap();
        let b: Record = serde_json::from_str(
            r#"{"trackName":"Butterfly","artistName":"Kouji Wada","albumName":"Other","duration":180,"syncedLyrics":"[00:01.00] b"}"#,
        )
        .unwrap();
        let k = key("Digimon OST - Butterfly", "", Some(180));
        assert!(
            score(&a, &k.title, &k.artist, k.series.as_deref(), k.duration_s)
                > score(&b, &k.title, &k.artist, k.series.as_deref(), k.duration_s)
        );
    }

    #[test]
    fn hasil_synced_mengalahkan_non_synced() {
        let mut list: Vec<Record> = serde_json::from_str(
            r#"[
             {"trackName":"Butterfly","artistName":"Kouji Wada","duration":180,"syncedLyrics":null},
             {"trackName":"Butterfly","artistName":"Kouji Wada","duration":180,"syncedLyrics":"[00:01.00] a"}
             ]"#,
        )
        .unwrap();
        rank_records(&mut list, "Butterfly - Kouji Wada", Some(180));
        assert!(list[0].synced().is_some());
    }

    #[test]
    fn ambang_setengah_menolak_kecocokan_lemah() {
        let recs: Vec<Record> = serde_json::from_str(
            r#"[{"trackName":"Lagu Lain","artistName":"Artis Lain","duration":100,"syncedLyrics":"[00:01.00] a"}]"#,
        )
        .unwrap();
        let k = key("Butterfly", "Kouji Wada", Some(180));
        assert!(pick_best(&recs, &k).is_none());
    }

    #[test]
    fn kata_pendek_tidak_cocok_di_dalam_kata_lain() {
        let rec: Record = serde_json::from_str(
            r#"{"trackName":"Goodbye","artistName":"X","duration":180,"syncedLyrics":"[00:01.00] a"}"#,
        )
        .unwrap();
        let k = key("GO", "X", Some(180));
        assert!(
            score(&rec, &k.title, &k.artist, k.series.as_deref(), k.duration_s) < 0.8,
            "kata 'go' tidak boleh dianggap cocok dengan 'goodbye'"
        );
    }

    #[test]
    fn kata_panjang_boleh_cocok_sebagian() {
        let rec: Record = serde_json::from_str(
            r#"{"trackName":"残酷な天使のテーゼ","artistName":"X","duration":240,"syncedLyrics":"[00:01.00] a"}"#,
        )
        .unwrap();
        let k = key("残酷な天使", "X", Some(240));
        assert!(
            score(&rec, &k.title, &k.artist, k.series.as_deref(), k.duration_s) >= 0.9,
            "kata panjang (>= 4 huruf) boleh cocok sebagai bagian kata"
        );
    }

    #[test]
    fn tanda_baca_tidak_menghalangi_cocok_judul() {
        let rec: Record = serde_json::from_str(
            r#"{"trackName":"GO!!!","artistName":"FLOW","duration":215,"syncedLyrics":"[00:01.00] a"}"#,
        )
        .unwrap();
        let k = key("GO!!! Special Anime Movie", "FLOW", Some(215));
        assert!(
            score(&rec, &k.title, &k.artist, k.series.as_deref(), k.duration_s) >= 0.6,
            "tanda baca di judul tidak boleh menggagalkan kecocokan"
        );
    }

    #[test]
    fn ambang_menolak_judul_tanpa_kata_cocok() {
        let recs: Vec<Record> = serde_json::from_str(
            r#"[{"trackName":"Sign","artistName":"FLOW","duration":215,"syncedLyrics":"[00:01.00] a"}]"#,
        )
        .unwrap();
        let k = key("GO!!! Special Anime Movie", "FLOW", Some(215));
        assert!(pick_best(&recs, &k).is_none());
    }

    #[test]
    fn kasus_nyata_digimon_lewat_parse_track() {
        let (title, artist, series) =
            parse_track_full("Digimon OST - Butterfly", "Animania Soundtrack");
        assert_eq!((artist.as_str(), series.as_deref()), ("", Some("Digimon")));
        let recs: Vec<Record> = serde_json::from_str(
            r#"[
             {"trackName":"Butterfly","artistName":"Kouji Wada","albumName":"Digimon Adventure","duration":181,"syncedLyrics":"[00:01.00] a"},
             {"trackName":"Butterfly","artistName":"Someone Else","albumName":"Other","duration":180,"syncedLyrics":"[00:01.00] b"}
             ]"#,
        )
        .unwrap();
        let key = TrackKey {
            title,
            artist,
            album: String::new(),
            duration_s: Some(180),
            series,
        };
        assert_eq!(pick_best(&recs, &key).unwrap().artist_name, "Kouji Wada");
    }

    #[test]
    fn kasus_nyata_digimon_ost_butterfly() {
        let recs: Vec<Record> = serde_json::from_str(
            r#"[
             {"trackName":"Butterfly","artistName":"Kouji Wada","albumName":"Digimon Adventure","duration":181,"syncedLyrics":"[00:01.00] a"},
             {"trackName":"Butterfly","artistName":"Someone Else","albumName":"Other","duration":180,"syncedLyrics":"[00:01.00] b"}
             ]"#,
        )
        .unwrap();
        let best = pick_best(&recs, &key("Digimon OST - Butterfly", "Kouji Wada", Some(180)))
            .unwrap();
        assert_eq!(best.artist_name, "Kouji Wada");
        let best = pick_best(&recs, &key("Digimon OST - Butterfly", "", Some(180))).unwrap();
        assert_eq!(best.artist_name, "Kouji Wada");
    }

    #[test]
    fn kasus_nyata_flow_go_special_anime_movie() {
        let recs: Vec<Record> = serde_json::from_str(
            r#"[
             {"trackName":"GO!!!","artistName":"FLOW","duration":215,"syncedLyrics":"[00:01.00] a"},
             {"trackName":"GO!!!","artistName":"FLOW","duration":216,"syncedLyrics":null},
             {"trackName":"Sign","artistName":"FLOW","duration":215,"syncedLyrics":"[00:01.00] b"}
             ]"#,
        )
        .unwrap();
        let best =
            pick_best(&recs, &key("GO!!! Special Anime Movie", "FLOW", Some(215))).unwrap();
        assert_eq!(best.track_name, "GO!!!");
        assert!(best.synced().is_some());
    }

    #[test]
    fn record_preview_uses_timestamps_or_plain_lines() {
        let synced: Record = serde_json::from_str(
            r#"{"trackName":"A","artistName":"X","duration":200,"syncedLyrics":"[00:01.00] hi"}"#,
        )
        .unwrap();
        assert_eq!(synced.preview(), vec![("00:01.00".into(), "hi".into())]);

        let plain: Record = serde_json::from_str(
            r#"{"trackName":"A","artistName":"X","duration":200,"plainLyrics":"one\ntwo"}"#,
        )
        .unwrap();
        assert_eq!(plain.preview().len(), 2);
        assert_eq!(plain.preview()[0].0, "");
        assert!(plain.synced().is_none());
    }

    #[test]
    #[ignore] // butuh jaringan; jalankan manual: cargo test live_word_provider -- --ignored
    fn live_word_provider() {
        let key = TrackKey {
            title: "Masih Disini Masih Denganmu".into(),
            artist: "Goliath".into(),
            album: String::new(),
            duration_s: None,
            series: None,
        };
        let (reached, hit) = race_providers(&key);
        assert!(reached, "tidak ada provider menjawab");
        let (_, lrc) = hit.expect("ada yang menjawab tapi tanpa lirik");
        assert!(
            lrc.trim_start().starts_with("<tt"),
            "harus TTML kata-per-kata dari provider baru, dapat: {}",
            &lrc[..lrc.len().min(80)]
        );
        let lyrics = parse_checked(&lrc).expect("TTML harus ter-parse");
        assert!(lyrics.lines[0].words.len() > 1, "harus ada kata ber-timestamp");
    }

    #[test]
    fn lookup_marks_network_error_as_failed() {
        assert!(matches!(lookup_from_get(None).0, Lookup::Failed));
    }

    #[test]
    fn lookup_marks_reachable_empty_as_missing() {
        assert!(matches!(lookup_from_get(Some((404, String::new()))).0, Lookup::Missing));
        assert!(matches!(lookup_from_get(Some((200, "[]".into()))).0, Lookup::Missing));
    }

    #[test]
    fn lookup_finds_synced_and_returns_raw_lrc() {
        let body = r#"{"trackName":"A","artistName":"X","syncedLyrics":"[00:01.00] hi"}"#;
        let (got, lrc) = lookup_from_get(Some((200, body.into())));
        assert!(matches!(got, Lookup::Found(_)));
        assert_eq!(lrc.as_deref(), Some("[00:01.00] hi"));
    }

    #[test]
    fn race_prefers_higher_priority_within_grace() {
        let (tx, rx) = mpsc::channel();
        // Hasil cepat tapi miskin (indeks 4) masuk dulu, lalu yang kaya (3).
        tx.send((4, true, Some("[00:01.00] polos".to_string()))).unwrap();
        tx.send((3, true, Some("[00:01.00] kaya".to_string()))).unwrap();
        drop(tx);
        let (_, got) = collect_best(
            &rx,
            2,
            Duration::from_millis(50),
            Instant::now() + Duration::from_secs(1),
            |l| l.contains("polos") || l.contains("kaya"),
        );
        assert_eq!(got.as_deref(), Some("[00:01.00] kaya"));
    }

    #[test]
    fn race_skips_invalid_hit() {
        let (tx, rx) = mpsc::channel();
        tx.send((1, true, Some("bukan lirik".to_string()))).unwrap();
        tx.send((2, true, Some("[00:01.00] ok".to_string()))).unwrap();
        drop(tx);
        let (_, got) = collect_best(
            &rx,
            2,
            Duration::from_millis(50),
            Instant::now() + Duration::from_secs(1),
            |l| parse_checked(l).is_some(),
        );
        assert_eq!(got.as_deref(), Some("[00:01.00] ok"));
    }

    #[test]
    fn parse_checked_rejects_plain_text_and_accepts_bom() {
        assert!(parse_checked("lirik tanpa waktu\n").is_none());
        assert_eq!(parse_checked("\u{feff}[00:01.00] halo").unwrap().lines.len(), 1);
    }

    #[test]
    fn preview_lines_parses_lrc_and_rejects_empty() {
        assert_eq!(
            preview_lines("[00:01.00] halo"),
            vec![("00:01.00".into(), "halo".into())]
        );
        assert!(preview_lines("").is_empty());
        assert!(preview_lines("tanpa timestamp").is_empty());
    }

    #[test]
    fn reads_netease_song_and_lyric() {
        let search = r#"{"result":{"songs":[{"id":451703096},{"id":1}]}}"#;
        assert_eq!(netease_id(search), Some(451703096));
        assert_eq!(netease_id("{}"), None);

        let lyric = r#"{"lrc":{"lyric":"[00:01.000] hi"}}"#;
        assert_eq!(netease_lrc(lyric).as_deref(), Some("[00:01.000] hi"));
        assert_eq!(netease_lrc(r#"{"lrc":{"lyric":""}}"#), None);
    }

    #[test]
    fn parse_query_memecah_judul_artis() {
        assert_eq!(
            parse_query("Judul - Artis"),
            vec!["Judul Artis", "Judul", "Artis"]
        );
        assert_eq!(parse_query("Judul"), vec!["Judul"]);
        assert_eq!(
            parse_query("a - b - c"),
            vec!["a b - c", "a", "b - c"]
        );
        assert_eq!(
            parse_query("  Judul - Artis  "),
            vec!["Judul Artis", "Judul", "Artis"]
        );
        assert_eq!(parse_query("Sama - Sama"), vec!["Sama Sama", "Sama"]);
        assert!(parse_query("   ").is_empty());
    }

    #[test]
    fn parse_fields_memecah_judul_dan_artis() {
        assert_eq!(
            parse_fields("Judul", "Artis"),
            vec!["Judul Artis", "Judul", "Artis"]
        );
        assert_eq!(parse_fields("Judul", ""), vec!["Judul"]);
        assert_eq!(parse_fields("", "Artis"), vec!["Artis"]);
        assert_eq!(parse_fields(" Judul ", " Artis "), vec!["Judul Artis", "Judul", "Artis"]);
        assert_eq!(parse_fields("Sama", "sama"), vec!["Sama sama", "Sama"]);
        assert!(parse_fields("  ", "  ").is_empty());
    }

    #[test]
    fn parse_netease_search_keeps_fields_for_list() {
        let body = r#"{"result":{"songs":[
            {"id":1,"name":"Butterfly","ar":[{"name":"Kouji Wada"},{"name":"A"}],"al":{"name":"Digimon"},"dt":205000},
            {"id":2,"name":"GO!!!","artists":[{"name":"FLOW"}],"album":{"name":"Naruto"},"duration":239000},
            {"id":3,"name":"","ar":[]}
        ]}}"#;
        let recs = parse_netease_search(body).expect("bentuk respons valid");
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].track_name, "Butterfly");
        assert_eq!(recs[0].artist_name, "Kouji Wada, A");
        assert_eq!(recs[0].album_name, "Digimon");
        assert_eq!(recs[0].duration, 205.0);
        assert_eq!(recs[0].netease_id, Some(1));
        assert_eq!(recs[1].track_name, "GO!!!");
        assert_eq!(recs[1].artist_name, "FLOW");
        assert_eq!(recs[1].album_name, "Naruto");
        assert_eq!(recs[1].duration, 239.0);
        assert_eq!(recs[1].netease_id, Some(2));
        assert_eq!(parse_netease_search("{}"), None);
    }

    #[test]
    fn parse_qq_search_maps_song_list() {
        let body = r#"{"code":0,"data":{"song":{"list":[
            {"songmid":"0039MnYb0qxYhV","songname":"Butterfly","singer":[{"name":"Kouji Wada"}],"albumname":"Digimon","interval":205},
            {"mid":"m2","name":"GO!!!","singer":[{"name":"FLOW"}],"album":{"name":"Naruto"},"interval":239},
            {"songmid":"m3","songname":"","singer":[]}
        ]}}}"#;
        let recs = parse_qq_search(body).expect("bentuk respons valid");
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].track_name, "Butterfly");
        assert_eq!(recs[0].artist_name, "Kouji Wada");
        assert_eq!(recs[0].album_name, "Digimon");
        assert_eq!(recs[0].duration, 205.0);
        assert_eq!(recs[0].qq_mid.as_deref(), Some("0039MnYb0qxYhV"));
        assert_eq!(recs[1].track_name, "GO!!!");
        assert_eq!(recs[1].artist_name, "FLOW");
        assert_eq!(recs[1].album_name, "Naruto");
        assert_eq!(recs[1].qq_mid.as_deref(), Some("m2"));
        assert_eq!(parse_qq_search("{}"), None);

        let smartbox = r#"{"code":0,"data":{"song":{"itemlist":[
            {"docid":"1787696","id":"1787696","mid":"001sEbhd0t63wN","name":"Butter-Fly","singer":"和田光司"}
        ]}}}"#;
        let recs = parse_qq_search(smartbox).expect("bentuk smartbox valid");
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].track_name, "Butter-Fly");
        assert_eq!(recs[0].artist_name, "和田光司");
        assert_eq!(recs[0].qq_mid.as_deref(), Some("001sEbhd0t63wN"));
    }

    #[test]
    fn parse_qq_lyric_decodes_entities() {
        let body = r#"{"retcode":0,"lyric":"[00:01.00] halo&#10;[00:02.00] &amp; dunia&#39;s"}"#;
        assert_eq!(
            parse_qq_lyric(body).as_deref(),
            Some("[00:01.00] halo\n[00:02.00] & dunia's")
        );
        let body = r#"{"retcode":0,"lyric_t":"[00:03.00] teks"}"#;
        assert_eq!(parse_qq_lyric(body).as_deref(), Some("[00:03.00] teks"));
        let body = r#"{"retcode":0,"lyric":"[00:01.00] &日本語です"}"#;
        assert_eq!(
            parse_qq_lyric(body).as_deref(),
            Some("[00:01.00] &日本語です")
        );
        assert_eq!(parse_qq_lyric(r#"{"retcode":-1,"lyric":""}"#), None);
    }

    #[test]
    fn cache_key_is_stable_and_distinct() {
        let a = TrackKey {
            title: "A".into(),
            artist: "B".into(),
            album: String::new(),
            duration_s: Some(200),
            series: None,
        };
        let mut b = a.clone();
        assert_eq!(cache_path(&a), cache_path(&b));
        b.duration_s = Some(201);
        assert_ne!(cache_path(&a), cache_path(&b));
    }

    #[test]
    fn record_remote_yt_kugou_flags() {
        let yt: Record = serde_json::from_str(r#"{"trackName":"A","ytVideoId":"vid"}"#).unwrap();
        let kg: Record = serde_json::from_str(r#"{"trackName":"A","kugouHash":"hash"}"#).unwrap();
        for r in [&yt, &kg] {
            assert!(r.usable());
            assert!(!r.plain_only());
        }
        assert_eq!(yt.preview()[0].1, "Lirik YouTube Music diambil saat dipilih");
        assert_eq!(kg.preview()[0].1, "Lirik KuGou diambil saat dipilih");
        assert!(fetch_remote_lrc(&Record::default()).is_none());
    }

    #[test]
    fn providers_place_yt_kugou_after_word_sources_before_lrclib() {
        let names: Vec<&str> = PROVIDERS.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, [
            "Boidu", "LyricsPlus", "AMLL", "LRCMux", "YouTube Music", "KuGou",
            "LRCLIB", "LRCLIB", "Netease", "QQ Music",
        ]);
    }
}
