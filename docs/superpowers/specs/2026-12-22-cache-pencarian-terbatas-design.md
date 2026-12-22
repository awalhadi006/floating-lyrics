# Desain: batasi cache hasil pencarian lirik (2026-12-22)

Status: draft, menunggu persetujuan.

## Maksud

Hasil pencarian di jendela Cari Lagu disimpan di memori (`SearchWin.results`) tanpa
batas. Saat pencarian multi-sumber (Task 5) aktif, satu pencarian bisa mengembalikan
ratusan hasil dari LRCLIB, AMLL, NetEase, QQ. Hasil tetap di memori meski jendela
cari ditutup. Batasi jumlah hasil dan buang saat jendela ditutup untuk hemat RAM.

## Kondisi sekarang

- `SearchWin.results: Vec<Record>` (main.rs:1163) — tidak ada batas jumlah.
- `start_search` (main.rs:1706) mengganti `results` dengan hasil baru setiap kali,
  tapi hasil lama tidak dibersihkan secara proaktif.
- Jendela cari ditutup (`search_win.open = false`) tapi `results` tetap di memori.

## Perilaku

- Batas maksimal hasil per pencarian: 50 item (dibatasi setelah digabung dari semua
  sumber, sebelum diurutkan skor).
- Saat jendela cari ditutup (`search_win.open = false`), `results` dikosongkan.
- Jika hasil lebih dari batas, sisa dibuang (tidak disimpan ke disk).

## File disentuh

- `src/main.rs`: `start_search` (batasi 50), penutupan jendela cari (kosongkan
  `results`).
- `src/lyrics.rs`: tidak berubah.

## Non-goal

- Tidak menyimpan hasil pencarian ke disk.
- Tidak membatasi jumlah pencarian yang bisa dilakukan pengguna.

## Verifikasi

- Manual: cari lagu → hasil ditampilkan (maksimal 50). Tutup jendela cari → buka
  lagi, hasil awal kosong (tidak sisa dari pencarian sebelumnya).
- `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko

- Batas 50 adalah angka awal; kalau terasa terlalu sedikit, dapat dinaikkan nanti.
- Tidak ada test otomatis untuk batas hasil (murni UI manual).
