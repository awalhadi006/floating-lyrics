# Plan: ekspor/impor backup + prune cache (Task 4)

Spec: `docs/superpowers/specs/2026-12-21-backup-prune-design.md`
Scope: `src/lyrics.rs`, `src/main.rs`, `src/config.rs`.

## Tujuan

Ekspor/impor data pengguna ke satu JSON + prune cache otomatis > 30 hari.

## Keputusan penting (menyimpang dari bentuk spec)

Spec menulis `"cache": [{ "key": "...", "lrc": "..." }]`. Itu **tidak bisa**:
file di disk bernama `{fnv1a("v2|title|artist|album|durasi")}.lrc` dan isinya cuma
teks LRC (+ sidecar `.src`); title/artist tidak tersimpan dan hash tak bisa dibalik.

Solusi: backup menyimpan **nama file ter-hash sebagai kunci**, bukan kunci
terbaca-manusia. Roundtrip tetap identik (impor = tulis ulang file persis), dan
nuansa "manual menang atas cache" terjaga otomatis karena folder `manual\` dan
`cache\` terpisah.

Format final:

```json
{
  "version": 1,
  "config": { "...": "..." },
  "cache": { "<nama-file>.lrc": "<isi LRC>", "...": "..." },
  "manual": { "<nama-file>.lrc": "<isi LRC>", "...": "..." }
}
```

`config` = hasil `serde_json::to_value(&self.cfg)` (sudah termasuk `track_offsets`,
jadi tidak perlu field offsets terpisah).

## Task 1 — `lyrics.rs`: baca/tulis semua file + prune

```rust
/// Semua pasangan (nama file, isi) dari satu folder (.lrc saja, abaikan .src).
pub fn dir_dump(dir: &Path) -> BTreeMap<String, String>;
/// Tulis semua pasangan (nama file, isi) ke folder; buat folder bila belum ada.
pub fn dir_restore(dir: &Path, files: &BTreeMap<String, String>) -> usize;
/// Hapus file cache otomatis ber-mtime > 30 hari. Manual tidak tersentuh.
pub fn prune_cache() -> usize;
```

- `dir_dump`: baca tiap `*.lrc` di `dir` (pakai `std::fs::read_dir` + filter
  `is_file`), `read_to_string`, kunci = nama file.
- `dir_restore`: `create_dir_all` lalu tulis tiap pasangan; balikan jumlah ditulis.
- `prune_cache`: iterasi `cache_dir()`, hapus file yang `mtime` lebih tua dari
  `SystemTime::now() - 30 hari`. Jangan sentuh `manual_dir()`.

Test unit (pakai folder temp, bukan folder produksi — buat helper yang terima `dir`
seperti `clear_dir`/`cache_path_in` yang sudah ada):
- `dir_dump` + `dir_restore` roundtrip identik.
- `prune_cache` pada folder temp: file mtime lama dihapus, mtime baru & folder manual
  tetap.

## Task 2 — `main.rs`: menu + dialog + konfirmasi + toast

- Menu: dua item baru "Ekspor backup…" dan "Impor backup…" (letakkan dekat
  "Bersihkan cache"). `GetSaveFileNameW`/`GetOpenFileNameW` — `GetOpenFileNameW`
  sudah dipakai (buka .lrc); fitur `Win32_UI_Controls_Dialogs` sudah aktif.
- Ekspor: `GetSaveFileNameW` (default `floating-lyrics-backup-YYYYMMDD.json`) →
  bangun JSON (`version`, `config`, `cache` dari `dir_dump(cache_dir())`, `manual`
  dari `dir_dump(manual_dir())`) → tulis → toast sukses/gagal.
- Impor: `GetOpenFileNameW` → validasi bentuk dulu (JSON valid + `version == 1`;
  **jangan** sentuh apa pun sebelum valid) → konfirmasi dua ketuk (pola
  `clear_armed`, main.rs:1111) → `dir_restore(manual_dir())` +
  `dir_restore(cache_dir())` + tulis ulang `config` → toast.
- `src/config.rs`: perlu `Serialize` (sudah ada `#[derive(Serialize)]`) + helper
  untuk restore config dari JSON. Tidak menambah field.

## Task 3 — prune saat startup

Di jalur startup (setelah `Config::load`, sebelum loop UI), jalankan
`lyrics::prune_cache()` di thread background (`std::thread::spawn`) supaya tidak
menghambat frame pertama.

## Verifikasi

- Unit test roundtrip ekspor→impor identik (Task 1).
- Unit test impor file JSON tak valid / `version` salah → config tidak berubah.
- Manual: ekspor, hapus folder `%LOCALAPPDATA%\floating-lyrics`, impor, data kembali.
- `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko / yang belum dicek

- Impor menimpa lirik manual dengan isi backup (per spec). Konfirmasi dua ketuk jadi
  satu-satunya pengaman; tidak ada merge per-lagu untuk manual. Kalau user minta
  gabung manual yang beda, itu perubahan scope — catat, jangan dikerjakan di sini.
- `dir_restore` memakai nama file ter-hash dari backup. Kalau algoritma hash/format
  `v2|...` berubah di versi mendatang, backup lama tidak lagi match — terima, karena
  backup dibuat oleh versi yang sama.
