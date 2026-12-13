use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.ico.o");
    // windres (mingw) mengompilasi resource; objeknya ditempel langsung ke
    // linker supaya bagian .rsrc ikut masuk (arsip statis akan dilewati ld).
    let ok = Command::new("windres")
        .args(["--input", "assets/app.rc", "--output-format=coff", "--output"])
        .arg(&out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        println!("cargo:rustc-link-arg={}", out.display());
    } else {
        println!("cargo:warning=windres gagal/tidak ada di PATH; exe tanpa ikon");
    }
}
