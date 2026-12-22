# Desain: progress + tombol stop pencarian (2026-12-21)

Status: draft, menunggu persetujuan.

## Maksud

Pencarian manual berjalan di thread background tanpa umpan balik. Tujuan:
tampilkan progres (sumber yang sedang dicari, langkah, waktu) dan izinkan
membatalkan.

## Kondisi sekarang

- Jendela Cari Lagu memanggil `search_records` + `search_amll` dan menunggu
  hasil via `search_rx`; hasil basi dibuang dengan `search_gen` (main.rs:1115).
- Tidak ada laporan progres per sumber dan tidak ada tombol batal.

## Perubahan

### 1. Status progres

Jendela Cari Lagu menampilkan: sumber yang sedang dicari (`LRCLIB → AMLL → …`),
langkah `i/n`, dan waktu berjalan. State dikirim dari thread pencarian lewat
channel yang sudah ada (`search_rx`), ditambah pesan progress per sumber.

### 2. Tombol stop

Tombol "Stop" membatalkan pencarian berjalan. Implementasi: `Arc<AtomicBool>`
cancelled yang dibaca thread di antara sumber; hasil yang datang setelah batal
diabaikan (sudah ada `search_gen`, tambah cek flag).

## File disentuh

- `src/main.rs`: UI progress + tombol stop, flag batal.
- `src/lyrics.rs`: `search_records`/`search_amll`/`search_netease`/`search_qq`
  menerima flag batal dan melapor progres.

## Non-goal

- Tidak membatalkan auto-fetch (jalur cepat, < 1 dtk).
- Tidak menambah dependency.

## Verifikasi

- Manual: cari lagu, lihat progres berganti sumber; tekan Stop, hasil lama
  tidak menimpa lagu aktif.
- `cargo test`, `cargo build --release`.
