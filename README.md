<div align="center">

# 🎵 Floating Lyrics

**Lirik tersinkron yang melayang di atas semua jendela — untuk lagu YouTube yang diputar di browser Chromium.**

Membaca metadata dari **SMTC Windows**, mengambil lirik dari berbagai sumber daring, lalu menampilkannya sebagai overlay transparan *always-on-top*.

<a href="https://github.com/awalhadi006/floating-lyrics/releases/latest">
  <img src="https://img.shields.io/github/v/release/awalhadi006/floating-lyrics?style=for-the-badge&label=unduh%20exe&color=1f6feb" alt="Unduh">
</a>

Windows 10/11 64-bit · portable · tanpa install · tanpa compile

![Tampilan aplikasi](docs/app-window.png)

</div>

---

## ⬇️ Unduh

Ambil `floating-lyrics.exe` dari [**Releases**](https://github.com/awalhadi006/floating-lyrics/releases/latest), jalankan, selesai. Tidak perlu Rust atau compiler.

> File belum ditandatangani. Kalau SmartScreen muncul: **More info → Run anyway**.

## ✨ Fitur

- **Overlay transparan & always-on-top** — lirik melayang di atas aplikasi apa pun, bisa digeser dan di-resize dari mana saja.
- **Sinkron otomatis** — membaca posisi & status putar dari Windows SMTC (Chrome, Edge, Brave, Opera, Vivaldi, Spotify, foobar2000, dan lainnya).
- **Dua mode tampilan** — `Biasa` (beberapa baris) dan `Karaoke` (satu baris aktif di tengah).
- **Karaoke per kata** — sorotan kata demi kata bila lirik mendukung (TTML/AMLL).
- **Romanisasi** — Jepang → romaji, Korea → romaja, Tionghoa → pinyin. Memakai bacaan resmi provider bila tersedia.
- **Kontrol pemutar** — putar/jeda, sebelumnya/berikutnya, maju/mundur dari footer.
- **Offset per lagu** — geser lirik ±0,5 dtk, tersimpan per judul/artis.
- **Pencarian lirik** — jendela cari terpisah, pratinjau bertimestamp, simpan ke cache.
- **Editor sinkron** — stempel baris teks biasa mengikuti lagu, lalu simpan sebagai LRC.
- **Personalisasi** — warna teks, font, jumlah baris, opasitas latar (slider), latar di belakang teks.
- **Mode bersih** — hanya lirik, tanpa header/footer/latar.
- **Mode bilah** — strip satu baris lirik di tepi bawah layar (`B`); klik-kanan untuk keluar.
- **Preset tampilan** — Fokus (karaoke + bersih), Kerja (3 baris, panel redup), Santai (font besar) dalam satu klik dari menu.
- **Sampul album** — thumbnail dari SMTC di header (bila pemutar menyediakan) dan warna aksen dominan sampul untuk progres + baris aktif (bisa dimatikan di menu).
- **Klik tembus** — body lirik meneruskan klik ke aplikasi di bawahnya.
- **Drag-and-drop `.lrc`** — jatuhkan file `.lrc` ke overlay untuk dipakai lagu yang sedang diputar.
- **Pilih sumber** — pakai sesi pemutar tertentu bila ada beberapa aplikasi musik aktif.
- **Versi & pembaruan** — versi tampil di menu; bila ada rilis baru, menu menawarkan
  `Perbarui ke vX.Y.Z` dan aplikasi mengganti dirinya sendiri lalu restart.
- **Game mode** — overlay otomatis sembunyi saat ada game/aplikasi layar penuh di depan.
- **Tray & taskbar** — ikon tray untuk memulihkan overlay, klik ikon taskbar untuk
  minimize, dan opsi tutup ke tray bukan keluar aplikasi.
- **Backup** — ekspor/impor cache lirik, lirik manual, offset, dan config ke satu file
  JSON; cache otomatis dibersihkan berkala (lirik manual tidak ikut).

## 📸 Tampilan

<div align="center">

<img src="docs/app-window.png" alt="Mode karaoke" width="820">

<em>Mode karaoke — baris aktif menyala, baris berikutnya meredup.</em>

</div>

| Melayang di atas YouTube | Mode bersih |
| --- | --- |
| <img src="docs/screenshot.jpg" alt="Overlay di atas YouTube"> | <img src="docs/clean-mode.jpg" alt="Mode bersih"> |
| Panel, header, dan footer muncul saat kursor mendekat. | Hanya lirik — tanpa latar, header, atau footer. |

## 🛠️ Build dari sumber (opsional)

Prasyarat (sekali saja):

```powershell
# Rust dengan host GNU (tanpa Visual Studio)
curl.exe -sSL https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe -o "$env:TEMP\rustup-init.exe"
& "$env:TEMP\rustup-init.exe" -y --default-host x86_64-pc-windows-gnu --default-toolchain stable --profile minimal
rustup component add rust-mingw

# binutils mingw (dlltool + as) untuk crate `windows`
winget install --id BrechtSanders.WinLibs.POSIX.UCRT -e
```

Pastikan `...\mingw64\bin` ada di `PATH`, lalu:

```powershell
cargo build --release
cargo test
```

Binary: `target\release\floating-lyrics.exe`.

> Ikon aplikasi (`assets/app.ico`) di-embed oleh `build.rs` lewat `windres`. Tanpa `windres` di `PATH`, exe tetap terbangun tanpa ikon.

## 🎧 Pakai

1. Putar lagu di YouTube (Chrome/Edge/Brave/Opera/Vivaldi) atau pemutar lain yang punya sesi SMTC.
2. Jalankan `floating-lyrics.exe`.
3. Saat kursor tidak di atas window: hanya baris lirik yang terlihat. Dekatkan kursor → panel gelap, header, baris mode, dan footer muncul (fade halus).
4. Klik kanan atau tombol `⋮` di header untuk membuka menu. Geser window dari area mana pun.

### Pintasan

| Tombol | Fungsi |
| --- | --- |
| `Ctrl+F` | Buka jendela Cari Lagu |
| `Ctrl+Alt+T` | Toggle klik tembus |
| `R` | Toggle romanisasi |
| `K` | Toggle mode karaoke |
| `C` | Toggle mode bersih |
| `B` | Toggle mode bilah |
| `Ctrl+=` / `Ctrl+-` | Perbesar / perkecil font |
| `[` / `]` | Geser offset 0,1 dtk |
| `Esc` | Tutup menu / sembunyikan |

## 📁 Lokasi berkas

| Isi | Lokasi |
| --- | --- |
| Config | `%APPDATA%\floating-lyrics\config.json` |
| Cache lirik | `%LOCALAPPDATA%\floating-lyrics\cache\*.lrc` |
| Unduhan update | `%LOCALAPPDATA%\floating-lyrics\update\` |
| Ikon | `assets/app.ico` |

## 🧱 Struktur

```
src/
  main.rs      # UI egui: overlay, header/footer, menu, jendela cari & sinkron
  media.rs     # Pembaca SMTC + perintah transport
  lyrics.rs    # Fetch LRCLIB/AMLL, parsing LRC, cache
  ttml.rs      # Parser TTML (karaoke per kata + romanisasi resmi)
  romaji.rs    # Romanisasi Jepang/Korea/Tionghoa
  sync.rs      # Jam putar (ekstrapolasi posisi)
  hit.rs       # Hit-testing, click-through, drag window
  config.rs    # Persistensi setelan
assets/        # Font Inter, ikon
design/        # Referensi desain (HTML mockup)
docs/          # Gambar & catatan
```

## ⚠️ Catatan

- Renderer sengaja **OpenGL (Glow)**, bukan wgpu: surface wgpu/DX12 di mesin ini tidak mendukung alpha sehingga window jadi hitam pekat.
- `enforce_borderless()` membuang `WS_CAPTION`/`WS_THICKFRAME` agar Windows 11 tidak menggambar tepi/bayangan.
- `–` (minimize) tetap bisa dipulihkan lewat ikon taskbar.
- Update memerlukan internet dan menulis ke folder exe. Bila folder tidak bisa
  ditulisi, pemasangan gagal dengan pesan dan versi lama tetap berjalan;
  `config.json` tidak berubah.

## Sumber inspirasi & kredit

Aplikasi ini ditulis dari nol dalam Rust untuk Windows. Fitur-fiturnya terinspirasi
dari proyek-proyek berikut — idenya dipelajari dan diimplementasikan ulang, tidak ada
kode yang disalin mentah:

- **[brave-mini-lyrics](https://github.com/awalhadi006/brave-mini-lyrics)** — ekstensi
  browser Chromium karya penulis yang sama (folder lokal `Ektensii`). Dari sinilah
  gagasan pencocokan lirik berbobot, editor lirik manual, progres + stop pencarian,
  dan pencarian multi-sumber diadaptasi ke versi desktop.
- **[BitChord](https://github.com/TeamBitChord/BitChord)** — klien musik YouTube modern
  bergaya Apple Music. Menjadi referensi tampilan dan pengalaman mendengarkan, termasuk
  lirik per kata/karaoke dan tema dinamis.
- **[MiniLyrics V2](https://github.com/py7hon/minilyricsv2)** — overlay lirik melayang
  untuk Windows yang ditulis ulang dalam Rust (penghormatan untuk MiniLyrics klasik).
  Menjadi referensi untuk overlay transparan, sinkron GSMTC, karaoke per kata,
  transliterasi, dan pembaruan otomatis.
- **[egui](https://github.com/emilk/egui)** — kerangka GUI yang dipakai untuk seluruh
  tampilan aplikasi.

---

<div align="center">
Dibuat dengan 🦀 Rust + <a href="https://github.com/emilk/egui">egui</a>
</div>
