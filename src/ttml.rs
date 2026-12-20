//! TTML (word-timestamp) + KPOE (JSON array) parser.
//!
//! Provider kata-per-kata (boidu, AMLL, LyricsPlus) mengirim TTML XML atau
//! array KPOE. Semua diubah ke string TTML agar bisa lewat jalur cache
//! (`parse_checked` mendeteksi `<tt>` otomatis), lalu di-parse ke `Lyrics`
//! dengan `Line.words` terisi.

use std::time::Duration;

use serde_json::Value;

use crate::lyrics::{Line, Lyrics, Word};

/// Baris Jepang/Korea/Mandarin tidak pakai spasi antar kata. Dipakai renderer
/// saat menggambar kata-per-kata; parser tidak menyisipkan spasi sendiri.
#[allow(dead_code)]
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF | 0xAC00..=0xD7AF | 0x3130..=0x318F)
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{name}=\"");
    let i = tag.find(&pat)? + pat.len();
    let end = tag[i..].find('"')? + i;
    Some(&tag[i..end])
}

/// Waktu TTML: `mm:ss.mmm`, `h:mm:ss.mmm`, `12.5s`, atau `1450ms`.
pub fn parse_ttml_time(s: &str) -> Option<Duration> {
    let s = s.trim();
    let secs = if let Some(b) = s.strip_suffix("ms") {
        b.trim().parse::<f64>().ok()? / 1000.0
    } else if let Some(b) = s.strip_suffix('s') {
        b.trim().parse::<f64>().ok()?
    } else {
        let parts: Vec<&str> = s.split(':').collect();
        match parts.len() {
            1 => parts[0].trim().parse().ok()?,
            2 => {
                let m: f64 = parts[0].trim().parse().ok()?;
                let sec: f64 = parts[1].trim().parse().ok()?;
                m * 60.0 + sec
            }
            3 => {
                let h: f64 = parts[0].trim().parse().ok()?;
                let m: f64 = parts[1].trim().parse().ok()?;
                let sec: f64 = parts[2].trim().parse().ok()?;
                h * 3600.0 + m * 60.0 + sec
            }
            _ => return None,
        }
    };
    if !secs.is_finite() || secs < 0.0 {
        return None;
    }
    Some(Duration::from_millis((secs * 1000.0) as u64))
}

/// Hapus tag dan isi span metadata (`ttm:role="x-..."`), sisakan teks lirik.
fn strip_meta_spans(body: &str) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    while let Some(lt) = body[i..].find('<') {
        out.push_str(&body[i..i + lt]);
        let start = i + lt;
        let Some(gt) = body[start..].find('>') else { break };
        let is_meta = attr(&body[start..start + gt + 1], "ttm:role")
            .is_some_and(|r| r.starts_with("x-"));
        i = start + gt + 1;
        if is_meta {
            if let Some(close) = body[i..].find("</span>") {
                i += close + "</span>".len();
            }
        }
    }
    if i < body.len() {
        out.push_str(&body[i..]);
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Hapus semua tag `<...>`, sisakan teks.
fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Parse TTML jadi `Lyrics`. Spans ber-atribut `begin` jadi kata. Teks di
/// luar span (boidu menaruh spasi antar kata di sana) diteruskan ke kata
/// sebelumnya sebagai batas kata. `<p ttm:role="transliteration">` (romaji
/// dari provider) dilewati.
pub fn parse_ttml(src: &str) -> Lyrics {
    let s = src.trim_start_matches('\u{feff}');
    let mut out: Vec<Line> = Vec::new();
    let mut i = 0usize;
    while let Some(po) = s[i..].find("<p") {
        let p_open = i + po;
        let after = &s[p_open + 2..];
        if !after.starts_with('>') && !after.starts_with([' ', '\n', '\r', '\t']) {
            i = p_open + 2;
            continue;
        }
        let Some(gt) = s[p_open..].find('>') else { break };
        let open_tag = &s[p_open..p_open + gt + 1];
        let body_start = p_open + gt + 1;
        let Some(p_close) = s[body_start..].find("</p>") else { break };
        let body = &s[body_start..body_start + p_close];
        i = body_start + p_close + 4;

        if attr(open_tag, "ttm:role") == Some("transliteration") {
            continue;
        }
        let Some(begin) = attr(open_tag, "begin").and_then(parse_ttml_time) else {
            continue;
        };

        // Walk linear: kata tertutup saat `</span>`, teks di luar span
        // (spasi antar kata, whitespace indentasi) jadi carry yang menempel
        // di kata sebelumnya. Span tanpa `begin` (pembungkus agent) hanya
        // meneruskan isinya.
        let mut words: Vec<Word> = Vec::new();
        let mut carry = String::new();
        let mut cur: Option<(Duration, Option<Duration>, String)> = None;
        let mut roman: Option<String> = None;
        let mut j = 0usize;
        while let Some(lt) = body[j..].find('<') {
            let pre = &body[j..j + lt];
            match cur.as_mut() {
                Some((_, _, t)) => t.push_str(pre),
                None => carry.push_str(pre),
            }
            let tag_start = j + lt;
            let rest = &body[tag_start..];
            if rest.starts_with("</span") {
                if let Some((at, end, t)) = cur.take() {
                    if t.trim().is_empty() {
                        carry.push_str(&t);
                    } else {
                        // Span tertutup = kata utuh: tempel carry spasi yang
                        // menumpuk sebelum kata ini lalu simpan.
                        flush_carry(&mut carry, &mut cur, &mut words);
                        words.push(Word { at, end, text: t });
                    }
                }
            } else if rest.starts_with("<span") {
                let Some(sgt) = rest.find('>') else { break };
                let tag = &rest[..sgt + 1];
                let role = attr(tag, "ttm:role");
                // Span metadata (x-roman = romanisasi resmi, x-translation =
                // terjemahan) bukan bagian lirik. Ambil roman, buang keduanya
                // supaya tidak menempel ke kata terakhir.
                if role == Some("x-roman") || role == Some("x-translation") {
                    let inner = tag_start + sgt + 1;
                    let Some(close) = body[inner..].find("</span>") else { break };
                    if role == Some("x-roman") {
                        let text = unescape(body[inner..inner + close].trim());
                        if !text.is_empty() {
                            roman = Some(text);
                        }
                    }
                    j = inner + close + "</span>".len();
                    continue;
                }
                if let Some(b) = attr(tag, "begin").and_then(parse_ttml_time) {
                    let e = attr(tag, "end").and_then(parse_ttml_time);
                    cur = Some((b, e, String::new()));
                }
            }
            let Some(tgt) = body[tag_start..].find('>') else { break };
            j = tag_start + tgt + 1;
        }
        if let Some((at, end, t)) = cur.take() {
            if !t.trim().is_empty() {
                flush_carry(&mut carry, &mut None, &mut words);
                words.push(Word { at, end, text: t });
            }
        }
        flush_carry(&mut carry, &mut None, &mut words);

        let (text, words) = if words.is_empty() {
            let plain = unescape(&strip_tags(&strip_meta_spans(body)))
                .trim()
                .to_string();
            if plain.is_empty() {
                continue;
            }
            (plain, Vec::new())
        } else {
            let t = unescape(&words.iter().map(|w| w.text.as_str()).collect::<String>());
            for w in &mut words {
                *w = Word {
                    at: w.at,
                    end: w.end,
                    text: unescape(&w.text),
                };
            }
            (t, words)
        };
        out.push(Line {
            at: begin,
            end: attr(open_tag, "end").and_then(parse_ttml_time),
            text,
            words,
            roman,
        });
    }
    out.sort_by_key(|l| l.at);
    Lyrics {
        lines: out,
        source: String::new(),
    }
}

/// Teks di luar span: whitespace murni jadi satu spasi batas kata yang
/// menempel di kata sebelumnya; teks sungguhan diteruskan apa adanya.
/// Carry spasi juga menempel di span TERTUTUP terakhir (boidu memisahkan
/// kata dengan spasi di luar span, jadi "Ku|per|gi" + " " = "Kupergi ").
fn flush_carry(
    carry: &mut String,
    open: &mut Option<(Duration, Option<Duration>, String)>,
    words: &mut [Word],
) {
    if carry.is_empty() {
        return;
    }
    let piece = if carry.trim().is_empty() {
        " ".to_string()
    } else {
        carry.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    carry.clear();
    // Kalau masih ada span terbuka dan belum ada kata tertutup, spasi batas
    // ini milik kata yang SEDANG terbentuk berikutnya? Tidak: boidu selalu
    // menaruh spasi SETELAH kata selesai, jadi cukup tempel di kata terakhir.
    if let Some(last) = words.last_mut() {
        last.text.push_str(&piece);
    } else if let Some((_, _, t)) = open.as_mut() {
        t.push_str(&piece);
    }
}

fn ms_to_time(ms: u64) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60_000, (ms / 1000) % 60, ms % 1000)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Waktu KPOE: angka < 500 dianggap detik, selain itu milidetik.
fn parse_time_val(v: &Value) -> Option<u64> {
    let f = v
        .as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))?;
    let ms = if f < 500.0 { f * 1000.0 } else { f };
    (ms.is_finite() && ms >= 0.0).then(|| ms as u64)
}

/// Waktu selesai entri KPOE: `end`/`endTime`, atau `duration` (durasi pendek
/// < 30 dianggap detik, selebihnya milidetik).
fn kpoe_end(obj: &Value, start: u64) -> Option<u64> {
    if let Some(e) = obj
        .get("endTime")
        .or_else(|| obj.get("end"))
        .and_then(parse_time_val)
    {
        return Some(e);
    }
    let f = obj
        .get("duration")
        .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))?;
    if !f.is_finite() || f < 0.0 {
        return None;
    }
    let ms = if f < 30.0 { f * 1000.0 } else { f };
    Some(start + ms as u64)
}

/// Array KPOE (`{time, text, syllabus: [{time, text}]}`) -> string TTML.
/// Dipakai provider LyricsPlus; hasilnya lewat `parse_checked` seperti TTML lain.
pub fn kpoe_to_ttml(arr: &[Value]) -> Option<String> {
    let mut body = String::new();
    for item in arr {
        let Some(start) = item
            .get("time")
            .or_else(|| item.get("startTime"))
            .or_else(|| item.get("start"))
            .or_else(|| item.get("t"))
            .and_then(parse_time_val)
        else {
            continue;
        };
        let text = item
            .get("text")
            .and_then(Value::as_str)
            .or_else(|| item.get("line").and_then(Value::as_str))
            .unwrap_or("");
        let syll = item
            .get("syllabus")
            .or_else(|| item.get("words"))
            .and_then(Value::as_array);
        let spans: Vec<String> = match syll.filter(|l| !l.is_empty()) {
            Some(list) => list
                .iter()
                .filter_map(|syl| {
                    let t = syl.get("text").and_then(Value::as_str)?;
                    let b = syl
                        .get("time")
                        .or_else(|| syl.get("startTime"))
                        .or_else(|| syl.get("start"))
                        .and_then(parse_time_val)
                        .unwrap_or(start);
                    let end = kpoe_end(syl, b)
                        .map(|e| format!(" end=\"{}\"", ms_to_time(e)))
                        .unwrap_or_default();
                    Some(format!(
                        "<span begin=\"{}\"{}>{}</span>",
                        ms_to_time(b),
                        end,
                        esc(t)
                    ))
                })
                .collect(),
            None => (!text.trim().is_empty())
                .then(|| {
                    let end = kpoe_end(item, start)
                        .map(|e| format!(" end=\"{}\"", ms_to_time(e)))
                        .unwrap_or_default();
                    format!(
                        "<span begin=\"{}\"{}>{}</span>",
                        ms_to_time(start),
                        end,
                        esc(text)
                    )
                })
                .into_iter()
                .collect(),
        };
        if spans.is_empty() {
            continue;
        }
        let end = kpoe_end(item, start)
            .map(|e| format!(" end=\"{}\"", ms_to_time(e)))
            .unwrap_or_default();
        body.push_str(&format!(
            "<p begin=\"{}\"{}>{}</p>",
            ms_to_time(start),
            end,
            spans.join("")
        ));
    }
    (!body.is_empty()).then(|| format!("<tt><body><div>{body}</div></body></tt>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_boidu_real_world_shape() {
        // Bentuk nyata boidu: begin "16.515" (detik), end di span, spasi di
        // luar span, tanpa detik menit.
        let ttml = "<tt><body><div>\
                    <p begin=\"16.515\" end=\"20.760\" ttm:agent=\"v1\">\
                    <span begin=\"16.515\" end=\"17.091\">Ku</span>\
                    <span begin=\"17.091\" end=\"17.640\">per</span>\
                    <span begin=\"17.640\" end=\"18.189\">gi</span> \
                    <span begin=\"18.189\" end=\"18.440\">ha</span>\
                    <span begin=\"18.440\" end=\"18.656\">nya</span> \
                    </p></div></body></tt>";
        let l = parse_ttml(ttml);
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.lines[0].at, Duration::from_millis(16_515));
        assert_eq!(l.lines[0].text, "Kupergi hanya");
        assert_eq!(l.lines[0].words.len(), 5);
    }

    #[test]
    fn outside_span_spaces_become_word_boundaries() {
        // Bentuk respons boidu: spasi antar kata berada di luar span.
        // Tiap span = satu suku kata ber-timestamp; spasi carry menempel di
        // akhir suku kata terakhir dalam kata (batas kata untuk wrapping).
        let ttml = "<tt><body><div><p begin=\"00:16.515\">\
                    <span begin=\"00:16.515\">Ku</span><span begin=\"00:17.091\">per</span><span begin=\"00:17.640\">gi</span> \
                    <span begin=\"00:18.189\">ha</span><span begin=\"00:18.440\">nya</span></p>\
                    </div></body></tt>";
        let l = parse_ttml(ttml);
        assert_eq!(l.lines[0].text, "Kupergi hanya");
        let w: Vec<&str> = l.lines[0].words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(w, vec!["Ku", "per", "gi ", "ha", "nya"]);
        assert_eq!(l.lines[0].words[2].at, Duration::from_millis(17_640));
    }

    #[test]
    fn spans_become_words() {
        let ttml = "<tt><body><div><p begin=\"00:10.000\">\
                    <span begin=\"00:10.000\">Hel</span>\
                    <span begin=\"00:10.500\">lo </span>\
                    <span begin=\"00:11.000\">world</span></p>\
                    </div></body></tt>";
        let l = parse_ttml(ttml);
        assert_eq!(l.lines.len(), 1);
        let line = &l.lines[0];
        assert_eq!(line.at, Duration::from_millis(10_000));
        assert_eq!(line.words.len(), 3);
        assert_eq!(line.words[1].at, Duration::from_millis(10_500));
        assert_eq!(line.text, "Hello world");
    }

    #[test]
    fn cjk_lines_have_no_injected_spaces() {
        let ttml = "<tt><body><div><p begin=\"00:01.000\">\
                    <span begin=\"00:01.000\">こ</span>\
                    <span begin=\"00:01.400\">ん</span></p>\
                    </div></body></tt>";
        let l = parse_ttml(ttml);
        assert_eq!(l.lines[0].text, "こん");
    }

    #[test]
    fn skips_transliteration_and_plain_p_is_line_only() {
        let ttml = "<tt><body><div>\
                    <p begin=\"00:05.000\" ttm:role=\"transliteration\">romaji</p>\
                    <p begin=\"00:05.000\" end=\"00:07.000\">main line</p>\
                    </div></body></tt>";
        let l = parse_ttml(ttml);
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.lines[0].text, "main line");
        assert!(l.lines[0].words.is_empty());
    }

    #[test]
    fn captures_official_romanization_and_skips_translation() {
        let ttml = "<tt><body><div>\
                    <p begin=\"00:01.000\" end=\"00:03.000\">\
                    <span begin=\"00:01.000\">chi</span>\
                    <span begin=\"00:01.500\">i</span>\
                    <span ttm:role=\"x-translation\" xml:lang=\"zh-CN\">\u{4f60}\u{597d}</span>\
                    <span ttm:role=\"x-roman\">chi i</span></p>\
                    </div></body></tt>";
        let l = parse_ttml(ttml);
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.lines[0].text, "chii");
        assert_eq!(l.lines[0].roman.as_deref(), Some("chi i"));
    }

    #[test]
    fn kpoe_array_becomes_timed_words() {
        let arr = serde_json::from_str::<Vec<Value>>(
            r#"[{"time":10000,"duration":2000,"text":"こんにちは",
                 "syllabus":[{"time":10000,"text":"こん"},
                             {"time":10500,"duration":300,"text":"に"},
                             {"time":11000,"text":"ちは"}]}]"#,
        )
        .unwrap();
        let xml = kpoe_to_ttml(&arr).unwrap();
        let l = parse_ttml(&xml);
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.lines[0].text, "こんにちは");
        assert_eq!(l.lines[0].words.len(), 3);
        assert_eq!(l.lines[0].words[2].at, Duration::from_millis(11_000));
        assert_eq!(l.lines[0].end, Some(Duration::from_millis(12_000)));
        assert_eq!(l.lines[0].words[1].end, Some(Duration::from_millis(10_800)));
    }

    #[test]
    fn kpoe_without_syllabus_is_single_span() {
        let arr = serde_json::from_str::<Vec<Value>>(
            r#"[{"time":4000,"text":"plain line"},
                {"text":"no time here"}]"#,
        )
        .unwrap();
        let xml = kpoe_to_ttml(&arr).unwrap();
        let l = parse_ttml(&xml);
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.lines[0].at, Duration::from_secs(4));
        assert_eq!(l.lines[0].text, "plain line");
        // Span tunggal KPOE: satu kata selebar baris (karaoke bergerak sekali).
        assert_eq!(l.lines[0].words.len(), 1);
        assert_eq!(l.lines[0].words[0].text, "plain line");
    }

    #[test]
    fn captures_word_and_line_end_times() {
        let ttml = "<tt><body><div>\
                    <p begin=\"00:01.000\" end=\"00:03.500\">\
                    <span begin=\"00:01.000\" end=\"00:01.500\">di</span>\
                    <span begin=\"00:01.500\" end=\"00:03.000\">mu</span></p>\
                    </div></body></tt>";
        let l = parse_ttml(ttml);
        assert_eq!(l.lines[0].end, Some(Duration::from_millis(3_500)));
        assert_eq!(l.lines[0].words[1].end, Some(Duration::from_millis(3_000)));
    }

    #[test]
    fn parses_hours_seconds_and_ms() {
        assert_eq!(
            parse_ttml_time("1:02.500"),
            Some(Duration::from_millis(62_500))
        );
        assert_eq!(
            parse_ttml_time("1:00:02.5"),
            Some(Duration::from_millis(3_602_500))
        );
        assert_eq!(parse_ttml_time("14.2s"), Some(Duration::from_millis(14_200)));
        assert_eq!(parse_ttml_time("1450ms"), Some(Duration::from_millis(1450)));
        assert_eq!(parse_ttml_time("bogus"), None);
    }

    #[test]
    fn nested_agent_spans_do_not_duplicate_text() {
        let ttml = "<tt><body><div><p begin=\"00:01.000\">\
                    <span ttm:agent=\"v1\"><span begin=\"00:01.000\">Hi </span>\
                    <span begin=\"00:01.500\">there</span></span></p>\
                    </div></body></tt>";
        let l = parse_ttml(ttml);
        assert_eq!(l.lines[0].text, "Hi there");
        assert_eq!(l.lines[0].words.len(), 2);
    }
}
