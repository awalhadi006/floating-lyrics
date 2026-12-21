# Task: adopsi fitur ekstensi browser ke Floating Lyrics

Sumber analisis: `C:\Users\PONDOK\Downloads\Ektensii\Ektensii`
(README, `docs/matching.md`, `docs/roadmap.md`, CHANGELOG, `content.js`, `lib/`).
Status: backlog — belum ada yang dikerjakan.

## Sudah ada di desktop (jangan diadopsi ulang)

Overlay always-on-top, karaoke per kata, romanisasi offline Jepang/Korea/Tionghoa,
kontrol SMTC, offset per lagu, cari LRCLIB + AMLL, Tap Sinkron, cache, font/warna/
opasitas, klik tembus, update otomatis.

## Tidak diadopsi

- Document PiP, fallback popup, pin ulang `Alt+Shift+L`, panel "In this video" —
  khusus browser.
- Segmen multi-lagu otomatis dari Chapters — butuh companion extension; lihat Task 7.
- Kuroshiro 17 MB dan Google Translate — desktop sudah offline untuk ketiga aksara.
- Klik baris untuk seek — SMTC tidak punya API seek.
- Tema terang.

---

## Task 1 — Editor lirik manual + lirik manual aman (prioritas tertinggi)

Masalah: desktop belum bisa mengedit lirik tersinkron hasil ambil (hanya Tap
Sinkron untuk teks biasa atau buka file `.lrc`). "Bersihkan cache lirik" juga
menghapus lirik manual karena tersimpan di file cache yang sama, tanpa konfirmasi.

1. Pisahkan penyimpanan lirik manual (mis. `%LOCALAPPDATA%\floating-lyrics\manual\`)
   dari cache otomatis. Lookup cek manual dulu, lalu cache, lalu jaringan.
2. `clear_cache` hanya menghapus cache otomatis; lirik manual dan `track_offsets`
   tetap. Tambah konfirmasi dua ketuk di menu.
3. Jendela editor (viewport egui): muat lirik aktif atau kosong, tempel LRC/teks,
   simpan sebagai lirik manual. Validasi LRC lewat `parse_checked`; teks biasa
   ditawarkan ke Tap Sinkron.
4. `Ctrl+Enter` simpan; draft otomatis per lagu (debounce ±800 ms, TTL 7 hari,
   dibersihkan saat simpan/batal); peringatan kalau ditutup dengan perubahan
   belum disimpan (tekan Esc/✕ dua kali).
5. Tombol "Hapus manual" mengembalikan hasil otomatis.
6. Test: manual menang atas cache otomatis; clear cache tidak menghapus manual;
   roundtrip draft; `lrc_from_stamps` tetap lolos.

Estimasi: 1–2 jam.

## Task 2 — Pencocokan lirik lebih akurat

Masalah: ranking desktop hanya hitung kata + durasi terdekat; `lrclib_search`
memilih durasi terdekat tanpa cek judul/artis; belum ada ambang minimum.

1. Port `parseOstTitle`: `Digimon OST - Butterfly`, `Butterfly - Digimon OST`,
   `Butterfly (Digimon OST)` → judul + seri. Penanda OST/Soundtrack/Theme Song.
2. Port `parseChannelArtist`: channel generik (`Animania Soundtrack`, `Anime OST`,
   `Various Artists`) bukan artis; channel resmi (`FLOW Official YouTube Channel`,
   `FLOW - Topic`, `ArianaGrandeVEVO`) → nama artis.
3. Skor berbobot: judul 50% / artis 25% / durasi 25% (artis kosong + seri:
   seri 25%; artis & seri kosong: judul 75% / durasi 25%); bonus synced +0.03;
   durasi ≤ 2 dtk penuh, ≥ 15 dtk nol; seri cocok ke judul/album/artis.
4. Ambang minimum 0,5 untuk pencarian otomatis; di bawah itu = tidak ditemukan.
5. Pakai skor yang sama di provider cadangan dan pencarian manual.
6. Test kasus nyata: `Digimon OST - Butterfly` dan `FLOW - GO!!! Special Anime Movie`.

Estimasi: 1–2 jam + test.

## Task 3 — Tap Sinkron sadar-offset + kalibrasi klik kanan

Masalah: `sync_window` menstempel `self.clock.now()` (posisi mentah) padahal
tampilan memakai `position()` = posisi + `offset_ms`; offset ≠ 0 menggeser hasil.
Baris tanpa stempel sudah dilewati (`lrc_from_stamps`), pertahankan.

1. Stempel memakai `self.position()` (atau kurangi offset saat menyimpan).
2. Klik kanan baris lirik di overlay = set `offset_ms` agar baris itu mulai
   sekarang; simpan ke `track_offsets`, tampilkan toast.
3. Test: stempel dengan offset 500 ms menghasilkan timestamp yang sama dengan
   offset 0 pada posisi yang sama.

Estimasi: 30–45 menit.

## Task 4 — Ekspor/impor backup JSON + prune cache

1. Ekspor JSON: cache lirik, lirik manual, `track_offsets`, dan config.
2. Impor: validasi bentuk, gabung/ timpa dengan konfirmasi, jangan rusak config
   kalau file tidak valid.
3. Prune cache otomatis > 30 hari saat startup; lirik manual tidak ikut terhapus.
4. Test roundtrip ekspor/impor dan prune.

Estimasi: 45–60 menit.

## Task 5 — QQ Music + pencarian manual multi-sumber

1. Adapter QQ Music (butuh header `Referer`; `ureq` bisa set header).
2. Jendela Cari Lagu ikut mencari NetEase (dan QQ) selain LRCLIB + AMLL;
   tampilkan label sumber dan skor.
3. Parse query manual `Judul - Artis` (bukan `Artis - Judul`), cari beberapa
   variasi kueri.
4. Test parser kueri + pemetaan respons.

Estimasi: ±1 jam.

## Task 6 — Progress + tombol stop pencarian

1. Status pencarian menampilkan sumber yang sedang dicari, persentase/langkah,
   dan waktu berjalan.
2. Tombol stop membatalkan pencarian berjalan; hasil terlambat diabaikan
   (sudah ada `lookup_gen` / `search_gen`, tambah flag batal di thread).
3. Test: stop membuat hasil lama tidak menimpa lagu aktif.

Estimasi: 45–60 menit.

## Task 7 — Multi-lagu untuk video kompilasi (pengembangan, opsional)

Fitur besar; desktop tidak punya akses halaman YouTube. Opsi:
- versi manual: tandai lagu baru pada posisi saat ini, daftar lagu per video
  (kunci: judul+channel+durasi), offset & lirik per segmen, prefetch segmen
  berikutnya, mode video panjang;
- versi otomatis: companion extension membaca Chapters/Timeline lalu mengirim
  metadata ke aplikasi desktop.

Estimasi: 2–4 jam untuk versi manual; lebih lama untuk companion extension.
