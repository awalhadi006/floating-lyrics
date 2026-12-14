# AGENTS.md — Alur kerja Floating Lyrics

Instruksi ini berlaku untuk semua tugas di repo ini dan dijalankan tanpa perlu diminta ulang.

## Alur rilis

Perubahan kode dianggap selesai hanya setelah alur ini tuntas, kecuali user eksplisit bilang jangan push/rilis.

1. Mulai dari `main` terbaru, buat branch: `git switch -c <fix|feat|docs>/<ringkas>`.
2. Kerjakan perubahan, lalu verifikasi:
   - `cargo check`
   - `cargo test`
   - `cargo build --release --target-dir "D:\floating-lyrics\target"`
   - Uji visual untuk perubahan UI.
3. Commit dengan gaya repo: `feat:`, `fix:`, atau `docs:`, pesan bahasa Indonesia.
4. Merge fast-forward ke `main`, lalu push `main`.
5. Tentukan versi:
   - perbaikan / UX kecil tanpa fitur baru → patch (`v1.1.x`)
   - fitur atau perubahan perilaku → minor (`v1.x.0`)
   - breaking → major
   Config lama harus tetap kompatibel kecuali user minta sebaliknya.
6. Buat tag anotasi `vX.Y.Z`, push tag.
7. Buat GitHub Release dengan `gh release create`:
   - asset: `D:\floating-lyrics\target\release\floating-lyrics.exe` dengan label `FloatingLyrics-vX.Y.Z-windows-x64.exe`
   - judul: `Floating Lyrics vX.Y.Z`
   - catatan bahasa Indonesia, bagian: ringkasan, `### Unduh` (langkah unduh → putar lagu → jalankan), `### Yang baru`, `### Catatan` (Windows 10/11 64-bit, unsigned/SmartScreen, config lama tetap dipakai).
8. Hapus branch lokal dan remote setelah merge.
9. Jangan pernah force-push `main`.

## Pengecualian

- Perubahan hanya dokumentasi/instruksi/aset non-kode: commit + push, tanpa tag/release.
- Jangan push atau rilis kalau build/test gagal.
- Kalau user bilang "jangan push" atau "catat di branch dulu": berhenti setelah commit di branch.

## Build di mesin ini

- Repo utama: `D:\floating-lyrics`. Boleh bekerja di worktree OpenCode, tapi build release selalu memakai `--target-dir "D:\floating-lyrics\target"` supaya exe rilis ada di lokasi yang biasa dibuka user.
- Toolchain `stable-x86_64-pc-windows-gnu` butuh WinLibs di depan PATH, kalau tidak linker gagal dengan `-lmsvcrt`/`crt2.o`:
  `C:\Users\PONDOK\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin`
- Exe yang sedang berjalan mengunci file. Rename exe lama dulu (Windows mengizinkan rename exe yang berjalan) atau minta user menutupnya sebelum build.
