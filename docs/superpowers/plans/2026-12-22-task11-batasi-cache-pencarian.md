# Plan: batasi cache hasil pencarian lirik (Task 11)

Spec: `docs/superpowers/specs/2026-12-22-cache-pencarian-terbatas-design.md`
Scope: hanya `src/main.rs`.

## Tujuan

Hasil pencarian di jendela Cari Lagu dibatasi maksimal 50 item dan dibuang saat
jendela ditutup, untuk hemat RAM.

## Task 1 — Batas 50 hasil di `start_search`

Di `start_search` (main.rs:1706), setelah hasil digabung dari semua sumber dan
sebelum diurutkan skor, batasi ke 50 item:

```rust
list.truncate(50);
```

Tempatkan setelah `rank_records` dipanggil (main.rs:1729) dan sebelum
`tx.send((seq, ...))` (main.rs:1730).

## Task 2 — Kosongkan `results` saat jendela cari ditutup

Cari titik di mana `search_win.open` di-set `false` (main.rs:1755, 1795, 1839,
2934 — setelah search row dipilih atau jendela ditutup). Tambahkan:

```rust
self.search_win.results.clear();
```

Di setiap jalur penutupan jendela cari.

## Verifikasi

- Manual: cari lagu → hasil tampil (maksimal 50). Tutup jendela cari → buka lagi,
  daftar hasil kosong.
- `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Estimasi

30–45 menit.
