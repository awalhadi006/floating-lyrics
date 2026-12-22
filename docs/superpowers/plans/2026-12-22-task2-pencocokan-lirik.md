# Plan: pencocokan lirik berbobot (Task 2)

Spec: `docs/superpowers/specs/2026-12-21-pencocokan-lirik-design.md`
Scope: hanya `src/lyrics.rs` + test di file yang sama. Tidak ada perubahan UI.
Urutan: kerjakan sebelum Task 5 (Task 5 menampilkan skor yang dihasilkan di sini).

## Tujuan

Satu fungsi skor dipakai semua jalur (auto-fetch + manual search). Skor berbobot
menolak kecocokan lemah (ambang 0.5 di auto-fetch), kenali pola judul OST dan
channel artis generik.

## Keputusan yang harus diketahui implementer

- `parse_ost_title` dipanggil **di dalam `score`**, bukan di `parse_track` (nilai
  balik `parse_track` jadi kunci cache + teks tampilan; men-strip "Digimon OST"
  di sana akan mengubah identitas cache). Series dipakai hanya untuk mencocokkan.
- `parse_channel_artist` dipanggil **di dalam `parse_track`** untuk mengganti /
  melengkapi `clean_artist` pada artis SMTC yang generik.
- `pick_best` mengubah signature dari `(records, duration_s)` jadi `(records, key)`.

## Nilai dari spec

- Bobot: judul 0.5, artis 0.25, durasi 0.25.
- Artis kosong + ada series → series menggantikan artis (0.25).
- Artis & series kosong → judul 0.75 + durasi 0.25.
- Bonus synced +0.03.
- Durasi: selisih ≤ 2 dtk = 1.0; ≥ 15 dtk = 0.0; antara itu interpolasi linear.
- Series cocok = kata series muncul di `track_name`/`album_name`/`artist_name`.
- Durasi tak diketahui → komponen durasi dibuang, bobot dinormalisasi ulang.
- Ambang auto-fetch: skor < 0.5 → tolak (anggap `Missing`).

## Task 1 — `parse_ost_title`

`src/lyrics.rs`, dekat `clean_title` (lyrics.rs:249).

```rust
/// Pisahkan judul OST dari nama seri. Balikan (judul, Some(series)) bila ada
/// penanda OST/Soundtrack/Theme Song (case-insensitive); else (title, None).
pub fn parse_ost_title(title: &str) -> (String, Option<String>);
```

Pola yang harus lolos:
- `Digimon OST - Butterfly` → `("Butterfly", Some("Digimon"))`
- `Butterfly - Digimon OST` → `("Butterfly", Some("Digimon"))`
- `Butterfly (Digimon OST)` → `("Butterfly", Some("Digimon"))`
- tanpa penanda → `(title as-is, None)`

Test unit di `mod tests` (pola yang sama seperti `clean_title`): 3 pola + kasus tanpa
penanda.

## Task 2 — `parse_channel_artist`

```rust
/// Nama artis dari channel SMTC. Generik -> None; resmi -> nama artis.
pub fn parse_channel_artist(channel: &str) -> Option<String>;
```

- Buang akhiran `Official YouTube Channel`, `VEVO`, `- Topic` (case-insensitive).
- Sisa kosong, atau sisa generik (`Various Artists`, berakhiran `Soundtrack`/`OST`
  tanpa nama artis) → `None`.
- Resmi: `FLOW Official YouTube Channel` → `Some("FLOW")`,
  `ArianaGrandeVEVO` → `Some("Ariana Grande")`.

Test: kasus generik (`Animania Soundtrack`, `Anime OST`, `Various Artists` → None)
vs resmi (dua contoh di atas).

## Task 3 — wire ke `parse_track`

`parse_track` (lyrics.rs:307). Sebelum `clean_artist(artist_raw)`, coba
`parse_channel_artist(artist_raw)` dulu; kalau `Some`, pakai itu sebagai `hint`,
kalau `None`, fallback ke `clean_artist` seperti sekarang. Jangan ubah perilaku
`clean_title` yang sudah lolos uji.

## Task 4 — `score`, `pick_best`, `rank_records`

```rust
/// Skor kecocokan 0.0..=1.0. Match = 1.0 bila teks sama (case-insensitive),
/// else fraksi kata query yang muncul di field (0..1).
fn score(
    rec: &Record,
    title: &str,
    artist: &str,
    duration_s: Option<u64>,
) -> f32;
```

Implementasi: series diambil dari `parse_ost_title(title)` di dalam `score`.
Komponen judul/artis/series memakai aturan bobot di atas; `duration_s` tak
diketahui → normalisasi (bagi total bobot yang tersisa). `rec.synced().is_some()`
→ `+0.03`.

```rust
/// Hasil auto-fetch: skor tertinggi, tolak skor < 0.5 -> None.
pub fn pick_best(records: &[Record], key: &TrackKey) -> Option<Record>;
/// Urutkan hasil manual menurun berdasar skor. Query bebas dipecah " - " -> title/artist.
pub fn rank_records(records: &mut [Record], query: &str, duration_s: Option<u64>);
```

`rank_records` **tetap** signature `(records, query, duration_s)` supaya
`main.rs:1729` tidak berubah; di dalamnya query dipecah ` - ` jadi title/artist lalu
dipanggil `score`. `pick_best` ubah ke `(records, key)` dan panggil `score` dengan
`key.title`/`key.artist`/`key.duration_s`.

## Task 5 — perbarui pemanggil + test

- `lrclib_search` (lyrics.rs:717): `pick_best(&recs, key.duration_s)` →
  `pick_best(&recs, key)`.
- Test lama `pick_best(&recs(), Some(202))` (lyrics.rs:1536) → bangun `TrackKey`.
- Test skor baru: judul pas + durasi pas > judul pas + artis salah; hasil non-synced
  kalah dari synced; ambang 0.5 menolak kecocokan lemah.

## Verifikasi

- `cargo test` (semua test lama + baru hijau).
- `cargo build --release --target-dir "D:\floating-lyrics\target"`.
- Kasus nyata: `Digimon OST - Butterfly`, `FLOW - GO!!! Special Anime Movie`.

## Risiko / yang belum dicek

- `score` memakai "fraksi kata query muncul di field" sebagai proxy match — belum
  ada spesifikasi metrik fuzzy yang lebih ketat. Kalau hasil buruk di kasus nyata,
  perketat di Task 2 sebelum Task 5 memakainya untuk label skor.
- Provider non-search (Boidu/AMLL/LRCMux) tidak diskor; ambang 0.5 hanya berlaku di
  `lrclib_search`/`pick_best`. Ini sesuai spec, tapi berarti auto-fetch dari Boidu
  tidak pernah ditolak skor.
