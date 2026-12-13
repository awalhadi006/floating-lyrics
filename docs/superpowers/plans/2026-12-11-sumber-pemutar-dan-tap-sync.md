# Rencana: sumber pemutar live + tap-to-sync

Spec: `docs/superpowers/specs/2026-12-11-sumber-pemutar-dan-tap-sync-design.md`

## Task 1 — Sumber pemutar (media.rs)

1. `SessionInfo { app_id, title, artist, playing }` publik.
2. `fn list_sessions(manager, cache: &mut Vec<SessionInfo>) -> Vec<SessionInfo>` — untuk
   tiap sesi baca app id + status putar; judul/artis dibaca ulang maksimal 1 dtk
   per app id. Hasil diurutkan: playing dulu.
3. `fn pick_session(manager, apps, source: Option<&str>)` — app id persis
   (case-insensitive) menang; kalau tidak ada sesi itu, jatuh ke filter `apps`.
4. `pub fn spawn(..., apps, source: Arc<ArcSwap<Option<String>>>, sessions: Arc<ArcSwap<Vec<SessionInfo>>>)`.
   Loop mengisi `sessions` tiap refresh props.
5. Test: `source_wins_over_apps`.

## Task 2 — Config + menu (config.rs, main.rs)

1. `Config.source_app: Option<String>`.
2. `App.sessions` / `App.source` ArcSwap; teruskan ke `media::spawn`.
3. Helper `app_label(&str) -> String` (chrome → Chrome, spotify → Spotify, dst).
4. Menu: bagian `SUMBER PEMUTAR` hanya kalau daftar tidak kosong. Baris
   `Otomatis`, lalu satu baris per sesi dengan hint ⏵/⏸. Klik menyimpan
   `source_app` dan menukar ArcSwap.

## Task 3 — Tap-to-sync (main.rs, lyrics.rs)

1. `SyncWin { open, lines: Vec<String>, stamps: Vec<Option<Duration>>, next, placed, track, title }`.
2. Helper murni `lrc_from_stamps(lines, stamps) -> String` + unit test.
3. Cari Lagu: tombol footer jadi `Sinkronkan` saat hasil terpilih hanya punya
   teks biasa; klik membuka `SyncWin` (jendela Cari Lagu tetap terbuka).
4. `sync_window`: viewport kedua 720x560, daftar baris, baris berikut disorot.
   Spasi = stempel `self.position()`, Backspace = undo, Enter = simpan, Esc = batal.
5. Simpan: `lyrics::save_lrc` lalu `Lookup::Found(parse_lrc(...))`, toast,
   `manual = true`, tutup jendela. Baris tanpa stempel dilewati.

## Verifikasi

- `cargo test` (helper LRC + test media), `cargo build --release`.
- Menual: menu sumber hanya memuat sesi yang membawa lagu; tap-to-sync
  menyimpan dan bertahan setelah restart.
