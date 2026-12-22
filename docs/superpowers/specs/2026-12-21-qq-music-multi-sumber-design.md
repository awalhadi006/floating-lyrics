# Desain: QQ Music + pencarian manual multi-sumber (2026-12-21)

Status: draft, menunggu persetujuan.

## Maksud

Jendela Cari Lagu hanya mencari LRCLIB dan AMLL; NetEase sudah ada sebagai
provider auto-fetch tapi tidak dipakai di pencarian manual. Tujuan: tambah sumber
QQ Music, sertakan NetEase di pencarian manual, dan pahami kueri manual
`Judul - Artis`.

## Kondisi sekarang

- Auto-fetch: `PROVIDERS` = Boidu, AMLL, LRCLIB(get), LRCLIB(search), Netease
  (lyrics.rs:662). NetEase sudah punya `netease_id`/`netease_lrc` (lyrics.rs:890).
- Pencarian manual: hanya `search_records` (LRCLIB, lyrics.rs:1028) dan
  `search_amll` (lyrics.rs:1040). Tidak ada `search_netease`/`search_qq`.

## Perubahan

### 1. Adapter QQ Music

`search_qq(query) -> Option<Vec<Record>>` memakai endpoint QQ Music dan header
`Referer` (wajib; `ureq` bisa set header). Petakan respons ke `Record`
(syncedLyrics / plainLyrics). Tambah `qq_get` ke `PROVIDERS` untuk auto-fetch.

### 2. NetEase di pencarian manual

`search_netease(query) -> Option<Vec<Record>>`: pakai endpoint search NetEase yang
sudah dipakai `netease_id`, kembalikan daftar `Record`. Reuse `NeteaseSearch` /
`NeteaseSong` yang sudah ada, tidak duplikasi parser.

### 3. Jendela Cari Lagu multi-sumber

Pencarian manual menjalankan LRCLIB + AMLL + NetEase + QQ bersamaan; hasil
digabung, diberi label sumber + skor (dari Task 2), urut skor menurun.

### 4. Parse kueri manual

Input kueri bisa `Judul - Artis` (kebalikan dari konvensi `Artis - Judul`).
Pecah kueri menjadi beberapa variasi (`{judul} {artis}`, `{judul}`, `{artis}`)
lalu cari tiap variasi; hasil digabung tanpa duplikat.

## File disentuh

- `src/lyrics.rs`: `search_qq`, `qq_get`, `search_netease`, helper parse kueri.
- `src/main.rs`: jendela Cari Lagu memanggil semua sumber, label sumber + skor.

## Non-goal

- Tidak menambah provider kata-per-kata baru selain QQ (Boidu/AMLL tetap).
- Tidak mengubah format cache.

## Verifikasi

- Unit test parse kueri (`Judul - Artis` → variasi).
- Unit test pemetaan respons QQ dan NetEase (fixture JSON statis).
- `cargo test`, `cargo build --release`.
