# Desain: sumber pemutar live + tap-to-sync (2026-12-11)

## Maksud

Dua fitur terpisah:

1. **Sumber pemutar** — pengguna bisa memilih aplikasi mana yang jadi sumber
   lirik ketika beberapa aplikasi memutar musik. Daftar diambil dari sesi SMTC
   yang benar-benar sedang membawa lagu, bukan daftar tetap. Jadi kalau hanya
   Chrome yang berjalan, hanya Chrome yang muncul.
2. **Tap-to-sync** — lirik teks biasa (tanpa timestamp) bisa diberi timestamp
   manual dengan menekan spasi mengikuti lagu, lalu disimpan sebagai LRC ke
   cache lagu tersebut.

## 1. Sumber pemutar

### Keputusan

- Tidak ada daftar aplikasi statis. Menu hanya menampilkan sesi SMTC yang
  sedang membawa lagu (judul tidak kosong), termasuk yang sedang dijeda.
- Urutan: yang sedang diputar dulu, lalu yang dijeda.
- Baris `Otomatis` di atas daftar: kembali ke perilaku lama (filter `apps`:
  browser Chromium).
- Pilihan disimpan sebagai `Config.source_app: Option<String>` berisi
  `SourceAppUserModelId` persis. Tidak disimpan sebagai substring supaya
  tidak salah cocok.
- Selama aplikasi pilihan ada, ia menang atas `apps`. Kalau aplikasi itu
  hilang dari SMTC, otomatis kembali ke perilaku lama.
- Label aplikasi dipetakan dari app id (chrome → Chrome, spotify → Spotify,
  dst). App id tak dikenal ditampilkan apa adanya, dipotong.
- Menu tetap satu area (tanpa jendela baru). Jumlah baris kecil karena hanya
  sesi aktif, jadi menu tidak penuh.

### Perubahan teknis

- `media.rs`: `SessionInfo { app_id, title, artist, playing }`.
  `spawn` menerima `Arc<ArcSwap<Option<String>>>` (app pilihan) dan
  `Arc<ArcSwap<Vec<SessionInfo>>>` (daftar live). Daftar diperbarui tiap
  refresh metadata (4x/detik) dengan membaca properti semua sesi.
- `pick_session`: kalau `source_app` cocok, pakai sesi itu; kalau tidak ada,
  jatuh ke logika `apps` yang sekarang.
- `Config`: tambah `source_app: Option<String>` (serde default).
- `main.rs`: `App.sessions` (ArcSwap), sub-bagian "SUMBER PEMUTAR" di menu
  klik-kanan, handler klik yang menyimpan config dan memperbarui ArcSwap.

## 2. Tap-to-sync

### Alur

1. Di jendela Cari Lagu, hasil `Teks biasa` sekarang punya tombol
   `Sinkronkan` (menggantikan `Pakai lirik ini` yang mati).
2. Klik membuka jendela "Sinkronkan Lirik" (viewport kedua, pola sama dengan
   Cari Lagu): header, judul lagu, daftar baris.
3. Baris berikutnya disorot. **Spasi** = stempel baris itu dengan posisi lagu
   saat ini, lalu maju. **Backspace** = undo satu baris. **Enter** = simpan.
   **Esc** = batal.
4. Baris yang belum distempel tidak disimpan (boleh berhenti di tengah).
5. Simpan: bentuk LRC `[mm:ss.xx]teks`, tulis lewat `lyrics::save_lrc`, lalu
   langsung tampilkan sebagai `Lookup::Found`. Cache ini dibaca lebih dulu
   oleh `fetch_lyrics`, jadi bertahan setelah restart.

### State

```rust
struct SyncWin {
    open: bool,
    lines: Vec<String>,
    stamps: Vec<Option<Duration>>,
    next: usize,
    placed: bool,
    track: Option<TrackKey>,
}
```

- Posisi diambil dari `App::position()` (sudah termasuk offset lagu) pada
  frame saat tombol ditekan.
- Tombol `Simpan` mati kalau belum ada satu pun stempel atau tidak ada lagu
  aktif.
- Setelah simpan, `manual = true` dan jendela ditutup.

### Kode

- Helper murni `lrc_from_stamps(lines, stamps) -> String` + unit test
  (format waktu, baris tanpa stempel dilewati, hasil bisa diparse ulang).
- `apply_search_pick`: kalau record hanya punya `plain()`, buka SyncWin,
  jangan tutup jendela cari sebelum user menyelesaikan/membatalkan.
- `search_window`: tombol `Pakai lirik ini` → `Sinkronkan` + aktif untuk
  hasil teks biasa.

## File yang disentuh

- `src/config.rs`: `source_app`.
- `src/media.rs`: `SessionInfo`, enumerasi sesi, `pick_session` sadar pilihan.
- `src/main.rs`: daftar sesi di menu, `SyncWin`, viewport sinkron, helper LRC,
  tombol Sinkronkan.
- `README.md`: bagian sumber pemutar dan sinkron manual.

## Non-goal

- Tidak menambah tray, autostart, atau hotkey global.
- Tidak mengubah format cache atau menambah dependency.
- Tidak menyinkronkan lirik yang sudah punya timestamp.
- Tidak ada editor teks lirik (hanya menstempel urutan yang ada).

## Verifikasi

- `cargo test`, `cargo build --release`.
- Sumber pemutar: buka dua pemutar berbeda (mis. Chrome + Spotify), menu
  hanya menampilkan yang punya lagu; pilih salah satu, lirik mengikuti lagu
  itu; pilih `Otomatis`, kembali ke browser.
- Tap-to-sync: cari lagu, pilih hasil `Teks biasa`, tekan Sinkronkan, stempel
  beberapa baris, simpan, lirik muncul tersinkron; restart aplikasi, lirik
  tetap ada dari cache.
- Unit test `lrc_from_stamps` dan pencocokan `source_app`.
