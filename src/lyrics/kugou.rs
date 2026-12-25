use serde_json::Value;

use super::{Record, TrackKey};

fn lrc_prefix_len(line: &str) -> Option<usize> {
    let rest = line.strip_prefix('[')?;
    let end = rest.find(']')?;
    let inner = &rest[..end];
    let (mm, tail) = inner.split_once(':')?;
    let (ss, frac) = tail.split_once('.')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if mm.len() == 2 && ss.len() == 2 && (frac.len() == 2 || frac.len() == 3)
        && digits(mm) && digits(ss) && digits(frac)
    {
        Some(end + 2)
    } else {
        None
    }
}

fn parse_search(body: &str) -> Option<Vec<Record>> {
    let json: Value = serde_json::from_str(body).ok()?;
    let info = json.get("data")?.get("info")?.as_array()?;
    Some(
        info.iter()
            .filter_map(|it| {
                let track_name = it.get("songname").and_then(Value::as_str)?.trim().to_string();
                let hash = it.get("hash").and_then(Value::as_str)?.trim().to_string();
                if track_name.is_empty() || hash.is_empty() {
                    return None;
                }
                Some(Record {
                    track_name,
                    artist_name: it.get("singername").and_then(Value::as_str).unwrap_or("").trim().to_string(),
                    album_name: it.get("album_name").and_then(Value::as_str).unwrap_or("").trim().to_string(),
                    duration: it.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
                    kugou_hash: Some(hash),
                    ..Record::default()
                })
            })
            .collect(),
    )
}

fn parse_candidates(body: &str) -> Option<Vec<(String, String)>> {
    let json: Value = serde_json::from_str(body).ok()?;
    let candidates = json.get("candidates")?.as_array()?;
    Some(
        candidates
            .iter()
            .filter_map(|c| {
                let id = match c.get("id")? {
                    Value::String(s) if !s.is_empty() => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => return None,
                };
                let accesskey = c.get("accesskey").and_then(Value::as_str)?;
                if accesskey.is_empty() {
                    return None;
                }
                Some((id, accesskey.to_string()))
            })
            .collect(),
    )
}

fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    let mut padded = false;
    for b in s.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            padded = true;
            continue;
        }
        if padded {
            return None;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn is_credit_line(line: &str) -> bool {
    let Some(prefix) = lrc_prefix_len(line) else {
        return false;
    };
    let text = &line[prefix..];
    let Some((pos, ch)) = text.char_indices().find(|(_, c)| *c == ':' || *c == '：') else {
        return false;
    };
    let before = &text[..pos];
    let after = &text[pos + ch.len_utf8()..];
    !before.contains('[') && !before.trim().is_empty() && !after.trim().is_empty()
}

fn strip_credits(lrc: &str) -> String {
    let lines: Vec<&str> = lrc
        .lines()
        .map(str::trim_end)
        .filter(|l| lrc_prefix_len(l).is_some())
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let len = lines.len();
    // Baris terakhir tidak ikut jendela awal supaya lirik pendek yang punya
    // kredit di kedua ujung tidak terpotong habis.
    let head_limit = len.saturating_sub(2).min(30);
    let mut start = 0;
    for (i, line) in lines.iter().enumerate().take(head_limit + 1) {
        if is_credit_line(line) {
            start = i + 1;
        }
    }
    if start >= len {
        return String::new();
    }
    let tail_from = len.saturating_sub(30).max(start);
    let mut end = len;
    for i in (tail_from..len).rev() {
        if is_credit_line(lines[i]) {
            end = i;
        } else if end < len {
            break;
        }
    }
    lines[start..end].join("\n")
}

fn is_instrumental_notice(lrc: &str) -> bool {
    let mut any = false;
    for line in lrc.lines() {
        let text = match lrc_prefix_len(line) {
            Some(n) => &line[n..],
            None => line,
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        any = true;
        let Some(pos) = text.find("纯音乐") else {
            return false;
        };
        if !text[pos + "纯音乐".len()..].contains("欣赏") {
            return false;
        }
    }
    any
}

fn parse_download(body: &str) -> Option<String> {
    let json: Value = serde_json::from_str(body).ok()?;
    let content = json.get("content").and_then(Value::as_str)?;
    let bytes = decode_base64(content)?;
    let raw = String::from_utf8(bytes).ok()?;
    let lrc = strip_credits(&raw);
    if lrc.trim().is_empty() || is_instrumental_notice(&lrc) {
        return None;
    }
    Some(lrc)
}

fn strip_parenthetical(s: &str) -> String {
    let mut out = String::new();
    let mut ascii_depth = 0usize;
    let mut wide_depth = 0usize;
    for c in s.chars() {
        match c {
            '(' => ascii_depth += 1,
            ')' => {
                if ascii_depth > 0 {
                    ascii_depth -= 1;
                } else {
                    out.push(c);
                }
            }
            '（' => wide_depth += 1,
            '）' => {
                if wide_depth > 0 {
                    wide_depth -= 1;
                } else {
                    out.push(c);
                }
            }
            _ if ascii_depth == 0 && wide_depth == 0 => out.push(c),
            _ => {}
        }
    }
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() { s.trim().to_string() } else { cleaned }
}

fn keyword(title: &str, artist: &str, album: &str) -> String {
    let title = strip_parenthetical(title);
    let artist = strip_parenthetical(artist);
    let mut kw = if artist.is_empty() {
        title
    } else {
        format!("{title} - {artist}")
    };
    let album = album.trim();
    if !album.is_empty() {
        kw.push(' ');
        kw.push_str(album);
    }
    kw.trim().to_string()
}

fn pick_hashes(recs: &[Record], duration_s: Option<u64>) -> Vec<String> {
    let mut items: Vec<(f64, usize, String)> = Vec::new();
    for (i, r) in recs.iter().enumerate() {
        let Some(hash) = r.kugou_hash.clone() else {
            continue;
        };
        if let Some(d) = duration_s {
            if r.duration <= 0.0 {
                continue;
            }
            let diff = (r.duration - d as f64).abs();
            if diff > 8.0 {
                continue;
            }
            items.push((diff, i, hash));
        } else {
            items.push((0.0, i, hash));
        }
    }
    if duration_s.is_some() {
        items.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    }
    items.into_iter().take(3).map(|(_, _, h)| h).collect()
}

fn search_agent(agent: &ureq::Agent, keyword: &str) -> (bool, Option<Vec<Record>>) {
    let url = format!(
        "https://mobileservice.kugou.com/api/v3/search/song?version=9108&plat=0&pagesize=8&showtype=0&keyword={}",
        super::enc(keyword)
    );
    let Some((status, body)) = super::request(agent, &url) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    (true, parse_search(&body))
}

fn lyrics_status(
    agent: &ureq::Agent,
    hash: Option<&str>,
    keyword: Option<&str>,
    duration_s: Option<u64>,
) -> (bool, Option<String>) {
    let mut url = String::from("https://lyrics.kugou.com/search?ver=1&man=yes&client=pc");
    if let Some(hash) = hash {
        url.push_str(&format!("&hash={}", super::enc(hash)));
    } else if let Some(kw) = keyword {
        url.push_str(&format!("&keyword={}", super::enc(kw)));
        if let Some(d) = duration_s.filter(|d| *d > 0) {
            url.push_str(&format!("&duration={}", d * 1000));
        }
    } else {
        return (false, None);
    }
    let Some((status, body)) = super::request(agent, &url) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    let Some((id, accesskey)) = parse_candidates(&body).and_then(|c| c.into_iter().next()) else {
        return (true, None);
    };
    let url = format!(
        "https://lyrics.kugou.com/download?fmt=lrc&charset=utf8&client=pc&ver=1&id={}&accesskey={}",
        super::enc(&id),
        super::enc(&accesskey)
    );
    let Some((status, body)) = super::request(agent, &url) else {
        return (true, None);
    };
    if status != 200 {
        return (true, None);
    }
    (true, parse_download(&body))
}

fn lyrics(
    agent: &ureq::Agent,
    hash: Option<&str>,
    keyword: Option<&str>,
    duration_s: Option<u64>,
) -> Option<String> {
    lyrics_status(agent, hash, keyword, duration_s).1
}

pub(super) fn search(query: &str) -> Option<Vec<Record>> {
    search_agent(&super::agent(), query).1
}

pub(super) fn fetch_record(rec: &Record) -> Option<String> {
    let agent = super::agent();
    let kw = keyword(&rec.track_name, &rec.artist_name, &rec.album_name);
    if let Some(hash) = rec.kugou_hash.as_deref() {
        if let Some(lrc) = lyrics(&agent, Some(hash), None, None) {
            return Some(lrc);
        }
    }
    let duration_s = (rec.duration > 0.0).then_some(rec.duration.round() as u64);
    lyrics(&agent, None, Some(&kw), duration_s)
}

pub(super) fn provider_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    let kw = keyword(&key.title, &key.artist, &key.album);
    let (mut reached, recs) = search_agent(agent, &kw);
    for hash in pick_hashes(recs.as_deref().unwrap_or(&[]), key.duration_s) {
        let (r, lrc) = lyrics_status(agent, Some(&hash), None, None);
        reached |= r;
        if let Some(lrc) = lrc {
            return (reached, Some(lrc));
        }
    }
    let (r, lrc) = lyrics_status(agent, None, Some(&kw), key.duration_s);
    (reached || r, lrc)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LRC_B64: &str = "W3RpOkp1ZHVsXQ0KW2FyOkFydGlzXQ0KW2J5Ol0NClswMDowMS4wMF3or43vvJpBDQpbMDA6MDIuMDBdSGFsbw0KWzAwOjAzLjAwXUR1bmlhDQpbMDA6MDQuMDBd57yW5puy77yaQw0K";
    const INST_B64: &str = "WzAwOjAxLjAwXee6r+mfs+S5kO+8jOivt+aso+i1jw0K";

    #[test]
    fn parse_search_maps_info_to_records() {
        let body = r#"{"data":{"info":[{"songname":"Tamally Maak","singername":"Amr Diab","album_name":"Tamally Maak","duration":272,"hash":"ba10d86301917752e3b41e16e45ad529"}]}}"#;
        let recs = parse_search(body).unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].track_name, "Tamally Maak");
        assert_eq!(recs[0].artist_name, "Amr Diab");
        assert_eq!(recs[0].album_name, "Tamally Maak");
        assert_eq!(recs[0].duration, 272.0);
        assert_eq!(recs[0].kugou_hash.as_deref(), Some("ba10d86301917752e3b41e16e45ad529"));
        assert!(parse_search("bukan json").is_none());
    }

    #[test]
    fn parse_candidates_accepts_string_or_number_id() {
        let body = r#"{"candidates":[{"id":"482410359","accesskey":"FF2B"},{"id":123,"accesskey":"ABC"}]}"#;
        assert_eq!(parse_candidates(body),
            Some(vec![("482410359".into(), "FF2B".into()), ("123".into(), "ABC".into())]));
        assert_eq!(parse_candidates(r#"{"candidates":[]}"#), Some(vec![]));
    }

    #[test]
    fn decode_base64_decodes_and_rejects_bad_input() {
        assert_eq!(decode_base64("WzAwOjAxLjAwXSBoYWxv").as_deref(), Some(&b"[00:01.00] halo"[..]));
        assert!(decode_base64("!!!").is_none());
    }

    #[test]
    fn parse_download_decodes_strips_credits_and_rejects_notice() {
        let body = format!(r#"{{"content":"{LRC_B64}"}}"#);
        assert_eq!(parse_download(&body).as_deref(), Some("[00:02.00]Halo\n[00:03.00]Dunia"));
        assert_eq!(parse_download(&format!(r#"{{"content":"{INST_B64}"}}"#)), None);
        assert_eq!(parse_download(r#"{"content":""}"#), None);
    }

    #[test]
    fn strip_credits_keeps_colon_deep_in_song() {
        let mut lrc = String::new();
        for i in 0..70 {
            if i == 35 { lrc.push_str("[00:35.00]Bagian: reff\n"); }
            else { lrc.push_str(&format!("[00:{:02}.00]baris {i}\n", i)); }
        }
        let out = strip_credits(&lrc);
        assert!(out.contains("Bagian: reff"));
        assert_eq!(out.lines().count(), 70);
    }

    #[test]
    fn instrumental_notice_only_when_all_lines_are_notice() {
        assert!(is_instrumental_notice("[00:01.00]纯音乐，请欣赏"));
        assert!(!is_instrumental_notice("[00:01.00]纯音乐\n[00:02.00]Halo"));
        assert!(!is_instrumental_notice("[00:01.00]Halo"));
    }

    #[test]
    fn keyword_drops_parentheticals_and_appends_album() {
        assert_eq!(strip_parenthetical("Tamally Maak (Live)"), "Tamally Maak");
        assert_eq!(strip_parenthetical("（Live）Halo"), "Halo");
        assert_eq!(strip_parenthetical("(Live)"), "(Live)");
        assert_eq!(keyword("Tamally Maak (Live)", "Amr Diab", "Tamally Maak"), "Tamally Maak - Amr Diab Tamally Maak");
        assert_eq!(keyword("Lagu", "Artis", ""), "Lagu - Artis");
    }

    #[test]
    fn pick_hashes_filters_tolerance_sorts_nearest_and_caps_three() {
        let rec = |hash: &str, dur: f64| Record { duration: dur, kugou_hash: Some(hash.into()), ..Record::default() };
        let recs = vec![rec("jauh", 250.0), rec("tiga", 275.0), rec("nol", 272.0), rec("dua", 270.0), rec("delapan", 280.0), rec("sembilan", 281.0)];
        assert_eq!(pick_hashes(&recs, Some(272)), vec!["nol", "dua", "tiga"]);
    }
}
