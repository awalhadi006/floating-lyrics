# Plan: pemisahan file main.rs menjadi modul kecil (refactoring)

Status: menunggu setelah 9 task utama selesai. Tidak dikerjakan sekarang.

## Tujuan

`main.rs` monolitik (lebih dari 5.000 baris: UI overlay, menu, jendela cari, sinkron, editor, update). Pisah menjadi modul kecil agar lebih mudah debug dan dirawat.

## Modul target

| Modul baru | Dari `main.rs` |
|---|---|
| `ui_overlay.rs` | `lyrics_ui`, fungsi `draw_*`, render lirik |
| `ui_menu.rs` | semua `menu_row`, `context_menu`, tombol header/footer |
| `ui_search.rs` | `SearchWin`, `start_search`, jendela cari lagu |
| `ui_sync.rs` | `SyncWin`, `sync_window`, `save_sync` |
| `ui_editor.rs` | `EditorWin`, edit lirik |
| `update.rs` (sudah ada?) | cek & unduh pembaruan, jika belum terpisah |

## Langkah implementasi

1. Buat file baru di `src/ui_*.rs`, deklarasikan `mod ui_overlay;` dll di `main.rs`.
2. Pindahkan fungsi dan struct terkait satu per satu, bukan sekaligus.
3. Setiap pemindahan diikuti `cargo check` — jika gagal, perbaiki sebelum lanjut.
4. `main.rs` tinggal memanggil modul-modul tersebut, jadi pendek dan mudah dibaca.
5. Tidak mengubah perilaku aplikasi sama sekali (refactoring murni).

## Verifikasi

- `cargo check` setelah setiap modul dipindahkan.
- `cargo test` setelah semua selesai.
- Manual: semua fungsi lama masih bekerja (cari, sinkron, editor, menu).
- `cargo build --release --target-dir "D:\floating-lyrics\target"`.

## Estimasi

2–4 jam, tergantung seberapa banyak ketergantungan antar fungsi di `main.rs`.

## Risiko

- `main.rs` memiliki banyak state yang saling merujuk (`self.cfg`, `self.snap`, `self.search_win`, dll). Pemisahan butuh perencanaan boundary yang jelas agar tidak terjadi borrowing yang rumit.
- Jika terburu-buru, bisa membuat kode lebih sulit dibaca daripada sebelumnya. Kerjakan perlahan, satu modul sekaligus.
