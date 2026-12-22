# Task: adopsi fitur ekstensi browser ke Floating Lyrics

Sumber analisis: `C:\Users\PONDOK\Downloads\Ektensii\Ektensii`
(README, `docs/matching.md`, `docs/roadmap.md`, CHANGELOG, `content.js`, `lib/`).
Status: Task 1 selesai (diverifikasi di kode, 2026-12-21). Task 2 selesai (2026-12-22, branch `feat/pencocokan-lirik-berbobot`, menunggu push). Task 6 selesai (2026-12-22, branch `feat/progress-stop-pencarian`). Task 3–5 backlog; Task 7 ditunda; Task 8 spec dibuat; Task 9 spec dibuat; Task 10 audit selesai (tidak ada perubahan).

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

## Task 1 — Editor lirik manual + lirik manual aman ✅ selesai (2026-12-21)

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

## Task 2 — Pencocokan lirik lebih akurat ✅ selesai (2026-12-22)

Plan: `docs/superpowers/plans/2026-12-22-task2-pencocokan-lirik.md`,
spec: `docs/superpowers/specs/2026-12-21-pencocokan-lirik-design.md`.

Masalah: ranking desktop hanya hitung kata + durasi terdekat; `lrclib_search`
memilih durasi terdekat tanpa cek judul/artis; belum ada ambang minimum.

1. Port `parseOstTitle`: `Digimon OST - Butterfly`, `Butterfly - Digimon OST`,
   `Butterfly (Digimon OST)` → judul + seri. Penanda OST/Soundtrack/Theme Song.
   Dipanggil di `parse_track_full` sebelum `clean_title` (seri ikut ke
   `TrackKey.series`) karena `clean_title` sudah memecah pola tersebut.
2. Port `parseChannelArtist`: channel generik (`Animania Soundtrack`, `Anime OST`,
   `Various Artists`) bukan artis; channel resmi (`FLOW Official YouTube Channel`,
   `FLOW - Topic`, `ArianaGrandeVEVO`) → nama artis.
3. Skor berbobot: judul 50% / artis 25% / durasi 25% (artis kosong + seri:
   seri 25%; artis & seri kosong: judul 75% / durasi 25%); bonus synced +0.03;
   durasi ≤ 2 dtk penuh, ≥ 15 dtk nol; seri cocok ke judul/album/artis.
4. Ambang minimum 0,5 untuk pencarian otomatis + syarat judul cocok minimal satu
   kata; di bawah itu = tidak ditemukan.
5. Pakai skor yang sama di pencarian manual dan `lrclib_search`. Provider yang
   mencari berdasarkan nama (Boidu/AMLL/LRCMux/dll) tidak diskor karena hanya
   mengembalikan lrc, bukan daftar record.
6. Test kasus nyata: `Digimon OST - Butterfly` (end-to-end lewat `parse_track_full`)
   dan `FLOW - GO!!! Special Anime Movie`.

Estimasi: 1–2 jam + test.

## Task 3 — Tap Sinkron sadar-offset + kalibrasi klik kanan

> Catatan (2026-12-21): item 1 sudah ada di kode — stempel memakai
> `self.position()` (main.rs:1893). Tinggal item 2 (kalibrasi klik kanan).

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

## Task 6 — Progress + tombol stop pencarian ✅ selesai (2026-12-22)

Plan: `docs/superpowers/plans/2026-12-22-task6-progress-stop.md`,
spec: `docs/superpowers/specs/2026-12-21-progress-stop-pencarian-design.md`.
Branch: `feat/progress-stop-pencarian`.

1. Status pencarian menampilkan sumber yang sedang dicari, persentase/langkah,
   dan waktu berjalan.
2. Tombol stop membatalkan pencarian berjalan; hasil terlambat diabaikan
   (sudah ada `lookup_gen` / `search_gen`, tambah flag batal di thread).
3. Test: stop membuat hasil lama tidak menimpa lagu aktif.

Estimasi: 45–60 menit.

## Task 7 — Multi-lagu untuk video kompilasi (ditunda — opsional)

Fitur besar; desktop tidak punya akses halaman YouTube. Opsi:
- versi manual: tandai lagu baru pada posisi saat ini, daftar lagu per video
  (kunci: judul+channel+durasi), offset & lirik per segmen, prefetch segmen
  berikutnya, mode video panjang;
- versi otomatis: companion extension membaca Chapters/Timeline lalu mengirim
  metadata ke aplikasi desktop.

Estimasi: 2–4 jam untuk versi manual; lebih lama untuk companion extension.

## Task 8 — Pulihkan overlay yang disembunyikan ("Sembunyikan sampai ganti lagu")

Masalah: "Sembunyikan sampai ganti lagu" (main.rs ~4778) mengeset `self.hidden = true`;
seluruh UI tidak digambar dan window jadi full-passthrough. Satu-satunya pemulih
adalah tombol `H` (main.rs ~4910), tapi itu butuh fokus window — dan window
tersembunyi tidak bisa diklik/difokus. Kalau lagu tak kunjung ganti, tidak ada
cara memunculkan kembali selain restart.

Mekanisme (pilih satu, lihat spec terpisah):
- Tray icon (Shell_NotifyIcon; fitur Win32_UI_Shell sudah ada).
- Global hotkey (RegisterHotKey; fitur Win32_UI_Input_KeyboardAndMouse sudah ada).
- Relaunch-to-restore (mutex single-instance: exe kedua menyuruh instance pertama tampil).

Tambahan: klik ikon taskbar harus me-minimize overlay (sekarang tidak terjadi —
`enforce_borderless` membuang `WS_MINIMIZEBOX`). Lihat spec.

Status: spec dibuat 2026-12-22 (tray icon + taskbar minimize) — menunggu persetujuan. Estimasi: 30–60 menit.

## Task 9 — Game mode: sembunyikan otomatis saat layar penuh

Masalah: saat bermain game/fullscreen, overlay tetap terlihat di atas game dan
mengganggu. Tidak ada cara otomatis menyembunyikan overlay saat game di foreground.

1. Config baru `game_mode: bool` (default `false`).
2. `hit::foreground_is_fullscreen()`: cek window foreground lain layar penuh via
   `GetForegroundWindow` + `GetMonitorInfoW` (coverage ≥90% monitor).
3. Di `App::ui()`, polling tiap ~1 detik saat `game_mode` aktif; simpan hasil ke
   `game_detected`.
4. Render gate: `if !self.hidden && !game_hiding` (ganti `if !self.hidden` di
   main.rs:5095); passthrough otomatis lewat `show_chrome`.
5. Sembunyikan manual (`H` / menu) tetap prioritas; game mode tidak override.

Estimasi: 30–45 menit.

## Task 10 — Optimasi fitur crate `windows` (audit selesai)

Audit semua 10 modul crate `windows` di `Cargo.toml`: semuanya terpakai (hit.rs,
media.rs, main.rs, tray.rs). Tidak ada modul yang bisa dimatikan saat ini.
`Cargo.toml` tidak berubah. Jika Task 8 tidak dilanjutkan, matikan
`Win32_UI_Shell`. Jika dialog file dihapus, matikan `Win32_UI_Controls_Dialogs`.

UPX tidak dipakai (risiko false positive SmartScreen/antivirus).
`opt-level = "s"` pertimbangkan nanti (kode sedikit lebih lambat, binary lebih
kecil).

## Task 11 — Batasi cache hasil pencarian lirik (sebelum refactoring)

Hasil pencarian di jendela Cari Lagu (`SearchWin.results`) dibatasi maksimal 50
item dan dibuang saat jendela ditutup, untuk hemat RAM.

1. Di `start_search` (main.rs:1706), setelah `rank_records` dan sebelum kirim
   hasil, tambah `list.truncate(50)`.
2. Di setiap jalur penutupan jendela cari (`search_win.open = false`),
   tambah `self.search_win.results.clear()`.

Estimasi: 30–45 menit.
