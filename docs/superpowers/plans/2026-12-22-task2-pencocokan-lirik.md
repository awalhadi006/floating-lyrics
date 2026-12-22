# Plan: pencocokan lirik berbobot (Task 2)

Spec: `docs/superpowers/specs/2026-12-21-pencocokan-lirik-design.md`
Status: selesai 2026-12-22 di branch `feat/pencocokan-lirik-berbobot`.
Scope: `src/lyrics.rs` + dua baris wiring di `src/main.rs` (kunci lagu dan
prefill Cari Lagu). Tidak ada perubahan UI.
Urutan: kerjakan sebelum Task 5 (Task 5 menampilkan skor yang dihasilkan di sini).

## Tujuan

Satu fungsi skor dipakai semua jalur berdaftar (auto-fetch LRCLIB + pencarian
manual). Skor berbobot menolak kecocokan lemah (ambang 0.5 dan judul wajib
cocok minimal satu kata di auto-fetch), kenali pola judul OST dan channel artis
generik.

## Keputusan yang harus diketahui implementer

- `parse_ost_title` dipanggil **sebelum `clean_title`** di `parse_track_full`,
  bukan hanya di `score`. `clean_title` memecah `Digimon OST - Butterfly` jadi
  judul + artis "Digimon OST" (dan meratakan `Butterfly (Digimon OST)`), jadi
  seri hilang kalau `parse_ost_title` baru dipanggil di `score`.
- `parse_track_full(title_raw, artist_raw) -> (judul, artis, Option<seri>)`;
  `parse_track` membungkusnya dan membuang seri (dipakai teks tampilan).
- `TrackKey.series` menyimpan seri untuk `score`. Seri **tidak** masuk
  `strkey`/`stable_id`, jadi identitas cache tidak berubah karena seri; judul
  key tetap bersih supaya query provider tidak ikut membawa "(Seri OST)".
- `parse_channel_artist` dipanggil di `parse_track_full` sebagai pengganti
  `clean_artist` untuk artis SMTC; tanpa fallback, karena channel generik
  memang bukan artis.
- `pick_best` mengubah signature dari `(records, duration_s)` jadi `(records, key)`
  dan memakai skor + tie-break durasi terdekat.
- `rank_records` **tetap** signature `(records, query, duration_s)` supaya
  `main.rs:1729` tidak berubah.

## Nilai dari spec

- Bobot: judul 0.5, artis 0.25, durasi 0.25.
- Artis kosong + ada series → series menggantikan artis (0.25).
- Artis & series kosong → judul 0.75 + durasi 0.25.
- Bonus synced +0.03 (maksimum 1.03; tampilan memakai min(skor, 1.0)).
- Durasi: selisih ≤ 2 dtk = 1.0; ≥ 15 dtk = 0.0; antara itu interpolasi linear.
- Series cocok = kata series muncul di `track_name`/`album_name`/`artist_name`.
- Durasi tak diketahui → komponen durasi dibuang, bobot dinormalisasi ulang.
- Ambang auto-fetch: skor < 0.5 **atau** tidak ada kata judul yang cocok → tolak.
- Pencocokan kata memakai kata utuh (tanda baca diabaikan), bukan substring;
  kata ≥ 4 huruf boleh cocok sebagai bagian kata.

## Task 1 — `parse_ost_title`

`src/lyrics.rs`, dekat `clean_title`.

```rust
/// Pisahkan judul OST dari nama seri. Balikan (judul, Some(series)) bila ada
/// penanda OST/Soundtrack/Theme Song (case-insensitive); else (title, None).
pub fn parse_ost_title(title: &str) -> (String, Option<String>);
```

Pola yang harus lolos:
- `Digimon OST - Butterfly` → `("Butterfly", Some("Digimon"))`
- `Butterfly - Digimon OST` → `("Butterfly", Some("Digimon"))`
- `Butterfly (Digimon OST)` → `("Butterfly", Some("Digimon"))`
- `Butterfly (Digimon OST) (Live)` → `("Butterfly", Some("Digimon"))`
- `Naruto Soundtrack - Wind`, `Wind (Naruto Theme Song)`, huruf kecil → dikenali
- tanpa penanda → `(title as-is, None)`

Implementasi: penanda dicocokkan per kata utuh; grup kurung mana pun diperiksa
(bukan hanya yang terakhir); bracket noise di sisa judul dibuang.

## Task 2 — `parse_channel_artist`

```rust
/// Nama artis dari channel SMTC. Generik -> None; resmi -> nama artis.
pub fn parse_channel_artist(channel: &str) -> Option<String>;
```

- Buang akhiran `Official YouTube Channel`, `VEVO`, `- Topic` (case-insensitive,
  berulang sampai tidak ada lagi).
- Sisa kosong/"Topic", `Various Artists`, atau berakhiran kata `Soundtrack`/`OST`
  → `None`.
- Resmi: `FLOW Official YouTube Channel` → `Some("FLOW")`,
  `FLOW - Topic` → `Some("FLOW")`, `ArianaGrandeVEVO` → `Some("Ariana Grande")`,
  `ArtistVEVO - Topic` → `Some("Artist")`, `Vevo Official YouTube Channel` → `None`.

## Task 3 — wire ke `parse_track_full`

```rust
pub fn parse_track_full(title_raw: &str, artist_raw: &str)
    -> (String, String, Option<String>);
pub fn parse_track(title_raw: &str, artist_raw: &str) -> (String, String);
```

- `parse_ost_title(title_raw)` dulu; kalau ada seri, `clean_title` hanya
  dijalankan pada bagian judulnya.
- `hint = parse_channel_artist(artist_raw)`; logika tukar judul/artis (`mentions`)
  tidak berubah.
- `main.rs` `on_snapshot`: `parse_track_full` → `TrackKey { .., series }`.

## Task 4 — `score`, `pick_best`, `rank_records`

```rust
/// Skor kecocokan: judul/artis/durasi berbobot + bonus synced. `series`
/// menggantikan artis saat artis kosong; `None` → seri diambil dari judul.
fn score(rec: &Record, title: &str, artist: &str,
         series: Option<&str>, duration_s: Option<u64>) -> f32;

/// Auto-fetch: skor tertinggi; tolak skor < 0.5 atau judul tanpa kata cocok.
pub fn pick_best(records: &[Record], key: &TrackKey) -> Option<Record>;

/// Urutkan hasil manual menurun berdasar skor. Query bebas dipecah " - ".
pub fn rank_records(records: &mut [Record], query: &str, duration_s: Option<u64>);
```

- `field_match`/`series_match` memakai kata utuh alfanumerik lowercase.
- `pick_best`: filter synced → skor → ambang + syarat judul → tie-break skor
  tertinggi, lalu durasi terdekat, lalu record yang lebih awal.
- `rank_records`: `split_once(" - ")` → judul/artis; tanpa pemisah seluruhnya judul.

## Task 5 — perbarui pemanggil + test

- `lrclib_search`: `pick_best(&recs, key)`.
- `main.rs` `open_search`: prefill `Judul - Artis` (judul saja bila artis kosong),
  sesuai format yang dipecah `rank_records`.
- Test: pola OST (termasuk bracket noise), channel generik/resmi/akhiran ganda,
  bobot judul-artis-durasi, seri menggantikan artis, synced menang, ambang +
  syarat judul, kata pendek vs substring, tanda baca, kasus nyata
  `Digimon OST - Butterfly` (end-to-end lewat `parse_track_full`) dan
  `FLOW - GO!!! Special Anime Movie`.

## Verifikasi

- `cargo test` → 90 lolos, 0 gagal, 1 ignored (butuh jaringan).
- `cargo check`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko / yang belum dicek

- Metrik kecocokan masih "fraksi kata judul/artis yang sama" — belum ada fuzzy
  matching (typo, plural, romanisasi). Kalau hasil buruk di kasus nyata,
  perketat di sini sebelum Task 5 memakainya untuk label skor.
- Provider yang mencari berdasarkan nama (Boidu/AMLL/LRCMux/dll) tidak diskor:
  provider hanya mengembalikan lrc, bukan daftar record, jadi tidak ada yang
  bisa diranking. Ambang 0.5 hanya berlaku di `lrclib_search`/`pick_best` dan
  pencarian manual. Ini batasan spec §5, bukan kelalaian implementasi.
- Lirik manual untuk lagu berjudul OST yang tersimpan dengan artis lama
  ("Digimon OST") tidak ketemu lagi karena identitasnya kini judul + artis asli.
