# Desain: kalibrasi offset klik kanan baris lirik (2026-12-21)

Status: draft, menunggu persetujuan.

## Maksud

Memberi cara cepat mengkalibrasi offset langsung dari overlay: klik kanan sebuah
baris lirik membuat baris itu mulai sekarang. Sekarang pengguna harus membuka
menu dan menggeser offset ±0,1 dtk berulang.

## Kondisi sekarang

- Stempel Tap Sinkron sudah sadar offset: `sync_window` menstempel dengan
  `self.position()` (main.rs:1893) yang sudah menambahkan `offset_ms`
  (`position()` = `clock.now() + offset_ms`, main.rs:1489). Bagian ini selesai.
- Offset per lagu tersimpan di `cfg.track_offsets` (kunci judul+artis, main.rs:1495).
- Klik kanan di area lirik membuka menu konteks (`context_menu`); belum ada
  kalibrasi per baris.

## Perubahan

### Kalibrasi klik kanan baris

Klik kanan pada sebuah baris lirik di area lirik (bukan chrome/toolbar) = atur
`offset_ms` supaya baris itu mulai sekarang, simpan ke `track_offsets`, tampilkan
toast.

- `offset_ms` baru = `now_ms - line.at_ms`, di-clamp ke ±30 detik (sama dengan
  `bump_offset`).
- Hit-testing: klik kanan tepat pada baris yang dirender → kalibrasi, jangan buka
  menu; klik kanan area kosong → menu konteks seperti sekarang.
- Perlu tahu `line.at_ms` untuk baris yang diklik. `lyrics_ui` harus melaporkan
  indeks/`at_ms` baris yang dirender dan area kliknya, supaya handler bisa
  membedakan "klik baris" vs "klik kosong".

## File disentuh

- `src/main.rs`: hit-testing baris di `lyrics_ui`, handler klik kanan, toast.
- `config.rs` tidak berubah (`track_offsets` sudah ada).

## Non-goal

- Tidak menambah auto-kalibrasi audio — tetap manual.
- Tidak mengubah format LRC atau cache.

## Verifikasi

- Manual: aktifkan offset, klik kanan baris → offset berubah sesuai baris dan
  toast muncul; klik kanan area kosong → menu tetap muncul.
- `cargo test`, `cargo build --release`.
