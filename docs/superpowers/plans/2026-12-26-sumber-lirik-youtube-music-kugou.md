# Sumber Lirik YouTube Music dan KuGou Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Tambahkan YouTube Music (lirik timed, fallback teks polos lewat sinkron manual) dan KuGou sebagai sumber lirik otomatis dan pencarian manual tanpa login dan tanpa dependency baru.

**Architecture:** Dua modul anak di bawah `src/lyrics.rs`: `src/lyrics/ytmusic.rs` (Innertube anonim: search → next → browse) dan `src/lyrics/kugou.rs` (search song → search lyric → download base64). `Record` mendapat id remote baru; `PROVIDERS` dan thread "Cari Lagu" di `src/main.rs` memakai keduanya; pratinjau teks polos YouTube Music masuk ke jendela "Sinkronkan Lirik" yang sudah ada.

**Tech Stack:** Rust 2024, `ureq`, `serde_json`, `egui` (tidak ada crate baru).

**Spec:** `docs/superpowers/specs/2026-12-26-sumber-lirik-youtube-music-kugou-design.md`

## Global Constraints

- Tanpa dependency baru; cukup `ureq` + `serde_json` yang sudah ada.
- Request anonim saja; tidak ada login, tidak ada YouTube Captions (masuk pekerjaan rumah berikutnya).
- Pencarian otomatis hanya memakai lirik YouTube Music yang `Timed`; lirik polos hanya lewat jendela "Cari Lagu" → tombol "Sinkronkan" → jendela "Sinkronkan Lirik" (`open_sync`).
- Tidak ada pengaturan/tombol baru; config lama tetap kompatibel.
- Urutan `PROVIDERS`: Boidu, LyricsPlus, AMLL, LRCMux, YouTube Music, KuGou, LRCLIB, LRCLIB, Netease, QQ Music.
- Branch `feat/sumber-lirik-youtube-music-kugou`; commit lokal saja, jangan push/merge/tag/rilis.
- Build release: `cargo build --release --target-dir "D:\floating-lyrics\target"` dengan PATH WinLibs (`C:\Users\PONDOK\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin` di depan PATH); rename exe yang sedang berjalan bila terkunci.

## Review Focus

- Hasil pencarian YouTube Music tanpa filter bisa berisi video biasa; hanya baris `MUSIC_VIDEO_TYPE_ATV` yang boleh lolos.
- Tab "Lyrics" bisa tidak ada atau urutannya berbeda; jangan pernah mengambil `browseId` tab "Up next"/"Related"/"Comments".
- Lirik YouTube Music teks polos: pratinjau harus menampilkan baris, tombol jadi "Sinkronkan", dan memilihnya membuka jendela sinkron (bukan diam-diam tidak melakukan apa-apa).
- KuGou mengembalikan kredit (`词：`, `曲：`, `编曲：`) dan pemberitahuan instrumental (`纯音乐，请欣赏`); kredit dipotong hanya di 30 baris awal/akhir, pemberitahuan instrumental ditolak.
- Penanda `♪`, baris kosong, dan urutan waktu acak di `timedLyricsData` harus menghasilkan LRC valid yang lolos `parse_checked`.
- Durasi tidak cocok (cover/remix) ditolak: YouTube Music ±15 dtk (maks 2 kandidat), KuGou ±8 dtk (maks 3 hash).
- Respons non-JSON/HTTP error tidak boleh panic; provider mengembalikan `(reached, None)` sesuai arti `reached` yang sudah ada.

---

### Task 1: Modul YouTube Music

**Files:**
- Create: `src/lyrics/ytmusic.rs`
- Modify: `src/lyrics.rs` (tambah `mod ytmusic;` di dekat atas file)

**Interfaces:**
- Consumes: `super::{enc, Record, TrackKey, parse_checked, request, score, title_match}` (anak modul boleh memakai item privat induk).
- Produces:
  - `pub(super) enum YtLyrics { Timed(String), Plain(String) }`
  - `pub(super) fn search(query: &str) -> Option<Vec<Record>>`
  - `pub(super) fn fetch_lyrics(video_id: &str) -> Option<String>` (LRC timed atau teks polos)
  - `pub(super) fn provider_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>)`
  - internal/tested: `fn parse_search(body: &str, songs_only: bool) -> Option<Vec<Record>>`, `fn find_lyrics_browse(body: &str) -> Option<(String, Option<String>)>`, `fn parse_timed_lyrics(body: &str) -> Option<String>`, `fn parse_plain_lyrics(body: &str) -> Option<String>`, `fn pick_video_ids(recs: &[Record], key: &TrackKey) -> Vec<String>`, `fn lyrics_for_video(agent: &ureq::Agent, video_id: &str) -> Option<YtLyrics>`

**Nilai tetap yang sudah diverifikasi:**
- Endpoint: `POST https://music.youtube.com/youtubei/v1/{search,next,browse}?prettyPrint=false&hl=en`
- Header web: `Content-Type: application/json`, `X-YouTube-Client-Name: 67`, `X-YouTube-Client-Version: 1.20250101.01.00`, `X-Origin`/`Origin`/`Referer`: `https://music.youtube.com/`
- Context web: `{"client":{"clientName":"WEB_REMIX","clientVersion":"1.20250101.01.00","hl":"en"},"user":{"lockedSafetyMode":false},"request":{"useSsl":true}}`
- Filter lagu: `params: "EgWKAQIIAWoSEAMQBBAFEAoQCRAVEA4QEBAR"`
- `next` body tambahan: `videoId`, `playlistId: "RDAMVM{video_id}"`, `isAudioOnly: true`
- Browse timed: client `ANDROID_MUSIC`, `clientVersion: "7.21.50"`, `androidSdkVersion: 30`, `hl: "en"`, `gl: "US"`, header `X-YouTube-Client-Name: 21`, `X-YouTube-Client-Version: 7.21.50`
- Browse polos cadangan: web `WEB_REMIX` seperti di atas; ambil `musicDescriptionShelfRenderer.description` (`runs[].text` atau `simpleText`).

- [ ] **Step 1: Tulis test yang gagal di `src/lyrics/ytmusic.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{parse_checked, TrackKey};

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
```

- [ ] **Step 2: Jalankan test untuk memastikan gagal**

Run: `cargo test ytmusic`
Expected: FAIL, fungsi belum didefinisikan.

- [ ] **Step 3: Implementasi `src/lyrics/ytmusic.rs`**

Ikuti nilai tetap di atas. Detail yang mengikat:
- `parse_search(body, songs_only)`: cari rekursif objek `musicResponsiveListItemRenderer`; bila `songs_only == false`, wajib ada nilai string `MUSIC_VIDEO_TYPE_ATV` di dalam baris. `video_id` dari `playlistItemData.videoId` lalu fallback rekursif `watchEndpoint.videoId`. Judul = gabungan `text` di kolom fleksibel pertama. Kolom fleksibel kedua: ambil `runs[].text` yang bukan `" • "` dan tidak diawali `MUSIC_`; buang token pertama `"Song"` bila ada; token terakhir yang berbentuk `m:ss`/`h:mm:ss` jadi `duration` detik; sisa pertama = artis, kedua = album. Lewati baris tanpa judul atau videoId.
- `find_lyrics_browse(body)`: rekursif `tabRenderer`; cari teks judul (runs/simpleText) yang `eq_ignore_ascii_case("Lyrics")`; ambil `endpoint.browseEndpoint.browseId` dan `params` opsional.
- `parse_timed_lyrics(body)`: rekursif array `timedLyricsData`; setiap item wajib `lyricLine` dan `cueRange.startTimeMilliseconds` (string atau angka); lewati teks kosong/penanda `♪` saja; urutkan naik berdasarkan waktu; format tiap baris `[mm:ss.xx] teks` (centidetik). `None` bila tidak ada baris tersisa.
- `parse_plain_lyrics(body)`: rekursif `musicDescriptionShelfRenderer`, teks `description` (gabung `runs[].text` atau `simpleText`), pecah per baris, trim, buang kosong dan baris `♪` saja.
- `search_agent(agent, query, params) -> (bool, Option<Vec<Record>>)`: POST JSON; tidak ada respons → `(false, None)`; status != 200 → `(true, None)`; 200 → `(true, parse_search(&body, params.is_some()))`.
- `search(query)`: coba filter songs; bila `None`/kosong, coba tanpa filter.
- `lyrics_for_video(agent, video_id) -> Option<YtLyrics>`: `next` (web) → `find_lyrics_browse` → `browse` mobile: `parse_timed_lyrics` → `Timed`, else `parse_plain_lyrics` → `Plain`; bila tidak ada, `browse` web → `parse_plain_lyrics` → `Plain`. Response non-200/parse gagal → `None`.
- `fetch_lyrics(video_id)`: panggil `lyrics_for_video(&super::agent(), video_id)`, kembalikan string LRC (Timed) atau teks (Plain).
- `pick_video_ids(recs, key)`: hanya record ber-`yt_video_id`; tolak bila `key.duration_s` dan `rec.duration > 0.0` selisihnya > 15.0; wajib `title_match(r, &key.title) > 0.0`; skor `score(r, &key.title, &key.artist, key.series.as_deref(), key.duration_s) >= 0.5`; urut skor menurun, ambil maksimal 2 `video_id` berbeda.
- `provider_get(agent, key)`: `search_agent` dengan filter lagu untuk `search_query(key)`; bila kosong retry tanpa filter (`reached` di-OR). Untuk tiap id di `pick_video_ids`, panggil `lyrics_for_video`; hanya `YtLyrics::Timed(lrc)` yang lolos `parse_checked(&lrc)` yang dikembalikan. `Plain` dilewati. Balikan `(reached, Some(lrc))` atau `(reached, None)`.

- [ ] **Step 4: Jalankan test**

Run: `cargo test ytmusic`
Expected: semua test `ytmusic` PASS.

- [ ] **Step 5: Commit**

```bash
git add src/lyrics.rs src/lyrics/ytmusic.rs
git commit -m "feat: modul sumber lirik YouTube Music"
```

---

### Task 2: Modul KuGou

**Files:**
- Create: `src/lyrics/kugou.rs`
- Modify: `src/lyrics.rs` (tambah `mod kugou;`)

**Interfaces:**
- Consumes: `super::{agent, enc, request, Record, TrackKey}`
- Produces:
  - `pub(super) fn search(query: &str) -> Option<Vec<Record>>`
  - `pub(super) fn fetch_record(rec: &Record) -> Option<String>`
  - `pub(super) fn provider_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>)`
  - internal/tested: `fn parse_search(body: &str) -> Option<Vec<Record>>`, `fn parse_candidates(body: &str) -> Option<Vec<(String, String)>>`, `fn parse_download(body: &str) -> Option<String>`, `fn decode_base64(s: &str) -> Option<Vec<u8>>`, `fn strip_credits(lrc: &str) -> String`, `fn is_instrumental_notice(lrc: &str) -> bool`, `fn keyword(title: &str, artist: &str, album: &str) -> String`, `fn strip_parenthetical(s: &str) -> String`, `fn pick_hashes(recs: &[Record], duration_s: Option<u64>) -> Vec<String>`, `fn lyrics(agent: &ureq::Agent, hash: Option<&str>, keyword: Option<&str>, duration_s: Option<u64>) -> Option<String>`

**Endpoint dan bentuk (sudah diverifikasi):**
- Search lagu: `GET https://mobileservice.kugou.com/api/v3/search/song?version=9108&plat=0&pagesize=8&showtype=0&keyword={enc}`
  → `data.info[]` berisi `songname`, `singername`, `album_name`, `duration` (detik), `hash`.
- Cari kandidat: `GET https://lyrics.kugou.com/search?ver=1&man=yes&client=pc` + `&hash={hash}` ATAU `&keyword={enc}&duration={ms}` → `candidates[]` berisi `id` (string atau angka), `accesskey`.
- Unduh: `GET https://lyrics.kugou.com/download?fmt=lrc&charset=utf8&client=pc&ver=1&id={id}&accesskey={ak}` → `content` base64 UTF-8 LRC.

- [ ] **Step 1: Tulis test yang gagal di `src/lyrics/kugou.rs`**

```rust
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
        assert!(decode_base64("!!!" ).is_none());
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
```

- [ ] **Step 2: Jalankan test untuk memastikan gagal**

Run: `cargo test kugou`
Expected: FAIL, fungsi belum didefinisikan.

- [ ] **Step 3: Implementasi `src/lyrics/kugou.rs`**

Detail yang mengikat (port dari `KuGou.kt` BitChord):
- `parse_search(body)`: `data.info[]` → `Record` dengan `track_name = songname`, `artist_name = singername`, `album_name = album_name`, `duration = duration as f64`, `kugou_hash = Some(hash)`; lewati tanpa nama/hash.
- `parse_candidates(body)`: `candidates[]` → `(id, accesskey)`; `id` string atau angka.
- `decode_base64(s)`: decoder base64 standar (`A-Za-z0-9+/`, abaikan whitespace, terima `=`); `None` untuk karakter tidak valid.
- `strip_credits(lrc)`: hanya baris ber-timestamp `[mm:ss.xx]`/`[mm:ss.xxx]` yang dipertahankan (`\d{2}:\d{2}\.\d{2,3}` di awal baris). Baris kredit = teks setelah `]` berisi `:` atau `：` dengan isi tidak kosong sebelum dan sesudahnya, tanpa `[` sebelum titik dua. Potong dari awal sampai kredit terakhir dalam 30 baris pertama (atau seluruhnya bila < 30); lalu potong dari akhir sampai kredit terakhir dalam 30 baris terakhir sisa. Gabung dengan `\n`. `""` bila tidak ada baris ber-timestamp.
- `is_instrumental_notice(lrc)`: buang prefix timestamp tiap baris, trim, abaikan kosong; true bila ada baris dan semuanya memuat `纯音乐` lalu `欣赏` setelahnya.
- `parse_download(body)`: `content` → `decode_base64` → UTF-8 → `strip_credits` → tolak bila kosong atau `is_instrumental_notice`.
- `strip_parenthetical(s)`: buang segmen `(...)` dan `（...）` (dukung berulang), trim; bila hasil kosong kembalikan `s.trim()`.
- `keyword(title, artist, album)`: `"{title tanpa kurung} - {artist tanpa kurung}"` + `" {album}"` bila album tidak kosong, trim hasil.
- `pick_hashes(recs, duration_s)`: hanya record ber-`kugou_hash`; bila `Some(d)`, wajib `rec.duration > 0.0` dan `(rec.duration - d as f64).abs() <= 8.0`, urut selisih terdekat; bila `None`, pertahankan urutan API. Ambil maksimal 3.
- `lyrics(agent, hash, keyword, duration_s)`: pilih `hash` atau `keyword + duration` (ms, hanya bila `duration_s > 0`) ke URL search; status != 200/parse gagal/kandidat kosong → `None`; ambil kandidat pertama; download lalu `parse_download`.
- `provider_get(agent, key)`: `let kw = keyword(...)`; `search_agent` untuk `kw` (seperti pola `search_agent` YTM: `(reached, Option<Vec<Record>>)`); untuk tiap hash di `pick_hashes(recs, key.duration_s)`, coba `lyrics(agent, Some(&hash), None, None)`; bila ketemu balikan `(true, Some(lrc))`; fallback `lyrics(agent, None, Some(&kw), key.duration_s)`; balikan `(reached || fallback_reached, hasil)`. `search_agent` non-200 → `(true, None)`, tanpa respons → `(false, None)`.
- `search(query)`: `search_agent(&agent(), query).1`.
- `fetch_record(rec)`: hash dari `rec.kugou_hash`; coba `lyrics(&agent, Some(hash), None, None)`, fallback `lyrics(&agent, None, Some(&keyword(rec.track_name, rec.artist_name, rec.album_name)), duration)` dengan durasi `rec.duration > 0.0`.

- [ ] **Step 4: Jalankan test**

Run: `cargo test kugou`
Expected: semua test `kugou` PASS.

- [ ] **Step 5: Commit**

```bash
git add src/lyrics.rs src/lyrics/kugou.rs
git commit -m "feat: modul sumber lirik KuGou"
```

---

### Task 3: Sambungkan ke `Record`, `PROVIDERS`, dan `fetch_remote_lrc`

**Files:**
- Modify: `src/lyrics.rs`

**Interfaces:**
- Produces:
  - `Record.yt_video_id: Option<String>`, `Record.kugou_hash: Option<String>`
  - `pub fn search_youtube_music(query: &str) -> Option<Vec<Record>>`
  - `pub fn search_kugou(query: &str) -> Option<Vec<Record>>`
  - `fn youtube_music_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>)`
  - `fn kugou_get(agent: &ureq::Agent, key: &TrackKey) -> (bool, Option<String>)`
  - `fetch_remote_lrc` menangani `yt_video_id` dan `kugou_hash`.

- [ ] **Step 1: Tulis test yang gagal di modul tests `src/lyrics.rs`**

```rust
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
```

- [ ] **Step 2: Jalankan test untuk memastikan gagal**

Run: `cargo test --lib lyrics::tests::record_remote_yt_kugou_flags lyrics::tests::providers_place` (atau `cargo test record_remote_yt_kugou_flags`)
Expected: FAIL/compile error field belum ada.

- [ ] **Step 3: Implementasi di `src/lyrics.rs`**

- Deklarasi `mod kugou;` dan `mod ytmusic;`.
- Tambah dua field `#[serde(default)] pub yt_video_id: Option<String>` dan `#[serde(default)] pub kugou_hash: Option<String>` di `Record`; `Default` mengisi `None`; tambah ke tiga konstruktor eksplisit (`parse_netease_search`, `search_amll` area, `parse_qq_search` di `src/lyrics.rs`).
- `usable()` ikut true bila `yt_video_id`/`kugou_hash` ada; `plain_only()` mensyaratkan keduanya `None`.
- `preview()` mengembalikan satu baris placeholder saat `synced` kosong: `"Lirik YouTube Music diambil saat dipilih"` bila `yt_video_id` ada, `"Lirik KuGou diambil saat dipilih"` bila `kugou_hash` ada.
- `search_youtube_music` → `ytmusic::search`; `search_kugou` → `kugou::search`; `youtube_music_get` → `ytmusic::provider_get`; `kugou_get` → `kugou::provider_get`.
- `PROVIDERS`: sisipkan `("YouTube Music", youtube_music_get)` dan `("KuGou", kugou_get)` setelah `LRCMux` dan sebelum `LRCLIB`.
- `fetch_remote_lrc`: setelah cabang `netease_id`, tambah:
  ```rust
  } else if let Some(vid) = &rec.yt_video_id {
      ytmusic::fetch_lyrics(vid)
  } else if rec.kugou_hash.is_some() {
      kugou::fetch_record(rec)
  } else {
      None
  }
  ```

- [ ] **Step 4: Jalankan `cargo test`**

Run: `cargo test`
Expected: semua test PASS (termasuk test lama).

- [ ] **Step 5: Commit**

```bash
git add src/lyrics.rs
git commit -m "feat: daftarkan YouTube Music dan KuGou di pencarian otomatis"
```

---

### Task 4: Integrasi jendela "Cari Lagu" dan sinkron manual

**Files:**
- Modify: `src/main.rs`

**Interfaces:**
- Produces helpers:
  - `fn plain_preview_lines(text: &str) -> Vec<(String, String)>`
  - `fn selected_plain_only(w: &SearchWin) -> bool`
  - `remote_needs_preview(rec)` dan badge `remote` di `search_row` mengenali `yt_video_id`/`kugou_hash`.

- [ ] **Step 1: Tulis test yang gagal di modul tests `src/main.rs`**

```rust
#[test]
fn remote_preview_shows_plain_yt_lines_without_timestamps() {
    let mut w = SearchWin::default();
    w.results.push(SearchHit {
        rec: Record { yt_video_id: Some("vid".into()), ..Record::default() },
        source: "YouTube Music".into(),
        score: 1.0,
    });
    w.selected = Some(0);
    w.previews.insert(0, PreviewState::Loading);
    apply_search_msg(&mut w, 1, SearchMsg::Preview {
        seq: 1,
        index: 0,
        lrc: Some("Baris satu\nBaris dua".into()),
    });
    match w.previews.get(&0) {
        Some(PreviewState::Ready { lines, .. }) => {
            assert_eq!(lines, &vec![(String::new(), "Baris satu".into()), (String::new(), "Baris dua".into())]);
        }
        _ => panic!("harus Ready teks polos"),
    }
    assert!(selected_plain_only(&w));

    // Non-YouTube Music tetap menolak teks tanpa timestamp.
    w.results[0].rec = Record { netease_id: Some(1), ..Record::default() };
    w.previews.clear();
    w.previews.insert(0, PreviewState::Loading);
    apply_search_msg(&mut w, 1, SearchMsg::Preview { seq: 1, index: 0, lrc: Some("tanpa waktu".into()) });
    assert!(matches!(w.previews.get(&0), Some(PreviewState::Unavailable)));
}

#[test]
fn selected_plain_only_false_for_timed_yt_preview() {
    let mut w = SearchWin::default();
    w.results.push(SearchHit {
        rec: Record { yt_video_id: Some("vid".into()), ..Record::default() },
        source: "YouTube Music".into(),
        score: 1.0,
    });
    w.selected = Some(0);
    w.previews.insert(0, PreviewState::Ready {
        lrc: "[00:01.00] halo".into(),
        lines: vec![("00:01.00".into(), "halo".into())],
    });
    assert!(!selected_plain_only(&w));
    assert!(hit_can_apply(&w, Some(0)));
}
```

Tambahan di test `search_filter_matches_row_badge` yang sudah ada:
```rust
let yt = rec(r#"{"trackName":"A","ytVideoId":"vid"}"#);
let kg = rec(r#"{"trackName":"A","kugouHash":"hash"}"#);
for remote in [&yt, &kg] {
    assert!(!matches_filter(remote, LyricFilter::Synced));
    assert!(!matches_filter(remote, LyricFilter::Plain));
    assert!(matches_filter(remote, LyricFilter::All));
}
```

- [ ] **Step 2: Jalankan test untuk memastikan gagal**

Run: `cargo test plain_yt`
Expected: FAIL/compile error.

- [ ] **Step 3: Implementasi di `src/main.rs`**

- `remote_needs_preview`: tambah `|| rec.yt_video_id.is_some() || rec.kugou_hash.is_some()`.
- `search_row`: `let remote = rec.qq_mid.is_some() || rec.netease_id.is_some() || rec.yt_video_id.is_some() || rec.kugou_hash.is_some();`
- `plain_preview_lines`: trim tiap baris, buang kosong, map ke `(String::new(), line.to_string())`.
- `apply_search_msg` cabang `Preview`: hitung `let mut lines = lyrics::preview_lines(&lrc);`; bila kosong dan record `yt_video_id.is_some()` pakai `plain_preview_lines(&lrc)`.
- `selected_plain_only(w)`: true bila `h.rec.plain_only()` atau preview `Ready { lrc, .. }` dengan `lyrics::parse_checked(lrc).is_none()`. Ganti perhitungan `plain_only` di footer (`sel.is_some_and(|h| h.rec.plain_only())`) dengan `selected_plain_only(&self.search_win)`; hapus binding `sel` yang jadi tidak terpakai.
- `apply_search_pick` cabang `PreviewState::Ready { lrc, .. }`:
  ```rust
  let lrc = lrc.clone();
  if lyrics::parse_checked(&lrc).is_some() {
      self.apply_remote_lrc(&lrc, &source);
  } else {
      self.open_sync(&lrc);
  }
  ```
- `start_search`: array sumber jadi 6 entri, tambah `("YouTube Music", lyrics::search_youtube_music)` dan `("KuGou", lyrics::search_kugou)`.
- Teks status:
  - selesai: `format!("{count} hasil · LRCLIB + AMLL + NetEase + QQ Music + LRCMux + YouTube Music + KuGou")`
  - kosong saat mencari: `"Mencari di LRCLIB, AMLL, NetEase, QQ Music, YouTube Music, KuGou…"`

- [ ] **Step 4: Jalankan `cargo test`**

Run: `cargo test`
Expected: semua PASS.

- [ ] **Step 5: Commit**

```bash
git add src/main.rs
git commit -m "feat: YouTube Music dan KuGou di jendela Cari Lagu"
```

---

### Task 5: Verifikasi dan uji visual

**Files:**
- Tidak ada perubahan kode wajib; perbaiki hanya bila verifikasi menemukan masalah.

- [ ] **Step 1: Cek kompilasi dan test penuh**

Run: `cargo check` lalu `cargo test`
Expected: tanpa error; semua test PASS (jumlah test naik dari sebelumnya, termasuk test baru `ytmusic`, `kugou`, dan `main`).

- [ ] **Step 2: Build release**

Pastikan PATH WinLibs di depan, lalu:
```powershell
$env:PATH = "C:\Users\PONDOK\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin;$env:PATH"
cargo build --release --target-dir "D:\floating-lyrics\target"
```
Expected: `target\release\floating-lyrics.exe` terbentuk. Bila exe sedang berjalan dan terkunci, rename exe lama dulu.

- [ ] **Step 3: Uji visual**

Jalankan exe; buka "Cari Lagu" untuk lagu yang diuji (mis. "Allah Bersamamu — Nasyid Gontor", "Tamally Maak — Amr Diab"):
- Status sumber menyebut YouTube Music + KuGou; hasil baru muncul dengan badge "Lirik online"/sumbernya.
- Pilih hasil YouTube Music ber-timed: pratinjau menampilkan timestamp, tombol "Pakai lirik ini".
- Pilih hasil YouTube Music yang hanya teks polos: pratinjau menampilkan baris tanpa timestamp, tombol berubah "Sinkronkan"; menekannya membuka jendela "Sinkronkan Lirik"; menstempel lalu menyimpan menghasilkan lirik "Sinkron manual".
- Pilih hasil KuGou: pratinjau LRC muncul, memakainya menampilkan lirik tersinkron.

- [ ] **Step 4: Commit perbaikan (bila ada) dan serahkan**

```bash
git status --short
```
Bila ada perbaikan, commit dengan `fix:`/`feat:` bahasa Indonesia. Jangan push/merge/tag/rilis; laporkan branch dan hasil verifikasi ke user.
