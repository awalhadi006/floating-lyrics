# Plan: kalibrasi offset klik kanan baris (Task 3)

Spec: `docs/superpowers/specs/2026-12-21-tap-sync-kalibrasi-design.md`
Scope: hanya `src/main.rs`. `config.rs` tidak berubah (`track_offsets` sudah ada).

## Tujuan

Klik kanan sebuah baris lirik (bukan chrome/toolbar) = atur `offset_ms` supaya baris
itu mulai sekarang. Klik kanan area kosong tetap membuka menu konteks.

## Keputusan

- Kalibrasi memakai helper baru `calibrate_to(at_ms)` yang meniru `bump_offset`
  (main.rs:1499): set `cfg.offset_ms` = clamp, simpan `track_offsets`, toast,
  `last_offset_at`, `cfg.save()`. Satu sumber logika offset.
- Hit-test pakai rect baris yang direkam tiap frame di `lyrics_ui`.

## Nilai dari spec

- `offset_ms` baru = `now_ms - line.at_ms`, di-clamp ±30_000 ms (sama `bump_offset`).

## Task 1 — rekam rect + at_ms tiap baris yang dirender

Di `lyrics_ui` (main.rs:3869), loop slot (main.rs:4082) sudah tahu `cy`, `heights[k]`,
dan index baris `j = cur_idx + k - CENTER`. Tambahkan field di `App` (dekat
`drag_anchor`, main.rs:1132):

```rust
/// (rect baris lirik yang dirender, at_ms baris itu), diisi ulang tiap frame.
lyric_hit: Vec<(egui::Rect, i64)>,
```

Di loop slot, setelah `center`/`cy` dihitung dan teks non-kosong (`!self.shown[k].is_empty()`),
dorong `(rect, at_ms)` dengan:
- `rect = Rect::from_center_size(pos2(rect.center().x, cy), vec2(max_w, heights[k]))`
- `at_ms` = `l.lines.get(j).map(|ln| ln.at_ms)` bila `loaded`/`j` valid, else skip.
- Perbarui `j` = index baris asli (`cur_idx + k - CENTER`, jaga `>= 0`).

Inisialisasi `lyric_hit: Vec::new()` di constructor (main.rs ~1387).

## Task 2 — helper kalibrasi

```rust
/// Atur offset supaya baris ber-at_ms ini mulai sekarang; clamp ±30 dtk.
fn calibrate_to(&mut self, at_ms: i64);
```

Isi = logika `bump_offset` tapi `delta` diganti `now_ms - at_ms`:
`self.cfg.offset_ms = (now_ms - at_ms).clamp(-30_000, 30_000)`, simpan
`track_offsets` (pakai `Self::offset_key`, main.rs:1495), toast, `last_offset_at`,
`cfg.save()`.

## Task 3 — hit-test klik kanan sebelum menu konteks

Cari titik yang sekarang memicu `context_menu` (main.rs:4396) lewat klik kanan di
area lirik. Sebelum memanggilnya, cek `self.lyric_hit`:

- Kalau pointer (`ctx.input(|i| i.pointer.interact_pos())`) jatuh di salah satu
  `rect` → panggil `calibrate_to(at_ms)` dan **jangan** buka `context_menu`.
- Kalau tidak (area kosong / chrome) → buka `context_menu` seperti sekarang.

Urutan penting: cek baris dulu, baru menu. Klik kanan di header/footer/chrome harus
tetap membuka menu (chrome bukan `lyric_hit`).

## Verifikasi

- Manual: aktifkan offset, klik kanan baris → offset berubah sesuai baris + toast
  `offset +X.X dtk`; klik kanan area kosong → menu konteks tetap muncul.
- `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko / yang belum dicek

- `lyric_hit` memakai `rect.center().x` (pusat horizontal) dan `max_w` sebagai lebar
  perkiraan; baris yang dibungkus multi-baris punya `heights[k]` benar tapi lebar
  aktual bisa < `max_w`. Hit-test tetap pakai `max_w` (area penuh) — klik di ruang
  kosong horizontal dalam blok baris tetap dihitung klik baris. Kalau terasa salah,
  ganti lebar ke lebar teks aktual dari `self.wrap[k]`.
- Belum ada test otomatis (murni UI manual); logika clamp `now - at` bisa diekstrak
  jadi fungsi murni kalau mau diuji, tapi itu opsional.
