use std::process::Command;

/// Indique à rustc où MinGW range `libstdc++.a`.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("TARGET").as_deref() != Ok("x86_64-pc-windows-gnu") {
        return;
    }
    let out = Command::new("x86_64-w64-mingw32-g++").arg("-print-file-name=libstdc++.a").output();
    if let Ok(out) = out {
        let path = std::path::PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if let Some(dir) = path.parent().filter(|d| d.is_absolute()) {
            println!("cargo:rustc-link-search=native={}", dir.display());
        }
    }
}
