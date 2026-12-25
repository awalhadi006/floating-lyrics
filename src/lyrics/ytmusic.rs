use serde_json::{Value, json};

use super::{Record, TrackKey, score, title_match};

const WEB_VERSION: &str = "1.20250101.01.00";
const ANDROID_VERSION: &str = "7.21.50";
/// Filter Songs: hanya hasil bertipe lagu, bukan video/album/playlist.
const SONGS_FILTER: &str = "EgWKAQIIAWoSEAMQBBAFEAoQCRAVEA4QEBAR";

pub(super) enum YtLyrics {
    Timed(String),
    Plain(String),
}

fn web_context() -> Value {
    json!({
        "client": {"clientName": "WEB_REMIX", "clientVersion": WEB_VERSION, "hl": "en"},
        "user": {"lockedSafetyMode": false},
        "request": {"useSsl": true}
    })
}

fn android_context() -> Value {
    json!({
        "client": {
            "clientName": "ANDROID_MUSIC",
            "clientVersion": ANDROID_VERSION,
            "androidSdkVersion": 30,
            "hl": "en",
            "gl": "US"
        },
        "user": {"lockedSafetyMode": false},
        "request": {"useSsl": true}
    })
}

fn post_json(agent: &ureq::Agent, endpoint: &str, body: &Value, android: bool) -> Option<(u16, String)> {
    let url = format!("https://music.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false&hl=en");
    let (client_name, client_version) = if android { ("21", ANDROID_VERSION) } else { ("67", WEB_VERSION) };
    let resp = agent
        .post(&url)
        .header("Content-Type", "application/json")
        .header("X-YouTube-Client-Name", client_name)
        .header("X-YouTube-Client-Version", client_version)
        .header("Origin", "https://music.youtube.com")
        .header("X-Origin", "https://music.youtube.com")
        .header("Referer", "https://music.youtube.com/")
        .send(body.to_string())
        .ok()?;
    let status = resp.status().as_u16();
    let text = resp.into_body().read_to_string().ok()?;
    Some((status, text))
}

fn collect_named<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(map) => {
            if let Some(x) = map.get(key) {
                out.push(x);
            }
            for x in map.values() {
                collect_named(x, key, out);
            }
        }
        Value::Array(arr) => {
            for x in arr {
                collect_named(x, key, out);
            }
        }
        _ => {}
    }
}

fn has_string(v: &Value, needle: &str) -> bool {
    match v {
        Value::String(s) => s == needle,
        Value::Array(arr) => arr.iter().any(|x| has_string(x, needle)),
        Value::Object(map) => map.values().any(|x| has_string(x, needle)),
        _ => false,
    }
}

fn text_runs(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    if let Some(s) = v.get("simpleText").and_then(Value::as_str) {
        return s.to_string();
    }
    v.get("runs")
        .and_then(Value::as_array)
        .map(|runs| {
            runs.iter()
                .filter_map(|r| r.get("text").and_then(Value::as_str))
                .collect::<String>()
        })
        .unwrap_or_default()
}

fn parse_duration_token(tok: &str) -> Option<f64> {
    let parts: Vec<&str> = tok.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    if !parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let mut secs = 0.0;
    for p in parts {
        secs = secs * 60.0 + p.parse::<f64>().ok()?;
    }
    Some(secs)
}

fn flex_text(column: &Value) -> String {
    column
        .get("musicResponsiveListItemFlexColumnRenderer")
        .and_then(|r| r.get("text"))
        .map(text_runs)
        .unwrap_or_default()
}

fn parse_search_row(row: &Value, songs_only: bool) -> Option<Record> {
    if !songs_only && !has_string(row, "MUSIC_VIDEO_TYPE_ATV") {
        return None;
    }
    let video_id = row
        .get("playlistItemData")
        .and_then(|p| p.get("videoId"))
        .and_then(Value::as_str)
        .or_else(|| {
            let mut eps = Vec::new();
            collect_named(row, "watchEndpoint", &mut eps);
            eps.into_iter().find_map(|ep| ep.get("videoId").and_then(Value::as_str))
        })?
        .to_string();
    let columns = row.get("flexColumns").and_then(Value::as_array)?;
    let track_name = columns.first().map(flex_text).unwrap_or_default().trim().to_string();
    if track_name.is_empty() {
        return None;
    }
    let mut tokens: Vec<String> = Vec::new();
    if let Some(second) = columns.get(1) {
        let text = flex_text(second);
        for part in text.split('•') {
            let part = part.trim();
            if part.is_empty() || part.starts_with("MUSIC_") {
                continue;
            }
            tokens.push(part.to_string());
        }
    }
    if tokens.first().is_some_and(|t| t.eq_ignore_ascii_case("Song")) {
        tokens.remove(0);
    }
    let duration = tokens.last().and_then(|t| parse_duration_token(t));
    if duration.is_some() {
        tokens.pop();
    }
    let artist_name = tokens.first().cloned().unwrap_or_default();
    let album_name = tokens.get(1).cloned().unwrap_or_default();
    Some(Record {
        track_name,
        artist_name,
        album_name,
        duration: duration.unwrap_or(0.0),
        yt_video_id: Some(video_id),
        ..Record::default()
    })
}

fn parse_search(body: &str, songs_only: bool) -> Option<Vec<Record>> {
    let json: Value = serde_json::from_str(body).ok()?;
    let mut rows = Vec::new();
    collect_named(&json, "musicResponsiveListItemRenderer", &mut rows);
    Some(
        rows.into_iter()
            .filter_map(|row| parse_search_row(row, songs_only))
            .collect(),
    )
}

fn find_lyrics_browse(body: &str) -> Option<(String, Option<String>)> {
    let json: Value = serde_json::from_str(body).ok()?;
    let mut tabs = Vec::new();
    collect_named(&json, "tabRenderer", &mut tabs);
    for tab in tabs {
        let title = tab.get("title").map(text_runs).unwrap_or_default();
        if !title.trim().eq_ignore_ascii_case("Lyrics") {
            continue;
        }
        let endpoint = tab.get("endpoint")?.get("browseEndpoint")?;
        let browse_id = endpoint.get("browseId").and_then(Value::as_str)?;
        if browse_id.is_empty() {
            return None;
        }
        let params = endpoint
            .get("params")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(str::to_string);
        return Some((browse_id.to_string(), params));
    }
    None
}

fn ms_value(v: &Value) -> Option<u64> {
    match v {
        Value::String(s) => s.trim().parse().ok(),
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)),
        _ => None,
    }
}

fn is_marker(text: &str) -> bool {
    text.chars().all(|c| c == '♪' || c.is_whitespace())
}

fn parse_timed_lyrics(body: &str) -> Option<String> {
    let json: Value = serde_json::from_str(body).ok()?;
    let mut data = Vec::new();
    collect_named(&json, "timedLyricsData", &mut data);
    let items = data.into_iter().find_map(Value::as_array)?;
    let mut lines: Vec<(u64, String)> = Vec::new();
    for item in items {
        let Some(text) = item.get("lyricLine").and_then(Value::as_str) else {
            continue;
        };
        let text = text.trim();
        if text.is_empty() || is_marker(text) {
            continue;
        }
        let Some(ms) = item.get("cueRange").and_then(|c| c.get("startTimeMilliseconds")).and_then(ms_value) else {
            continue;
        };
        lines.push((ms, text.to_string()));
    }
    if lines.is_empty() {
        return None;
    }
    lines.sort_by_key(|(ms, _)| *ms);
    Some(
        lines
            .into_iter()
            .map(|(ms, text)| {
                let cs = ms / 10;
                format!("[{:02}:{:02}.{:02}] {text}", cs / 6000, (cs / 100) % 60, cs % 100)
            })
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn parse_plain_lyrics(body: &str) -> Option<String> {
    let json: Value = serde_json::from_str(body).ok()?;
    let mut shelves = Vec::new();
    collect_named(&json, "musicDescriptionShelfRenderer", &mut shelves);
    for shelf in shelves {
        let raw = shelf.get("description").map(text_runs).unwrap_or_default();
        let lines: Vec<&str> = raw
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !is_marker(l))
            .collect();
        if !lines.is_empty() {
            return Some(lines.join("\n"));
        }
    }
    None
}

fn search_agent(agent: &ureq::Agent, query: &str, params: Option<&str>) -> (bool, Option<Vec<Record>>) {
    let mut body = json!({"context": web_context(), "query": query});
    if let Some(params) = params {
        body["params"] = json!(params);
    }
    let Some((status, text)) = post_json(agent, "search", &body, false) else {
        return (false, None);
    };
    if status != 200 {
        return (true, None);
    }
    (true, parse_search(&text, params.is_some()))
}

pub(super) fn search(query: &str) -> Option<Vec<Record>> {
    let agent = super::agent();
    let (_, filtered) = search_agent(&agent, query, Some(SONGS_FILTER));
    if filtered.as_ref().is_some_and(|r| !r.is_empty()) {
        return filtered;
    }
    search_agent(&agent, query, None).1
}

fn browse_body(context: Value, browse_id: &str, params: Option<&str>) -> Value {
    let mut body = json!({"context": context, "browseId": browse_id});
    if let Some(params) = params {
        body["params"] = json!(params);
    }
    body
}

fn lyrics_for_video(agent: &ureq::Agent, video_id: &str) -> Option<YtLyrics> {
    let next_body = json!({
        "context": web_context(),
        "videoId": video_id,
        "playlistId": format!("RDAMVM{video_id}"),
        "isAudioOnly": true
    });
    let (status, text) = post_json(agent, "next", &next_body, false)?;
    if status != 200 {
        return None;
    }
    let (browse_id, params) = find_lyrics_browse(&text)?;
    if let Some((status, text)) = post_json(
        agent,
        "browse",
        &browse_body(android_context(), &browse_id, params.as_deref()),
        true,
    ) {
        if status == 200 {
            if let Some(lrc) = parse_timed_lyrics(&text) {
                return Some(YtLyrics::Timed(lrc));
            }
            if let Some(plain) = parse_plain_lyrics(&text) {
                return Some(YtLyrics::Plain(plain));
            }
        }
    }
    let (status, text) = post_json(
        agent,
        "browse",
        &browse_body(web_context(), &browse_id, params.as_deref()),
        false,
    )?;
    if status == 200 {
        if let Some(plain) = parse_plain_lyrics(&text) {
            return Some(YtLyrics::Plain(plain));
        }
    }
    None
}

pub(super) fn fetch_lyrics(video_id: &str) -> Option<String> {
    let agent = super::agent();
    match lyrics_for_video(&agent, video_id)? {
        YtLyrics::Timed(lrc) => Some(lrc),
        YtLyrics::Plain(text) => Some(text),
    }
}

/// Kandidat video untuk auto-fetch: judul cocok, skor >= 0.5, durasi ±15 dtk.
fn pick_video_ids(recs: &[Record], key: &TrackKey) -> Vec<String> {
    let mut scored: Vec<(f32, usize, String)> = recs
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let vid = r.yt_video_id.clone()?;
            if let Some(d) = key.duration_s {
                if r.duration > 0.0 && (r.duration - d as f64).abs() > 15.0 {
                    return None;
                }
            }
            if super::title_match(r, &key.title) <= 0.0 {
                return None;
            }
            let s = super::score(r, &key.title, &key.artist, key.series.as_deref(), key.duration_s);
            (s >= 0.5).then_some((s, i, vid))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut ids: Vec<String> = Vec::new();
    for (_, _, vid) in scored {
        if !ids.contains(&vid) {
            ids.push(vid);
        }
        if ids.len() == 2 {
            break;
        }
    }
    ids
}

pub(super) fn provider_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>) {
    let query = super::search_query(key);
    let (mut reached, filtered) = search_agent(agent, &query, Some(SONGS_FILTER));
    let recs = match filtered {
        Some(r) if !r.is_empty() => r,
        _ => {
            let (r2, unfiltered) = search_agent(agent, &query, None);
            reached |= r2;
            unfiltered.unwrap_or_default()
        }
    };
    for vid in pick_video_ids(&recs, key) {
        if let Some(YtLyrics::Timed(lrc)) = lyrics_for_video(agent, &vid) {
            if super::parse_checked(&lrc).is_some() {
                return (reached, Some(lrc));
            }
        }
    }
    (reached, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::parse_checked;

    #[test]
    fn parse_search_maps_songs_filter_rows() {
        let body = r#"{"contents":{"musicShelfRenderer":{"contents":[{"musicResponsiveListItemRenderer":{
          "playlistItemData":{"videoId":"wUxjg4zIahk"},
          "flexColumns":[
            {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Allah Bersamamu"}]}}},
            {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[
              {"text":"Nasyid Gontor"},{"text":" • "},{"text":"The Best Of Nasyid Gontor"},{"text":" • "},{"text":"3:54"}]}}}
          ],
          "watchEndpoint":{"videoId":"wUxjg4zIahk","watchEndpointMusicSupportedConfigs":{"watchEndpointMusicConfig":{"musicVideoType":"MUSIC_VIDEO_TYPE_ATV"}}}
        }}]}}}"#;
        let recs = parse_search(body, true).unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].track_name, "Allah Bersamamu");
        assert_eq!(recs[0].artist_name, "Nasyid Gontor");
        assert_eq!(recs[0].album_name, "The Best Of Nasyid Gontor");
        assert_eq!(recs[0].duration, 234.0);
        assert_eq!(recs[0].yt_video_id.as_deref(), Some("wUxjg4zIahk"));
    }

    #[test]
    fn parse_search_unfiltered_keeps_only_atv_rows() {
        let row = |title: &str, artist: &str, vtype: &str| format!(r#"{{"musicResponsiveListItemRenderer":{{
          "playlistItemData":{{"videoId":"vid-{title}"}},
          "flexColumns":[
            {{"musicResponsiveListItemFlexColumnRenderer":{{"text":{{"runs":[{{"text":"{title}"}}]}}}}}},
            {{"musicResponsiveListItemFlexColumnRenderer":{{"text":{{"runs":[{{"text":"Song"}},{{"text":" • "}},{{"text":"{artist}"}}]}}}}}}
          ],
          "watchEndpoint":{{"videoId":"vid-{title}","watchEndpointMusicSupportedConfigs":{{"watchEndpointMusicConfig":{{"musicVideoType":"{vtype}"}}}}}}
        }}}}"#);
        let body = format!(
            r#"{{"contents":{{"musicShelfRenderer":{{"contents":[{},{}]}}}}}}"#,
            row("NADIN AMIZAH - BERTAUT", "TonightShowNet", "MUSIC_VIDEO_TYPE_OMV"),
            row("Bertaut", "Nadin Amizah", "MUSIC_VIDEO_TYPE_ATV"),
        );
        let recs = parse_search(&body, false).unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].track_name, "Bertaut");
        assert_eq!(recs[0].artist_name, "Nadin Amizah");
        assert_eq!(recs[0].duration, 0.0);
        assert!(parse_search("bukan json", true).is_none());
    }

    #[test]
    fn find_lyrics_browse_takes_only_lyrics_tab() {
        let body = r#"{"contents":{"singleColumnBrowseResultsRenderer":{"tabs":[{"tabRenderer":{"title":{"runs":[{"text":"Up next"}]}}},
          {"tabRenderer":{"title":{"runs":[{"text":"Lyrics"}]},"endpoint":{"browseEndpoint":{"browseId":"MPLYt_6NOFb4ARk7B-9","params":"p1"}}}},
          {"tabRenderer":{"title":{"runs":[{"text":"Related"}]},"endpoint":{"browseEndpoint":{"browseId":"MPTRt_x"}}}}]}}}"#;
        assert_eq!(find_lyrics_browse(body), Some(("MPLYt_6NOFb4ARk7B-9".into(), Some("p1".into()))));
        let no_lyrics = r#"{"tabs":[{"tabRenderer":{"title":{"runs":[{"text":"Comments"}]},"endpoint":{"browseEndpoint":{"browseId":"x"}}}}]}"#;
        assert_eq!(find_lyrics_browse(no_lyrics), None);
    }

    #[test]
    fn parse_timed_lyrics_sorts_and_skips_marker() {
        let body = r#"{"timedLyricsData":[
          {"lyricLine":"♪","cueRange":{"startTimeMilliseconds":"0","endTimeMilliseconds":"10770"}},
          {"lyricLine":"Ujian, cobaan, datang silih berganti","cueRange":{"startTimeMilliseconds":"15780","endTimeMilliseconds":"21080"}},
          {"lyricLine":"Terasa pedih, sedih, dalam hati ini","cueRange":{"startTimeMilliseconds":"10770","endTimeMilliseconds":"15780"}}
        ]}"#;
        let lrc = parse_timed_lyrics(body).unwrap();
        assert_eq!(lrc, "[00:10.77] Terasa pedih, sedih, dalam hati ini\n[00:15.78] Ujian, cobaan, datang silih berganti");
        assert!(parse_checked(&lrc).is_some());
        assert!(parse_timed_lyrics(r#"{"timedLyricsData":[{"lyricLine":"♪","cueRange":{"startTimeMilliseconds":"0"}}]}"#).is_none());
    }

    #[test]
    fn parse_plain_lyrics_reads_shelf_description() {
        let body = r#"{"musicDescriptionShelfRenderer":{"description":{"runs":[{"text":"Baris satu\nBaris dua\n\n♪\nBaris tiga"}]}}}"#;
        assert_eq!(parse_plain_lyrics(body).as_deref(), Some("Baris satu\nBaris dua\nBaris tiga"));
        assert!(parse_plain_lyrics("{}").is_none());
    }

    #[test]
    fn pick_video_ids_ranks_title_duration_and_caps_two() {
        let key = TrackKey { title: "Bertaut".into(), artist: "Nadin Amizah".into(), album: String::new(), duration_s: Some(316), series: None };
        let rec = |vid: &str, dur: f64| Record { track_name: "Bertaut".into(), artist_name: "Nadin Amizah".into(), duration: dur, yt_video_id: Some(vid.into()), ..Record::default() };
        let recs = vec![rec("dekat", 316.0), rec("jauh", 400.0), rec("tengah", 323.0), rec("sedang", 319.0)];
        assert_eq!(pick_video_ids(&recs, &key), vec!["dekat", "sedang"]);
    }
}
