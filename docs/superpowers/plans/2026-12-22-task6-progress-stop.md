# Plan: progress + tombol stop pencarian (Task 6)

Spec: `docs/superpowers/specs/2026-12-21-progress-stop-pencarian-design.md`
Scope: `src/main.rs` terutama; `src/lyrics.rs` hanya kalau perlu.
Prasyarat: Task 5 sudah masuk (channel & `SearchHit` sudah berubah).

## Tujuan

Jendela Cari Lagu menampilkan progres (sumber/variasi yang sedang dicari, langkah
`i/n`, waktu) dan tombol "Stop" membatalkan pencarian.

## Keputusan

- Channel pencarian diganti dari `(u64, Option<Vec<Record>>)` jadi pesan enum,
  supaya satu channel mengangkut progres + hasil.

```rust
enum SearchMsg {
    Progress { seq: u64, step: usize, total: usize, label: String },
    Done { seq: u64, hits: Option<Vec<SearchHit>> },
}
```

  `SearchHit` = struct dari Task 5. Ubah `search_tx`/`search_rx` (main.rs:1112-1113)
  dan loop `try_recv` (main.rs:4917).

- Batalkan = `Arc<AtomicBool>` yang dibaca thread **di antara** sumber/variasi.
  HTTP yang sedang in-flight tidak diinterupsi (ureq tak punya abort murah); hasil
  yang datang setelah batal diabaikan lewat `seq != search_gen` + cek flag.

## Nilai dari spec

- Non-goal: tidak membatalkan auto-fetch (jalur cepat, < 1 dtk). Tidak menambah dep.

## Task 1 — state progres di `SearchWin`

`SearchWin` (main.rs:1160): tambah field:

```rust
/// Progres terakhir: (label, step, total, waktu mulai).
progress: Option<(String, usize, usize, Instant)>,
```

Default `None`. `busy` tetap dipakai untuk ganti status baris.

## Task 2 — flag batal

Di `App` (dekat `search_gen`, main.rs:1115):

```rust
/// Set true untuk membatalkan pencarian berjalan.
search_cancel: Arc<AtomicBool>,
```

Inisialisasi di constructor. `start_search` set `false` + clone `Arc` ke thread.

## Task 3 — thread kirim progress

`start_search` (main.rs:1706): sebelum tiap sumber/variasi, kirim
`SearchMsg::Progress { seq, step, total, label }` (label = nama sumber + variasi,
mis. `"LRCLIB · Judul Artis"`). Periksa `search_cancel` sebelum tiap langkah; kalau
set, kirim `Done { seq, hits: None }` dan keluar. Kirim `Progress` juga saat selesai
tiap langkah (step bertambah).

## Task 4 — UI: label progres + tombol Stop

Di `search_ui` (blok jendela cari, main.rs ~2640-2820):
- Saat `busy`, tampilkan `progress` label + waktu berjalan (`elapsed`).
- Tombol "Stop" (di samping field query) saat `busy` → set `search_cancel = true`.
  Setelah `Done` masuk, `busy = false` seperti sekarang.

## Task 5 — loop `try_recv` tangani enum

Loop (main.rs:4917) diubah:

```rust
while let Ok(msg) = self.search_rx.try_recv() {
    match msg {
        SearchMsg::Progress { seq, step, total, label } if seq == self.search_gen => {
            self.search_win.progress = Some((label, step, total, Instant::now()));
        }
        SearchMsg::Done { seq, hits } if seq == self.search_gen => {
            self.search_win.busy = false;
            self.search_win.progress = None;
            match hits {
                Some(list) => { /* isi results, selected */ }
                None => { self.search_win.failed = true; /* clear */ }
            }
        }
        _ => {} // seq basi -> buang
    }
}
```

## Verifikasi

- Manual: cari lagu → label progres berganti sumber/variasi; tekan Stop → hasil
  basi tidak menimpa lagu aktif, `busy` berhenti.
- `cargo check`, `cargo test`, `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Risiko / yang belum dicek

- `search_cancel` dibaca antar sumber saja; satu HTTP yang lambat tetap menunggu
  sampai timeout global 5 dtk (`agent()`, lyrics.rs:576). Stop tidak instan kalau
  sumber sedang hang — bisa diterima, atau nanti tambah batas waktu per-sumber.
- Perubahan tipe channel menyentuh semua pemakai `search_tx`/`search_rx`; grep
  keduanya sebelum commit.
