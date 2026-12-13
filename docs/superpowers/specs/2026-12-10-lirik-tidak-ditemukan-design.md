# Desain: kondisi lirik tidak ditemukan (2026-12-10)

## Maksud

Saat lirik lagu tidak bisa diambil, overlay menampilkan panel "Lirik tidak
ditemukan" sesuai mockup `design/Kondisi lirik tidak ditemukan-html`, bukan
lagi satu baris `♪ judul — artis` saja. Pengguna bisa langsung mencari manual
atau memuat file `.lrc` sendiri.

## Keputusan yang sudah diambil

- Ukuran window tetap milik pengguna (725x360 pt, bisa di-resize). Window tidak
  diubah ukurannya oleh keadaan ini; panel menyesuaikan ruang yang ada.
- Panel hanya tampil saat chrome (hover) terlihat, karena tombolnya harus bisa
  diklik dan window idle tetap transparan serta tembus klik. Saat idle, tetap
  satu baris `♪ judul — artis` seperti sekarang (crossfade 0,12 dtk).
- Header dan footer yang ada dipertahankan (termasuk transport, pin, cari,
  menu, minimize, tombol offset). Mockup hanya menggambar sebagian header.
- Tidak ada dependency baru: dialog file memakai `GetOpenFileNameW` dari crate
  `windows` yang sudah dipakai (tambah fitur `Win32_UI_Controls_Dialogs`).
- Copy dari mockup, termasuk em dash pada "Dicari sebagai". Placeholder `♪`
  yang sekarang juga memakai em dash, jadi konsisten.

## State lirik

`lyrics::Lookup` menggantikan `Option<Lyrics>`:

- `Loading`: sedang menghubungi LRCLIB.
- `Found(Lyrics)`: lirik tampil normal (tidak berubah).
- `Missing`: LRCLIB menjawab, tidak ada lirik tersinkron.
- `Failed`: permintaan gagal (offline/timeout/HTTP bukan 200).

Isi panel:

| State | Judul | Deskripsi | Tombol |
|---|---|---|---|
| Loading | Mencari lirik… | Menghubungi LRCLIB untuk lagu ini. | tidak ada |
| Missing | Lirik tidak ditemukan | Lagu ini belum ada di LRCLIB. Coba cari dengan judul lain, atau buka file .lrc sendiri. | Cari manual (mint), Buka file .lrc… |
| Failed | Tidak bisa menghubungi LRCLIB | Periksa koneksi lalu coba lagi. | Coba lagi (mint), Cari manual |

Baris "Dicari sebagai: {judul} . {artis}" memakai `TrackKey` yang benar-benar
dicari (judul sudah dibersihkan). Disembunyikan kalau tidak ada lagu.

Footer: status kanan menjadi `Tersinkron` / `Mencari lirik…` / `Tanpa lirik`
(menggantikan `Belum ada lirik`).

## Tata letak panel (nilai mockup, diskalakan)

Area = window dikurangi header 56 dan footer 62. Konten rata tengah vertikal.

- Lengkap (area >= 290 pt): ikon 56, jarak 10, padding vertikal 24, judul 20
  semi, deskripsi 13,5 (maks 360), caption 12, tombol 40 radius 10 jarak 8,
  margin atas tombol 10. Ini persis mockup.
- Ringkas (220..290 pt): ikon 44, jarak 8, padding vertikal 8, ukuran teks
  tetap, deskripsi maks 420.
- Sempit (< 220 pt): deskripsi disembunyikan, ikon 40, jarak 6.

Warna: panel `#181a21`, garis `#2a2d38`, ikon lingkaran `#232733` + glyph
`#c3c7d2`, judul `#e8eaf0`, deskripsi `#c3c7d2`, caption `#8a90a0`, tombol
mint `#8cf0cf` / teks `#0d0f14`, tombol sekunder `#232733` / teks `#e8eaf0`.
Radius panel window tetap 14 (milik app), bukan 16 dari kartu mockup.

## Aksi

- Cari manual: buka jendela Cari Lagu yang sudah ada, query terisi lagu aktif.
- Buka file .lrc…: dialog Windows (owner hwnd overlay, filter `*.lrc`), baca
  UTF-8 lossy, `parse_lrc`; kalau ada baris bertimestamp, simpan ke cache lagu
  aktif lalu tampilkan. Kalau file kosong/tanpa timestamp, tampilkan pesan
  merah kecil di bawah tombol selama 4 detik.
- Coba lagi: ulangi fetch untuk lagu yang sama tanpa menghapus cache.
- Semua tombol hanya aktif saat chrome terlihat (sama dengan tombol header).

## File yang disentuh

- `src/lyrics.rs`: `Lookup`, `fetch_lyrics` mengembalikan `Lookup`.
- `src/main.rs`: tipe state baru, panel `notfound_ui`, ikon `SearchOff`,
  dialog file, retry, teks footer, crossfade idle/panel.
- `src/hit.rs`: getter `hwnd()` untuk owner dialog.
- `Cargo.toml`: fitur `Win32_UI_Controls_Dialogs`.
- `README.md`, progress ledger.

## Non-goal

- Tidak mengubah ukuran window, header, transport, atau footer layout.
- Tidak memuat lirik teks biasa (tanpa timestamp) ke overlay.
- Tidak menyentuh tray, hotkey, installer.

## Verifikasi

- `cargo test`, `cargo build --release`.
- Saklar dev `FL_FORCE_LOOKUP=missing|failed|loading` (dibaca sekali saat
  start, tanpa efek kalau kosong) untuk memaksa state tanpa perlu lagu langka.
- Probe piksel: hover window, cek panel, ikon, tombol mint, caption; klik
  "Cari manual" membuka jendela cari; klik "Buka file .lrc…" membuka dialog;
  Esc menutup dialog. Cek ukuran window tidak berubah dan mode idle tetap
  tembus klik.
