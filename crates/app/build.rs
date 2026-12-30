use std::process::Command;

/// Pour Windows, `libstdc++.a` seule dans un dossier cherché en premier : sans
/// la version DLL à côté, l'éditeur de liens la met dans l'exécutable.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("TARGET").as_deref() != Ok("x86_64-pc-windows-gnu") {
        return;
    }
    let out = Command::new("x86_64-w64-mingw32-g++").arg("-print-file-name=libstdc++.a").output();
    if let Ok(out) = out {
        let path = std::path::PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        let dir = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
        if path.is_absolute() && std::fs::copy(path, dir.join("libstdc++.a")).is_ok() {
            println!("cargo:rustc-link-search=native={}", dir.display());
        }
    }
}
