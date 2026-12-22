# Desain: pencocokan lirik lebih akurat (2026-12-21)

Status: diimplementasi 2026-12-22 di branch `feat/pencocokan-lirik-berbobot`
(revisi 2026-12-22: seri OST dibawa lewat `parse_track_full`, ambang wajib judul,
dan skor hanya untuk pencarian berdaftar — lihat catatan per bagian).

## Maksud

Ranking hasil lirik sekarang kasar: `rank_records` (lyrics.rs:421) mengurutkan
berdasarkan jumlah kata judul yang cocok, lalu artis, lalu selisih durasi —
tanpa bobot dan tanpa ambang minimum. `pick_best` (lyrics.rs:399) hanya memilih
durasi terdekat di antara hasil bersinkron. Akibatnya lagu yang salah bisa
terpilih kalau itu satu-satunya hasil bersinkron, dan judul OST / channel generik
sering keliru menggeser judul-artis.

Tujuan: cocokkan judul + artis + durasi secara berbobot, kenali pola judul OST
dan channel artis, lalu tolak kecocokan lemah.

## Kondisi sekarang

- `parse_track` (lyrics.rs:307) memakai `clean_title` + `clean_artist` + heuristik
  `mentions`. Sudah menangani `- Topic`, akhiran YouTube, bracket noise.
- `rank_records` (lyrics.rs:421): urutkan judul-hit → artis-hit → durasi.
- `pick_best` (lyrics.rs:399): filter bersinkron → durasi terdekat (atau pertama
  kalau durasi tidak diketahui).
- Tidak ada ambang: hasil lemah tetap lolos.

## Perubahan

### 1. `parse_ost_title(title) -> (String, Option<String>)`

Kenali tiga pola judul OST dan pisahkan judul dari nama seri:

- `Digimon OST - Butterfly` → ("Butterfly", Some("Digimon"))
- `Butterfly - Digimon OST` → ("Butterfly", Some("Digimon"))
- `Butterfly (Digimon OST)` → ("Butterfly", Some("Digimon"))

Penanda: `OST`, `Soundtrack`, `Theme Song` (case-insensitive, dicocokkan per
kata utuh supaya "Ghost" tidak dianggap OST). Seri = teks di sebelah penanda;
judul = sisanya. Grup kurung mana pun yang memuat penanda dikenali (jadi
`Butterfly (Digimon OST) (Live)` tetap jalan; bracket noise dibuang dari judul).
Tanpa penanda → `(title, None)`.

Revisi 2026-12-22: `parse_ost_title` tidak cukup dipanggil di `score` saja.
`parse_track` menjalankan `clean_title` lebih dulu, dan `clean_title` sudah
memecah `Digimon OST - Butterfly` jadi judul "Butterfly" + artis "Digimon OST"
(atau meratakan `Butterfly (Digimon OST)` jadi "Butterfly Digimon OST"), sehingga
seri hilang sebelum `score` melihat judul. Karena itu:

- `parse_track_full(title_raw, artist_raw) -> (judul, artis, Option<seri>)`
  memanggil `parse_ost_title(title_raw)` **sebelum** `clean_title`, lalu
  membersihkan bagian judul saja. `parse_track` tetap ada dan membungkusnya
  (dipakai teks tampilan).
- Judul di `TrackKey` tetap bersih ("Butterfly") supaya query provider dan
  identitas cache tidak berubah bentuk; seri dibawa di field
  `TrackKey.series` (tidak ikut `strkey`/`stable_id`) dan dipakai `score`.

### 2. `parse_channel_artist(channel) -> Option<String>`

Channel YouTube yang tampil sebagai artis SMTC bisa generik atau resmi:

- Generik (bukan artis → `None`): `Animania Soundtrack`, `Anime OST`,
  `Various Artists`, `Vevo`, dan pola berakhiran `Soundtrack`/`OST` tanpa nama artis.
- Resmi (→ nama artis): `FLOW Official YouTube Channel` → `FLOW`,
  `FLOW - Topic` → `FLOW`, `ArianaGrandeVEVO` → `Ariana Grande`.

Aturan: buang akhiran `Official YouTube Channel`, `VEVO`, `- Topic` berulang kali
(jadi `ArtistVEVO - Topic` → `Artist`); nama yang tersisa jadi artis. Nama
VEVO dipecah CamelCase (`ArianaGrande` → `Ariana Grande`). Kalau sisanya generik,
kembalikan `None`. Dipakai untuk memperbaiki `artist` sebelum mencari; tidak ada
fallback ke `clean_artist` karena `parse_channel_artist` sudah mencakup
pembersihan `- Topic`/kosong/"Topic" dan fallback akan memasukkan lagi channel
generik.

### 3. Skor berbobot `score(record, title, artist, series, duration) -> f32`

Ganti `rank_records` dan `pick_best` dengan satu fungsi skor:

- judul 0.5 + artis 0.25 + durasi 0.25.
- artis kosong dan ada seri → seri 0.25 (menggantikan artis).
- artis & seri kosong → judul 0.75 + durasi 0.25.
- bonus synced +0.03.
- durasi: selisih ≤ 2 dtk = 1.0 penuh; ≥ 15 dtk = 0.0; di antaranya interpolasi linear.
- seri cocok ke `title`/`album`/`artist` (kata seri muncul di salah satunya).
- durasi tidak diketahui → komponen durasi dihilangkan, bobot dinormalkan.
- pencocokan kata memakai kata utuh (tanda baca diabaikan, `GO!!!` → `go`),
  bukan substring, supaya kata pendek seperti "go" tidak cocok dengan "goodbye";
  kata ≥ 4 huruf boleh cocok sebagai bagian kata (judul CJK/panjang yang dipotong
  berbeda).
- skor dasar 0..1; bonus synced membuat maksimum 1.03. Tampilan skor (Task 5)
  memakai `min(skor, 1.0)`.

`rank_records` mengurutkan berdasarkan skor; `pick_best` memilih skor tertinggi,
seri skor dipecah durasi terdekat (kalau diketahui), lalu record yang lebih awal.

### 4. Ambang minimum

Pencarian otomatis (auto-fetch) menolak hasil dengan skor < 0.5 **atau** judul
yang tidak berbagi satu kata pun dengan query → perlakukan sebagai `Missing`.
Syarat judul ditambahkan 2026-12-22 karena artis + durasi + bonus synced saja
sudah 0.53: lagu lain oleh artis yang sama dengan durasi mirip bisa lolos.
Pencarian manual tidak menolak, tapi menampilkan skor dan urutan skor menurun
supaya pengguna tetap bisa memilih.

### 5. Satu sumber kebenaran skor

Skor yang sama dipakai di semua jalur yang mengembalikan **daftar** kandidat:
auto-fetch LRCLIB (`lrclib_search`/`pick_best`) dan pencarian manual
(`rank_records`). Provider yang mencari berdasarkan nama (`Boidu`, `LyricsPlus`,
`AMLL`, `LRCMux`, `LRCLIB get`, `Netease`) tidak mengembalikan metadata record,
hanya lrc, jadi tidak ada daftar untuk diskor — kecocokan sudah ditentukan oleh
parameter query `track_name`/`artist_name`. Tidak ada logika ranking ganda.

## File disentuh

- `src/lyrics.rs`: `parse_ost_title`, `parse_channel_artist`, `parse_track_full`,
  `score`, `rank_records`, `pick_best`, `TrackKey.series`, `lrclib_search`.
- `src/main.rs`: satu baris wiring `parse_track_full` di `on_snapshot` dan format
  prefill Cari Lagu `Judul - Artis` (sesuai format query `rank_records`).

## Non-goal

- Tidak mengubah endpoint provider atau format cache.
- Tidak menambah provider baru (itu Task 5).
- Tidak mengubah perilaku `clean_title` yang sudah lolos uji.

## Verifikasi

- Unit test `parse_ost_title`: tiga pola, penanda `Soundtrack`/`Theme Song`,
  lowercase, bracket noise setelah penanda, tanpa penanda.
- Unit test `parse_channel_artist`: generik vs resmi, akhiran ganda.
- Unit test skor: judul pas + artis pas > judul pas + artis salah; seri
  menggantikan artis kosong; hasil tanpa synced kalah dari yang synced; ambang
  0.5 dan syarat judul menolak kecocokan lemah; kata pendek tidak cocok di dalam
  kata lain; tanda baca tidak menghalangi.
- Kasus nyata: `Digimon OST - Butterfly` (lewat `parse_track_full` sampai
  `pick_best`) dan `FLOW - GO!!! Special Anime Movie`.
- `cargo test` (90 test hijau, 1 ignored butuh jaringan), `cargo check`,
  `cargo build --release`.

