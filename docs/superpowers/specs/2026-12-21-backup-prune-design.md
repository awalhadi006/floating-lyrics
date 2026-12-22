# Desain: ekspor/impor backup + prune cache (2026-12-21)

Status: draft, menunggu persetujuan.

## Maksud

Beri pengguna cara memindahkan/mengamankan datanya dan mencegah cache lirik
membengkak tanpa batas.

## Kondisi sekarang

- Cache lirik otomatis di `%LOCALAPPDATA%\floating-lyrics\cache\*.lrc`; lirik
  manual di `manual\*.lrc`; offset per lagu di `config.json` (`track_offsets`).
- `clear_cache` (lyrics.rs:1150) menghapus cache otomatis saja; lirik manual
  tidak tersentuh.
- Dialog `GetOpenFileNameW` sudah dipakai (buka file .lrc). `GetSaveFileNameW`
  belum; fitur `Win32_UI_Controls_Dialogs` sudah aktif.

## Perubahan

### 1. Ekspor JSON

Menu "Ekspor backup…" (dialog `GetSaveFileNameW`) menulis satu berkas JSON:

```json
{
  "version": 1,
  "config": { "...": "..." },
  "offsets": { "judul|artis": 500 },
  "cache": [ { "key": "...", "lrc": "..." } ],
  "manual": [ { "key": "...", "lrc": "..." } ]
}
```

Nama default `floating-lyrics-backup-YYYYMMDD.json`. Isi dibaca dari folder cache
dan manual yang ada.

### 2. Impor JSON

Menu "Impor backup…" (dialog `GetOpenFileNameW`). Validasi bentuk sebelum
menyentuh apa pun:

- JSON tidak valid / versi tidak dikenal → tolak, tampilkan pesan, config tidak
  berubah.
- Tanya gabung vs timpa (konfirmasi dua ketuk, pola `clear_armed` yang sudah ada).
- Lirik manual ditimpa oleh isi backup untuk lagu yang sama; cache otomatis
  digabung.

### 3. Prune cache otomatis

Saat startup, hapus file cache otomatis yang `mtime` > 30 hari. Lirik manual dan
`track_offsets` tidak tersentuh. Jalankan best-effort di thread background, bukan
di jalur UI.

## File disentuh

- `src/lyrics.rs`: `prune_cache()`, helper baca/tulis semua cache untuk ekspor.
- `src/main.rs`: menu + dialog + konfirmasi + toast.
- `src/config.rs`: serialize/deserialize untuk ekspor/impor.

## Non-goal

- Tidak ada format cloud/sinkronisasi antar mesin.
- Tidak mengubah lokasi berkas yang ada.
- Tidak menyentuh lirik manual saat prune.

## Verifikasi

- Unit test roundtrip: ekspor → impor → data identik.
- Unit test prune: file lama dihapus, file baru dan manual tetap.
- Unit test impor file tidak valid: config tidak rusak.
- `cargo test`, `cargo build --release`.
