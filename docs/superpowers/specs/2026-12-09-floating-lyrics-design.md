# Floating Lyrics — Design

Tanggal: 2026-12-09
Status: draft, menunggu approval

## 1. Intent

Overlay lirik tersinkron di atas layar Windows untuk lagu yang sedang diputar di
YouTube lewat browser Chromium. Dipakai sendiri, bukan untuk streaming atau
rekaman.

Masalah yang dipecahkan: ingin menikmati lagu tanpa harus pindah ke tab browser
dan membaca lirik kecil di sana. Overlay besar, tembus pandang, selalu di atas,
cukup dilihat dari sudut mata.

## 2. Goals

- Mendeteksi otomatis lagu yang diputar di YouTube, termasuk artis bila tersedia.
- Menampilkan 1–2 baris lirik tersinkron, gaya mini-lyrics: teks besar berwarna
  dengan outline hitam di atas latar transparan.
- Toolbar kendali: prev / play-pause / next / maju 10 detik, fetch ulang lirik,
  offset ±, ukuran font ±, warna teks, dan tombol window.
- Mode click-through per area: lirik tembus klik, toolbar tetap bisa diklik.
- Akurasi sinkron dalam ±300 ms setelah kalibrasi offset manual.
- Overlay transparan, always-on-top, tanpa dekorasi, bisa digeser bebas.
- Tetap benar saat lagu ganti, pause/resume, seek, dan tab browser di background.
- Berjalan sebagai satu file exe tanpa installer.

## 3. Non-goals

- Tidak ada audio capture, loopback, atau speech-to-text.
- Tidak ada karaoke per suku kata. LRC hanya punya timestamp per baris.
- Tidak ada dukungan Spotify/Apple Music/player non-Chromium. Filter sesi hanya
  untuk browser Chromium.
- Tidak ada GUI pengaturan penuh. Cukup menu klik kanan dan satu file config.
- Tidak ada versi mobile/web, tidak ada dukungan macOS/Linux.
- Tidak ada pengaturan lagu manual (pilih lagu dari aplikasi). Kendali hanya
  meneruskan perintah ke player yang sedang aktif.
- Tidak ada upload/kontribusi lirik ke LRCLIB.
- Tidak ada tray icon (butuh dependency tambahan).
- Tidak ada global hotkey (tidak berfungsi saat window tidak fokus tanpa crate
  tambahan).

## 4. Anti-goals

- Mencuri fokus, muncul di taskbar, atau memblokir klik di area lain.
  Window harus alat bantu yang tidak mengganggu.
- Menampilkan lirik lagu yang salah tanpa tanda. Kalau tidak yakin, tampil jujur.
- Menahan proses lain. Tidak ada polling yang memakan CPU saat idle.

## 5. Constraints

- Windows 10 1809+ (batas minimum SMTC `GlobalSystemMediaTransportControlsSessionManager`).
- Rust stable, target `x86_64-pc-windows-msvc`.
- LRCLIB: tanpa API key, wajib User-Agent yang mengidentifikasi aplikasi,
  rate limit ~45 req/menit generik dan ~90 req/menit dengan UA teridentifikasi.
  Anggaran kita: maksimal ~2 request per pergantian lagu.
- Dependency minimal: `eframe`/`egui`, `windows` (feature `Media_Control`,
  `Foundation`), `ureq`, `serde`/`serde_json`. Tidak ada Tauri, tidak ada model ML.

## 6. Approaches

Tiga cara mendapat "lagu apa + detik berapa" sudah dibahas dan dipilih A.

- **A. SMTC (dipilih).** Baca `GlobalSystemMediaTransportControlsSessionManager`
  dari crate `windows`: judul, artis, album, durasi, posisi, status play/pause.
  Tanpa extension. Risiko: judul mentah dan posisi bisa statis; dimitigasi di §7.5.
- **B. Browser extension + WebSocket lokal.** Paling akurat (`currentTime`
  presisi), tapi butuh install extension unpacked dan peringatan Chrome. Ditolak
  untuk versi pertama; tetap jalan keluar kalau A gagal di lapangan.
- **C. Baca judul tab via UI Automation.** Paling sederhana, tanpa posisi sama
  sekali, lirik tidak mungkin sinkron. Ditolak.

Alasan A: nol langkah instalasi tambahan, data yang dibutuhkan lengkap, dan
kegagalannya bisa dikoreksi tanpa mengubah arsitektur.

## 7. Design

### 7.1 Tampilan

Gaya mini-lyrics: toolbar tipis di atas, lalu 1–2 baris lirik besar berwarna
dengan outline hitam, latar transparan.

```
┌──────────────────────────────────────────────────────────────┐
│ ⏮ ▶ ⏭ ⏭|  🔍  ↑ ↓  A⁺ A⁻  ●                          −  □  ✕ │
│                                                              │
│            Great clouds roll over the hills                  │
│            (baris berikutnya, sedikit lebih redup)           │
└──────────────────────────────────────────────────────────────┘
```

- Ukuran default 720×150 px, posisi kiri-bawah. Baris 1 dan 2 bisa diatur
  (1 atau 2 baris) lewat menu klik kanan.
- Teks: bold, 42 px, kuning `#FFD84A`, outline hitam 2 px, rata tengah.
- Outline digambar dengan 8 salinan teks bergeser 1–2 px (egui tidak punya
  stroke teks bawaan).
- Latar `rgba(0,0,0,0.18)` tipis untuk keterbacaan; bisa dinolkan lewat config.
- Toolbar tinggi 32 px, latar `rgba(20,20,24,0.72)`, ikon teks/unicode:
  - `⏮` prev, `▶`/`⏸` toggle (ikon ikut status), `⏭` next, `⏭|` maju 10 detik.
    Semuanya lewat SMTC (`TrySkipPreviousAsync`, `TryTogglePlayPauseAsync`,
    `TrySkipNextAsync`, `TryFastForwardAsync`).
  - `🔍` fetch ulang lirik untuk lagu ini.
  - `↑`/`↓` offset ±100 ms.
  - `A⁺`/`A⁻` ukuran font ±2 px.
  - `●` putar 6 warna teks: kuning (default), putih, cyan, hijau, pink, oranye.
  - `−` minimize, `□` maximize/restore, `✕` keluar.
  - Geser window: drag di area kosong toolbar (`ViewportCommand::StartDrag`).
- Klik kanan (toolbar atau lirik) membuka menu:
  Click-through on/off, 1 baris / 2 baris, Reload lyrics, Search on LRCLIB
  (buka browser), Reset offset, Hide until next track, Quit.
  - "Hide until next track" menyembunyikan overlay sampai lagu berganti, lalu
    muncul sendiri. Tidak ada cara memunculkan manual, karena tray icon dan global
    hotkey termasuk non-goal.
- **Click-through per area.** Mode ini bisa dinyalakan/dimatikan. Saat aktif,
  area lirik mengembalikan `HTTRANSPARENT` sehingga klik tembus ke game di
  belakangnya, sedangkan toolbar tetap menerima klik supaya mode ini selalu bisa
  dimatikan. Implementasi: `SetWindowSubclass` pada HWND dari
  `CreationContext::winit_window()`, tangani `WM_NCHITTEST`: kalau
  `y > tinggi_toolbar` dan flag aktif → `HTTRANSPARENT`. Flag dan tinggi toolbar
  disimpan di `AtomicBool`/`AtomicI32` statis. `ViewportBuilder::mouse_passthrough`
  tidak dipakai karena efeknya seluruh window.
- Window: `with_decorations(false)`, `with_transparent(true)`,
  `with_always_on_top()`, `with_taskbar(false)`, `with_active(false)`.
  Tidak merebut fokus saat muncul; fokus baru pindah kalau toolbar diklik.
- Judul baris panjang: font menyusut otomatis sampai baris aktif muat, minimum
  24 px. Kalau masih tidak muat, teks dipotong dengan elipsis.
- Font dimuat dari sistem saat start (`C:\Windows\Fonts`), bukan di-bundle:
  Segoe UI untuk teks Latin, plus fallback CJK/Korea (`msyh.ttc`, `malgun.ttf`,
  `YuGothR.ttc`) kalau file-nya ada. Tidak ada font yang ditemukan → font default
  egui.
- Kalau tidak ada lagu: tampil `♪` kecil. Kalau lagu ada tapi lirik tidak:
  `♪ <judul> — <artis>`.
- Timer lirik: baris aktif dan baris berikutnya. Baris berikutnya memakai warna
  yang sama dengan alpha 0,75.

### 7.2 Alur data

```
thread media (poll 500 ms)                    thread UI (eframe, 60 fps)
──────────────────────────                    ──────────────────────────
GetSessions()
  filter AppUserModelId
  -> media properties                         tick():
  -> timeline (pos, durasi, status)             pos = clock.now()
  kirim Snapshot via mpsc ────────────────────► baris = lyrics.line_at(pos + offset)
                                                gambar 3 baris
  kalau track berubah:
    spawn fetch lirik ──────────────────────► ArcSwap<Option<Lyrics>> di App
```

Track dianggap berganti kalau `(title, artist, duration_bulat)` berubah. Fetch
berjalan di thread terpisah supaya UI tidak pernah menunggu jaringan.

### 7.3 Modul

```
floating-lyrics/
  Cargo.toml
  src/main.rs      config, eframe App, toolbar, lirik, menu, wiring
  src/media.rs     thread SMTC + Snapshot + perintah transport
  src/lyrics.rs    clean_title, LRCLIB client, parse_lrc, cache
  src/sync.rs      PlayClock
  src/hit.rs       WM_NCHITTEST subclass untuk click-through per area
  README.md        cara build + checklist uji manual
```

**`media.rs`**

- Thread sendiri, COM diinisialisasi MTA (`CoInitializeEx(COINIT_MULTITHREADED)`).
- Pilih sesi: `GetSessions()`, buang yang `SourceAppUserModelId` tidak mengandung
  `chrome|msedge|brave|opera|vivaldi` (case-insensitive). Dari sisa: yang
  `PlaybackStatus == Playing` didahulukan, kalau tidak ada ambil yang pertama.
- `GetCurrentSession()` yang mengembalikan null (`HRESULT(0)`) = `None`, bukan error.
- Baca `TryGetMediaPropertiesAsync` (Title, Artist, AlbumTitle) dan
  `GetTimelineProperties` (Position, StartTime, EndTime) dan `GetPlaybackInfo`
  (PlaybackStatus 4 = playing, 5 = paused).
- Durasi = `EndTime - StartTime`. Kalau 0, kirim `None`; lirik tetap dicari lewat
  `/api/search`.
- `Position` adalah posisi **pada saat `LastUpdatedTime`**, bukan posisi sekarang
  (dokumentasi Microsoft: "UTC time at which the timeline properties were last
  updated"). Snapshot wajib membawa `last_updated` agar `PlayClock` bisa
  mengekstrapolasi.
- Kirim `Snapshot { title, artist, album, duration, position, last_updated, playing, app_id }`
  lewat `mpsc::Sender`. `last_updated` dikonversi ke `SystemTime`/`Instant` sedini
  mungkin di thread media.
- Tidak ada sesi → kirim `Snapshot::none()` sekali, lalu diam sampai sesi muncul
  (poll tetap 500 ms, biayanya kecil).
- Perintah transport dari toolbar dikirim lewat channel terpisah ke thread media
  (`Prev`, `Toggle`, `Next`, `Forward10`), lalu dieksekusi pada sesi yang sama
  dengan yang dipakai polling (`TrySkipPreviousAsync`, `TryTogglePlayPauseAsync`,
  `TrySkipNextAsync`, `TryFastForwardAsync`).

**`hit.rs`**

- `install(hwnd)` memasang `SetWindowSubclass` pada HWND dari
  `CreationContext::winit_window()`.
- Menangani `WM_NCHITTEST`: kalau `passthrough` aktif dan posisi kursor di bawah
  toolbar → kembalikan `HTTRANSPARENT`, selain itu teruskan ke `DefSubclassProc`.
- `set_passthrough(bool)` dan `set_toolbar_height(i32)` menulis ke statis
  `AtomicBool`/`AtomicI32`. Tidak ada alokasi di jalur pesan.
- Kalau `winit_window()` mengembalikan `None`, modul tidak dipasang dan mode
  click-through dimatikan; UI tetap jalan.

**`lyrics.rs`**

- `clean_title(raw) -> (title, Option<artist>)`:
  - buang akhiran ` - YouTube`, ` | YouTube`, jumlah penonton.
  - buang grup `(...)` / `[...]` yang mengandung kata kunci: Official Video,
    Official Audio, Official Music Video, Lyric Video, Lyrics, Audio, M/V, MV,
    4K, HD, HQ, Remastered, Visualizer, Live Performance, Performance Video.
  - kalau ada ` - ` atau ` – `: kiri = artis, kanan = judul (pola YouTube paling
    umum). Kalau tidak ada, seluruhnya judul.
  - buang suffix ` - Topic` pada artis.
  - rapikan spasi ganda.
- `fetch(title, artist, duration)`:
  1. `GET /api/get?track_name=&artist_name=&album_name=&duration=` (duration
     dibulatkan). Sukses → pakai. 404 → lanjut.
  2. `GET /api/search?q={title} {artist}`. Ambil record dengan
     `syncedLyrics != null`, pilih `|duration - ours|` terkecil; terima hanya kalau
     selisih ≤ 5 detik (kalau durasi kita tidak diketahui, ambil yang pertama).
  3. Gagal → `None`. Record yang hanya punya `plainLyrics` tanpa `syncedLyrics`
     diperlakukan sebagai tidak ada lirik; mode teks statis bukan bagian v1.
  - `User-Agent: FloatingLyrics/0.1 (local desktop app)`.
  - Timeout 5 detik. `429` → baca `Retry-After`, tunggu sekali (maks 60 detik),
    kalau masih 429 menyerah untuk lagu ini.
- `parse_lrc(s) -> Vec<Line { at_ms: u64, text: String }>`:
  - dukung `[mm:ss.xx]`, `[mm:ss.xxx]`, `[m:ss]`, dan beberapa tag timestamp di
    satu baris (satu baris menghasilkan beberapa `Line`).
  - baris tanpa tag diabaikan; tag metadata (`[ar:]`, `[ti:]`, `[offset:]`)
    diabaikan kecuali `[offset:]` diterapkan sebagai pergeseran global.
  - hasil diurutkan berdasarkan `at_ms`.
- `line_at(ms) -> Option<(prev, current, next)>` via binary search.
- Cache: `HashMap<Key, Arc<Option<Lyrics>>>` di memori, plus file
  `%LOCALAPPDATA%\floating-lyrics\cache\<hash>.lrc` supaya restart tidak fetch
  ulang. Tidak ada TTL.

**`sync.rs`**

`PlayClock` menyimpan anchor `(posisi_media, Instant)` dan status playing.

- Posisi acuan saat snapshot datang:
  `pos_ref = position + (t_snapshot - last_updated)` bila playing, `position` bila
  paused. Jadi staleness `LastUpdatedTime` sudah dikompensasi sebelum masuk anchor.
- `now()` = `pos_ref + elapsed` saat playing, `pos_ref` saat paused.
- `reanchor(pos_ref)` dipanggil tiap snapshot:
  - selisih > 1000 ms → lompat (seek), set anchor baru.
  - selisih ≤ 1000 ms → koreksi 10% dari selisih, supaya tidak ada lompatan visual.
- Deteksi posisi beku: kalau pasangan `(position, last_updated)` identik 3 snapshot
  berturut-turut sementara status playing, tandai `trusted = false` dan pakai jam
  lokal murni sampai pasangan itu berubah. Memakai pasangan, bukan `position` saja,
  supaya laporan posisi yang sah tidak salah dituduh beku.
- Semua fungsi murni terhadap waktu yang diinjeksi (`now: Instant`), supaya bisa
  diuji tanpa sleep.

**`main.rs`**

- Config JSON di `%APPDATA%\floating-lyrics\config.json`, dibuat dengan default
  kalau tidak ada, ditulis ulang setiap ada perubahan.
- eframe viewport: `with_transparent(true)`, `with_always_on_top()`,
  `with_decorations(false)`, `with_taskbar(false)`, `with_active(false)`,
  `with_inner_size(w,h)`.
- Toolbar digambar sebagai baris pertama; sisanya area lirik. Tinggi toolbar
  dilaporkan ke `hit::set_toolbar_height` setiap frame dan saat resize.
- `ctx.request_repaint_after(16ms)` saat playing, 250 ms saat paused.
- `ArcSwap`/`RwLock<Option<Lyrics>>` dibagi antara thread fetch dan UI.
- Posisi dan ukuran window disimpan saat drag/resize selesai.
- Tombol window memanggil `ViewportCommand::Minimized`, `Maximized`, `Close`.
- Perubahan offset/font/warna langsung dipakai dan disimpan (debounce 1 detik).

### 7.4 Config

```json
{
  "font_size": 42,
  "text_color": "#FFD84A",
  "background_alpha": 0.18,
  "opacity": 0.95,
  "offset_ms": 0,
  "width": 720,
  "height": 150,
  "pos": { "x": 600, "y": 880 },
  "lines_shown": 2,
  "click_through": false,
  "apps": ["chrome", "msedge", "brave", "opera", "vivaldi"]
}
```

Tidak ada hot-reload dari luar; UI menulis file saat nilai berubah.

### 7.5 Penanganan kesalahan

| Kondisi | Perilaku |
|---|---|
| Tidak ada sesi media | `♪` kecil, tetap tampil |
| Lirik tidak ditemukan | `♪ judul — artis` |
| LRCLIB 429 | hormati `Retry-After` sekali, lalu menyerah untuk lagu itu |
| LRCLIB 5xx / offline | pakai cache; kalau kosong, pesan jujur |
| `HRESULT(0)` dari `GetCurrentSession` | `None`, bukan error |
| Thread media panic | log ke stderr, UI tetap jalan, restart thread setelah 5 detik |
| Posisi SMTC beku | `trusted = false`, jam lokal |
| Judul tidak bisa dibersihkan | cari dengan judul mentah apa adanya |

### 7.6 Pengujian

Unit test (wajib):

- `parse_lrc`: format `mm:ss.xx`, `mm:ss.xxx`, `m:ss`, multi-timestamp per baris,
  baris tanpa tag, `[offset:]`, input kosong.
- `clean_title`: 8 judul YouTube nyata (Official Video, Lyric Video, HD, `Artist - Title`,
  `- Topic`, judul dengan tanda hubung di dalamnya).
- `PlayClock`: anchor awal, kompensasi `last_updated` yang basi, maju saat playing,
  diam saat paused, lompat saat seek > 1 detik, koreksi halus ≤ 1 detik, deteksi
  posisi beku.
- Parser JSON LRCLIB + pemilihan record terbaik berdasarkan durasi.

Uji manual (checklist di README): lagu YouTube di Chrome, ganti lagu, pause/resume,
seek, tab background, lagu tanpa lirik, offline, drag window, ubah offset, tombol
transport di toolbar, A+/A−, ganti warna, 1 vs 2 baris, mode click-through (klik
tembus ke game di belakang teks, toolbar tetap merespons), minimize/maximize/close.

Tidak ada snapshot test UI.

### 7.7 Build

`cargo run --release` → satu exe. Tanpa installer, tanpa auto-start.

## 8. Ukuran pekerjaan

Sekitar 1100–1400 baris Rust, 5 file sumber (termasuk `hit.rs`), 1 README.
2–3 hari kalau SMTC berperilaku; 4 hari kalau posisi atau click-through per area
harus dikejar.

## 9. Risiko

- **Posisi SMTC Chrome bisa statis di beberapa versi.** Mitigasi: `trusted`/
  freeze detect + jam lokal, dan offset manual.
- **`LastUpdatedTime` bisa basi.** Kalau laporan posisi datang beberapa detik
  terlambat, ekstrapolasi tetap benar; kalau `last_updated` berada di masa depan
  (jam tidak sinkron), selisihnya di-clamp ke 0.
- **Judul YouTube tidak konsisten** (`Artist - Title (Official Video) [4K]` vs
  `Title`). Mitigasi: `clean_title` + fallback `/api/search`.
- **LRCLIB tidak punya lagunya.** Tampil jujur; jangan menebak lagu lain.
- **Lirik LRC kadang bergeser** beberapa ratus ms dari audio YouTube. Offset manual
  adalah jawabannya, bukan auto-kalibrasi.
- **`WM_NCHITTEST` subclass bentrok dengan winit.** Kalau `HTTRANSPARENT` membuat
  window tidak bisa diklik sama sekali, matikan mode dan jatuhkan fitur ke
  whole-window `mouse_passthrough` dengan toggle lewat menu klik kanan.

## 10. Yang diserahkan ke builder

- Latar solid (default) vs blur/acrylic.
- Interval poll SMTC 500 ms (default) vs 250 ms kalau terasa ngadat.
- Nama final crate/aplikasi.
- Ikon toolbar: teks unicode (default) vs gambar.
- Posisi tombol `− □ ✕` di kanan toolbar (default) vs native titlebar.
- Daftar font sistem yang dicoba, dan urutannya.

Sudah diputuskan di desain ini, jangan dibuka lagi: gaya mini-lyrics satu warna
dengan outline, toolbar lengkap (transport, refetch, offset, font, warna, window),
click-through per area lewat `WM_NCHITTEST`, menu "Hide until next track", window
`with_active(false)`, font dari sistem, lirik statis tidak didukung, baris panjang
menyusut lalu elipsis.

