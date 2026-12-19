# Versi aplikasi & pembaruan otomatis — desain

Status: menunggu persetujuan.

## Tujuan

- Pengguna bisa melihat versi aplikasi yang sedang dipakai.
- Pengguna bisa memasang versi baru dari dalam aplikasi, tanpa mengunduh ulang
  dari halaman GitHub.

## Non-tujuan

- Tidak ada installer, delta update, atau code signing.
- Tidak ada pemasangan update tanpa klik pengguna.

## Kondisi sekarang

- Aplikasi portable satu exe (eframe/egui), tanpa installer.
- `Cargo.toml` masih `0.1.0`, release terakhir `v1.1.1`.
- `ureq` + rustls sudah dipakai untuk LRCLIB/AMLL, jadi panggilan HTTPS tidak
  butuh dependency baru.
- Menu adalah viewport egui sendiri dengan tinggi mengikuti isi; toast sudah ada.
- GitHub release menyediakan asset `FloatingLyrics-vX.Y.Z-windows-x64.exe`
  beserta digest sha256.

## Pendekatan

1. **Cek manual**: hanya baris "Cek pembaruan" di menu. Kode paling sedikit,
   tetapi pengguna harus ingat membuka menu.
2. **Cek senyap saat start + tombol** (dipilih): satu kali cek di background,
   notifikasi halus bila ada versi baru, pemasangan hanya saat diklik.
3. **Auto total**: unduh di background dan pasang saat aplikasi ditutup. Paling
   mulus, tetapi pengguna kehilangan kendali dan jalur gagalnya lebih banyak.

Dipakai opsi 2: memenuhi permintaan "tombol update di aplikasi" tanpa
memasang apa pun tanpa izin.

## Yang dibangun

- `src/update.rs` baru:
  - `check()` — GET `github.com/awalhadi006/floating-lyrics/releases/latest`,
    baca URL akhir redirect (`/releases/tag/vX.Y.Z`), lalu susun URL asset
    `FloatingLyrics-vX.Y.Z-windows-x64.exe` sesuai aturan rilis. Sengaja bukan
    api.github.com karena rate limit API per IP.
  - `newer(tag)` — bandingkan angka versi dengan `CARGO_PKG_VERSION`.
  - `download(url)` — simpan ke `%LOCALAPPDATA%\floating-lyrics\update\`,
    tolak file yang jauh lebih kecil dari ukuran asset.
  - `apply(path)` — rename exe lama ke `*.old.exe`, salin exe baru ke lokasi
    lama, jalankan exe baru, lalu proses lama keluar. Bila penyalinan gagal,
    exe lama dikembalikan.
  - `cleanup_old()` — hapus sisa `*.old.exe` saat start (best effort).
- Versi tampil di kaki menu: `Floating Lyrics v1.2.0`, teks redup, bukan tombol.
- Cek berjalan sekali per peluncuran di thread background, hasil dikirim lewat
  channel seperti pencarian lirik. Tanpa opsi config untuk mematikannya.
- Ada versi baru: toast sekali, titik kecil di tombol `⋮`, dan baris menu
  berubah jadi `Perbarui ke vX.Y.Z`.
- Klik baris itu: unduh (baris jadi `Mengunduh…`), lalu pasang dan restart.
- Belum ada info / gagal cek: baris menu `Cek pembaruan` untuk mencoba lagi.
- Gagal memasang (folder read-only, dsb.): toast galat, aplikasi tetap jalan,
  baris bisa diklik lagi.

## Keputusan

- `Cargo.toml` dinaikkan ke `1.2.0` karena ini fitur baru (aturan minor di
  `AGENTS.md`), bukan `1.1.1` seperti draft awal. Setiap rilis berikutnya wajib
  menaikkan versi ini sebelum build.
- Verifikasi sha256 tidak dipakai: asset diunduh lewat HTTPS dari host yang sama
  dengan API. Risiko: server GitHub disusupi tetap lolos. Bisa ditambahkan nanti.
- Tidak ada pengecekan tanda tangan; exe tetap unsigned seperti sekarang.
- Update mempertahankan `config.json`; posisi dan setelan tidak berubah.

## Risiko

- Exe di folder tanpa izin tulis (mis. `Program Files`) gagal dipasang; pesan
  galat menyuruh pengguna memindahkan exe atau mengunduh manual.
- Verifikasi ukuran memakai `Content-Length` respons unduhan dan cek header
  `MZ`; rate limit API GitHub tidak berlaku karena tidak memakai API.
- Proses baru dijalankan dari proses lama, jadi tidak kena MOTW/SmartScreen.
