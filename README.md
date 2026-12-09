# Floating Lyrics

Overlay lirik tersinkron untuk lagu YouTube yang diputar di browser Chromium.
Membaca metadata dari SMTC Windows, mengambil lirik dari LRCLIB, menampilkannya
sebagai window transparan always-on-top bergaya mini-lyrics.

## Build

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

Binary ada di `target\release\floating-lyrics.exe`.

## Pakai

1. Putar lagu di YouTube (Chrome/Edge/Brave/Opera/Vivaldi).
2. Jalankan `floating-lyrics.exe`. Window muncul di kiri-bawah layar.
3. Geser lewat area kosong toolbar. Klik kanan untuk menu.

Toolbar: `⏮` prev, `▶/⏸` play-pause, `⏭` next, `⏩` maju 10 detik, `⟳` ambil
ulang lirik, `▲▼` offset ±100 ms, `A+/A-` ukuran font, `●` ganti warna,
`– □ ✕` minimize/maximize/close.

Menu klik kanan: Click-through, jumlah baris, reload lirik, cari di LRCLIB,
reset offset, sembunyikan sampai lagu berganti, quit.

## File

- Config: `%APPDATA%\floating-lyrics\config.json`
- Cache lirik: `%LOCALAPPDATA%\floating-lyrics\cache\*.lrc`

## Checklist uji manual

- [ ] Lagu YouTube diputar di Chrome → lirik muncul dan sinkron
- [ ] Ganti lagu → lirik ikut berganti
- [ ] Pause/resume → baris berhenti dan lanjut di posisi yang benar
- [ ] Seek di YouTube → lirik lompat ke posisi baru
- [ ] Tab browser di background → lirik tetap jalan
- [ ] Lagu tanpa lirik di LRCLIB → tampil `♪ judul — artis`
- [ ] Browser ditutup → tampil `♪`, tidak crash
- [ ] Offline → lirik dari cache kalau pernah diambil
- [ ] Drag toolbar menggeser window
- [ ] Tombol transport mengendalikan pemutaran
- [ ] `A+`/`A-`, `●`, 1 vs 2 baris berfungsi
- [ ] Click-through ON → klik di area lirik tembus ke aplikasi lain, toolbar
      masih bisa diklik untuk mematikannya
- [ ] Minimize / maximize / close
