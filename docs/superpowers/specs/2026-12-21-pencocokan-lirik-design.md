# Desain: pencocokan lirik lebih akurat (2026-12-21)

Status: draft, menunggu persetujuan.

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

Penanda: `OST`, `Soundtrack`, `Theme Song` (case-insensitive). Seri = teks di
sebelah penanda; judul = sisanya. Tanpa penanda → `(title, None)`. Dipanggil di
`parse_track` setelah `clean_title`, jadi `clean_title` tetap menangani kasus umum.

### 2. `parse_channel_artist(channel) -> Option<String>`

Channel YouTube yang tampil sebagai artis SMTC bisa generik atau resmi:

- Generik (bukan artis → `None`): `Animania Soundtrack`, `Anime OST`,
  `Various Artists`, dan pola berakhiran `Soundtrack`/`OST` tanpa nama artis.
- Resmi (→ nama artis): `FLOW Official YouTube Channel` → `FLOW`,
  `FLOW - Topic` → `FLOW` (sudah di `clean_artist`), `ArianaGrandeVEVO` → `Ariana Grande`.

Aturan: buang akhiran `Official YouTube Channel`, `VEVO`, `- Topic`; nama yang
tersisa jadi artis. Kalau sisanya generik, kembalikan `None`. Dipakai untuk
memperbaiki `artist` sebelum mencari.

### 3. Skor berbobot `score(record) -> f32`

Ganti `rank_records` dan `pick_best` dengan satu fungsi skor:

- judul 0.5 + artis 0.25 + durasi 0.25.
- artis kosong dan ada seri → seri 0.25 (menggantikan artis).
- artis & seri kosong → judul 0.75 + durasi 0.25.
- bonus synced +0.03.
- durasi: selisih ≤ 2 dtk = 1.0 penuh; ≥ 15 dtk = 0.0; di antaranya interpolasi linear.
- seri cocok ke `title`/`album`/`artist` (kata seri muncul di salah satunya).
- durasi tidak diketahui → komponen durasi dihilangkan, bobot dinormalkan.

`rank_records` mengurutkan berdasarkan skor; `pick_best` memilih skor tertinggi.

### 4. Ambang minimum

Pencarian otomatis (auto-fetch) menolak hasil dengan skor < 0.5 → perlakukan
sebagai `Missing`. Pencarian manual tidak menolak, tapi menampilkan skor dan
urutan skor menurun supaya pengguna tetap bisa memilih.

### 5. Satu sumber kebenaran skor

Skor yang sama dipakai di semua jalur: auto-fetch (`race_providers`), provider
cadangan, dan pencarian manual (jendela Cari Lagu). Tidak ada logika ranking ganda.

## File disentuh

- `src/lyrics.rs`: `parse_ost_title`, `parse_channel_artist`, `score`,
  `rank_records`, `pick_best`, wiring di `parse_track` + `race_providers`.
- `src/main.rs`: tampilkan skor di jendela Cari Lagu (kalau Task 5/6 belum
  menambahkannya).

## Non-goal

- Tidak mengubah endpoint provider atau format cache.
- Tidak menambah provider baru (itu Task 5).
- Tidak mengubah perilaku `clean_title` yang sudah lolos uji.

## Verifikasi

- Unit test `parse_ost_title` ketiga pola + tanpa penanda.
- Unit test `parse_channel_artist` generik vs resmi.
- Unit test skor: judul pas + durasi pas > judul pas + artis salah; hasil tanpa
  synced kalah dari yang synced; ambang 0.5 menolak kecocokan lemah.
- Kasus nyata: `Digimon OST - Butterfly` dan `FLOW - GO!!! Special Anime Movie`.
- `cargo test`, `cargo build --release`.
