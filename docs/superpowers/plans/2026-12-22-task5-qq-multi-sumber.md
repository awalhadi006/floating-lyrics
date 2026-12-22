# Plan: QQ Music + pencarian manual multi-sumber (Task 5)

Spec: `docs/superpowers/specs/2026-12-21-qq-music-multi-sumber-design.md`
Scope: `src/lyrics.rs` + `src/main.rs`.
Prasyarat: Task 2 (skor) sudah masuk; label skor di UI pakai `score` dari sana.

## Tujuan

Jendela Cari Lagu menjalankan LRCLIB + AMLL + NetEase + QQ bersamaan, hasil digabung,
diberi label sumber + skor, urut skor menurun. Tambah provider QQ Music untuk
auto-fetch.

## Keputusan

- Hasil pencarian manual dibungkus struct baru (bukan `Record` polos) supaya bisa
  bawa label sumber + skor:

```rust
struct SearchHit { rec: Record, source: String, score: f32 }
```

  Ganti `SearchWin.results: Vec<Record>` → `Vec<SearchHit>` (main.rs:1163). Ini
  mengubah `search_row`/`apply_search_pick` untuk membaca `.rec`.

- Query bebas dipecah jadi variasi lewat satu helper `parse_query`, dipakai Task 5
  dan nanti Task 6 (progress menampilkan "sedang cari <variasi>").

## Task 1 — parse query manual

`src/lyrics.rs`:

```rust
/// Pecah kueri bebas jadi variasi: "Judul - Artis" -> ["Judul Artis", "Judul", "Artis"].
/// Tanpa " - " -> [kueri asli]. Dedup, pertahankan urutan.
pub fn parse_query(query: &str) -> Vec<String>;
```

Test unit: `Judul - Artis` → 3 variasi; `Judul` polos → 1; `a - b - c` → potong di
pemisah pertama.

## Task 2 — `search_qq`

`src/lyrics.rs`:

```rust
pub fn search_qq(query: &str) -> Option<Vec<Record>>;
```

- Endpoint QQ Music (cari lagu) + header `Referer` wajib. `ureq` set header lewat
  `.set("Referer", ...)` di `Agent::get`.
- Petakan respons → `Record` (isi `synced_lyrics`/`plain_lyrics` bila tersedia di
  respons pencarian; kalau QQ butuh request kedua per-id, ikuti pola `netease_id` +
  `netease_lrc`).
- Test unit dengan fixture JSON statis (bukan jaringan): beri JSON contoh → assert
  `Vec<Record>` yang benar.

> Catatan untuk implementer: endpoint persis QQ Music berubah-ubah & butuh `Referer`.
> Pin endpoint yang aktif saat coding; kalau pencarian QQ membutuhkan dua hop
> (search → get lyric per id), jadikan `search_qq` mengembalikan `Record` dengan
> `synced_lyrics` kosong + id di `amll_id`-style field baru, lalu ambil lirik saat
> dipilih (pola `fetch_amll_id`).

## Task 3 — `search_netease` + perluas `NeteaseSong`

`src/lyrics.rs`:

```rust
pub fn search_netease(query: &str) -> Option<Vec<Record>>;
```

- `NeteaseSong` (lyrics.rs:876) sekarang cuma `id: u64`. Tambah field
  `name: Option<String>` + `artists` (array `{ name }`) untuk bisa buat daftar.
- `search_netease`: panggil endpoint search yang sama dengan `netease_get`
  (`music.163.com/api/cloudsearch/pc`) tapi `limit` lebih besar (mis. 10), petakan
  tiap song ke `Record` (title/artist/duration). Jangan duplikasi parser `netease_id`.
- Test unit fixture statis.

## Task 4 — `qq_get` ke `PROVIDERS`

`src/lyrics.rs`, `PROVIDERS` (lyrics.rs:662). Tambah `("QQ", qq_get)` di posisi
prioritas yang wajar (setelah Netease). `qq_get` = `(agent, key)` → `(bool, Option<String>)`
seperti provider lain, memakai endpoint get-by-title. Kalau QQ tidak punya get-by-title
murah, lewati auto-fetch (jangan tambah `qq_get`) dan cukup `search_qq` untuk manual —
catat di sini.

## Task 5 — jendela cari multi-sumber

`src/main.rs`, `start_search` (main.rs:1706):

- Thread jalankan 4 sumber (LRCLIB, AMLL, NetEase, QQ) — untuk tiap variasi dari
  `parse_query` — kumpulkan `Vec<SearchHit>` (source + score via `lyrics::score`).
- Dedup hasil (judul+artis sama) jaga urutan skor menurun.
- Kirim `Vec<SearchHit>` lewat `search_tx` (signature channel ikut berubah; lihat
  Task 6 — koordinasikan tipe channel, kerjakan Task 6 sesudah ini).
- `search_row` tampilkan label sumber + skor; `apply_search_pick` baca `.rec`.

## Verifikasi

- Unit test `parse_query` + fixture `search_qq` + `search_netease`.
- Manual: cari lagu → hasil dari beberapa sumber tampil berlabel + skor menurun.
- `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko / yang belum dicek

- Endpoint QQ Music tidak stabil & perlu `Referer`; kalau berubah, hanya `search_qq`
  yang perlu disentuh. Belum diverifikasi endpoint aktual saat menulis plan ini.
- Mengubah tipe `results` jadi `Vec<SearchHit>` menyentuh `apply_search_pick` dan
  `search_row` — pastikan semua pemakai `.results` ikut diubah (grep `.results`).
- Kalau QQ butuh dua hop, auto-fetch (`qq_get`) lebih ribet; boleh di-skip dan hanya
  sediakan pencarian manual.
