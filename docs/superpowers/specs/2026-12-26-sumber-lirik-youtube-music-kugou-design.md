# Desain: Sumber Lirik YouTube Music dan KuGou

Tanggal: 2026-12-26
Status: menunggu persetujuan

## Tujuan

Menambah dua sumber lirik yang banyak dipakai pengguna untuk lagu di luar
katalog sumber sekarang:

- **YouTube Music** untuk lagu yang ada di katalog YouTube Music, termasuk
  nasyid Indonesia seperti Nasyid Gontor.
- **KuGou** untuk lagu berbahasa Arab dan katalog non-Inggris lain.

Keduanya harus jalan tanpa pengguna menempelkan URL atau videoId.

## Non-goal

- YouTube Captions belum dikerjakan. BitChord mengambilnya lewat
  `youtubei/v1/get_transcript`, tetapi request anonim sekarang dibalas
  `400 FAILED_PRECONDITION`; BitChord punya sesi login YouTube. Masuk daftar
  pekerjaan rumah fitur berikutnya bersama fitur login YouTube.
- Tidak ada pengaturan baru untuk mengaktifkan/menonaktifkan sumber.
- Tidak menambah dependency.

## Pendekatan yang dipertimbangkan

1. **Cari di katalog YouTube Music berdasarkan judul + artis, lalu ambil lirik
   timed** (dipilih). Terbukti untuk "Allah Bersamamu — Nasyid Gontor" dan
   "Bertaut — Nadin Amizah". Batasan: lagu yang hanya ada sebagai video YouTube
   di luar katalog YouTube Music tidak ketemu.
2. Cari di YouTube biasa lalu ambil captions/transcript. Ditunda karena
   `get_transcript` butuh sesi login dan `timedtext` bisa kosong.
3. Pengguna menempel URL/videoId manual. Tidak dipilih karena merepotkan.

Untuk KuGou hanya ada satu cara yang masuk akal: memindahkan alur tiga langkah
BitChord (cari lagu → cari lirik → unduh).

## Rancangan

### YouTube Music

Modul baru di `src/lyrics.rs` (fungsi privat, tanpa dependency baru):

- `ytmusic_search(agent, query) -> Vec<Record>`
  - `POST https://music.youtube.com/youtubei/v1/search?prettyPrint=false&hl=en`
  - Client anonim `WEB_REMIX` versi `1.20250101.01.00`, header `X-YouTube-Client-Name: 67`,
    `X-YouTube-Client-Version`, `Origin`/`Referer` YouTube Music.
  - Filter "Songs" (`params` yang sama dengan yang dipakai uji manual) supaya
    hasilnya lagu, bukan video sampah. Jika hasil kosong, coba tanpa filter lalu
    saring baris yang bertipe Song.
  - Setiap `musicResponsiveListItemRenderer` dipetakan ke `Record`:
    `track_name`, `artist_name`, `album_name`, `duration` (detik), dan field baru
    `yt_video_id`.

- `ytmusic_lyrics_for_video(agent, video_id) -> Option<YtMusicLyrics>`
  1. `POST .../next` body `{videoId, playlistId: "RDAMVM{videoId}", isAudioOnly: true}`.
  2. Cari `tabRenderer` berjudul "Lyrics" (case-insensitive); ambil
     `browseEndpoint { browseId, params }`.
  3. `POST .../browse` sebagai client anonim `ANDROID_MUSIC`
     (`clientVersion: "7.21.50"`, header `X-YouTube-Client-Name: 21`).
     Ini yang mengembalikan `timedLyricsData`; client web hanya memberi teks polos.
  4. Ada `timedLyricsData` → `Timed(lrc)`: ubah jadi LRC `[mm:ss.xx]baris`, urut
     waktu, lewati baris kosong dan penanda `♪`. Teks asli dipertahankan.
     Tidak ada → fallback teks polos `Plain(teks)`: ambil `description` dari
     `musicDescriptionShelfRenderer` di respons mobile, kalau tidak ada minta
     ulang lewat client `WEB_REMIX` dan ambil shelf yang sama (urutan fallback
     BitChord). Buang penanda `♪`, rapikan baris kosong.

- Provider otomatis `youtube_music_get(agent, key)`:
  - Query = judul + artis dari SMTC.
  - Skor kandidat dengan `score()` yang sudah ada, batasi durasi ±15 detik dan
    judul harus cocok.
  - Coba maksimal 2 kandidat teratas sampai ada yang punya lirik `Timed`.
  - Hanya `Timed` yang dihitung sebagai hasil. Lirik polos tidak masuk pencarian
    otomatis karena tidak bisa ditampilkan sebagai lirik tersinkron; user
    mengambilnya lewat jendela "Cari Lagu".

- Pencarian manual `search_youtube_music(query) -> Option<Vec<Record>>`:
  hasil pencarian lagu YouTube Music apa adanya, dengan skor dari UI yang sudah
  ada. Hasil yang hanya punya lirik polos tetap bisa dipakai lewat alur di
  bawah.

- Pratinjau/pemakaian hasil `yt_video_id` (lirik polos memakai fitur yang ada):
  - `fetch_remote_lrc()` mengembalikan LRC timed bila ada; bila tidak, teks
    polos `Plain`.
  - Pratinjau menampilkan baris polos dengan timestamp kosong (seperti
    `plain_lyrics` sekarang).
  - Saat dipakai: hasil `Timed` disimpan dan ditampilkan seperti remote lain.
    Hasil polos tidak lewat `apply_remote_lrc` (yang menolak teks tanpa
    timestamp), melainkan memanggil `open_sync` yang sudah ada. Tombol pakai
    berubah menjadi "Sinkronkan", jendela "Sinkronkan Lirik" terbuka, user
    menstempel baris sambil lagu berjalan, lalu tersimpan sebagai lirik
    "Sinkron manual".

### KuGou

Modul baru di `src/lyrics.rs`:

- `kugou_search_songs(agent, keyword) -> Option<Vec<KugouSong>>`
  - `GET https://mobileservice.kugou.com/api/v3/search/song?version=9108&plat=0&pagesize=8&showtype=0&keyword=...`
  - Ambil `hash`, `songname`, `singername`, `album_name`, `duration` (detik).

- `kugou_lyrics(agent, hash: Option<&str>, keyword: Option<&str>, duration_s: Option<u64>)`
  - Cari kandidat di `https://lyrics.kugou.com/search?ver=1&man=yes&client=pc`
    memakai `hash=...` atau `keyword=...&duration={ms}`.
  - Ambil kandidat pertama: `id`, `accesskey`.
  - Unduh `https://lyrics.kugou.com/download?fmt=lrc&charset=utf8&client=pc&ver=1&id=...&accesskey=...`,
    decode `content` base64 (helper internal kecil, ada unit test).
  - Buang baris kredit di awal/akhir (pola `label: isi`, maksimal 30 baris dari
    tiap ujung, sama seperti BitChord). Tolak lirik yang isinya hanya pemberitahuan
    instrumental `纯音乐...欣赏`.

- Provider otomatis `kugou_get(agent, key)`:
  - Keyword = `judul - artis` (nama dalam kurung dibuang) + album bila ada.
  - Cari lagu, saring durasi ±8 detik, urutkan yang paling dekat.
  - Coba maksimal 3 `hash` teratas lewat `kugou_lyrics(hash=...)`.
  - Fallback: `kugou_lyrics(keyword=..., duration_s=...)`.
  - Balikan `(reached, lrc)` mengikuti tipe `Provider` yang sudah ada.

- Pencarian manual `search_kugou(query) -> Option<Vec<Record>>`:
  hasil pencarian lagu KuGou dipetakan ke `Record` dengan field baru
  `kugou_hash`. Lirik baru diambil saat pratinjau/dipilih.

### Perubahan bersama

- `Record` di `src/lyrics.rs` mendapat dua field opsional baru:
  `yt_video_id: Option<String>` dan `kugou_hash: Option<String>`.
  `usable()`, `plain_only()`, `preview()`, `remote_needs_preview()`, dan badge
  baris hasil di `src/main.rs` ikut menganggap keduanya sebagai sumber remote
  (badge "Lirik online", pratinjau diambil saat dipilih).
- `fetch_remote_lrc()` menangani dua field baru itu. Untuk `yt_video_id` hasilnya
  bisa LRC timed atau teks polos. `apply_search_pick()` mengecek apakah pratinjau
  punya timestamp: kalau tidak, panggil `open_sync` alih-alih `apply_remote_lrc`.
- `PROVIDERS` urutannya:
  `Boidu`, `LyricsPlus`, `AMLL`, `LRCMux`, `YouTube Music`, `KuGou`,
  `LRCLIB`, `LRCLIB`, `Netease`, `QQ Music`.
  Sumber kata-per-kata tetap di atas; YouTube Music dan KuGou didahulukan
  sebelum LRCLIB/NetEase/QQ. Kalau sumber lain sudah memberi lirik lebih cepat,
  sumber itu tetap menang.
- Thread "Cari Lagu" di `src/main.rs` menambah dua sumber baru; teks status
  sumber diperbarui.
- Helper POST JSON (`ureq`) untuk request Innertube. Tidak ada crate baru.

## Yang diserahkan ke pelaksana

- Bentuk persis path JSON Innertube dan cara paling tahan banting membaca baris
  hasil pencarian YouTube Music.
- Nilai ambang skor/durasi dan jumlah kandidat yang dicoba.
- Teks UI pendek untuk badge/status.
- Penempatan helper agar `src/lyrics.rs` tidak makin sulit dibaca (boleh file
  modul baru bila lebih rapi).

## Verifikasi

- `cargo check`
- `cargo test`: unit test parser/konversi memakai cuplikan respons asli
  (pencarian YouTube Music, `timedLyricsData` → LRC, fallback teks polos dari
  `musicDescriptionShelfRenderer`, decode base64 KuGou, pembuangan kredit dan
  deteksi instrumental).
- `cargo build --release --target-dir "D:\floating-lyrics\target"`.
- Uji visual jendela "Cari Lagu" dengan sumber baru, termasuk hasil YouTube
  Music yang hanya teks polos: tombol "Sinkronkan" membuka jendela "Sinkronkan
  Lirik" dan hasil stempel tersimpan sebagai "Sinkron manual".

## Pekerjaan rumah berikutnya

- **YouTube Captions** setelah ada sesi/login YouTube: pakai alur BitChord
  (`get_transcript` + `transcriptCueRenderer`), ditaruh paling akhir setelah
  semua sumber gagal. Perlu fitur login YouTube atau sesi cookie yang aman.
- **SimpMusic / YouTube Captions** memakai videoId yang sama; bisa ikut
  dipertimbangkan setelah sesi YouTube tersedia.
