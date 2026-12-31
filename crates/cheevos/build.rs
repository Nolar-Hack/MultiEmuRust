//! Compile rcheevos, la bibliothèque officielle de RetroAchievements, et la petite couche qui la relie à Rust.

fn main() {
    let dir = std::path::Path::new("../../vendor/rcheevos");
    let mut b = cc::Build::new();
    b.include(dir.join("include")).include(dir.join("src")).define("RC_DISABLE_LUA", None).define("RC_HASH_NO_ENCRYPTED", None).define("RC_HASH_NO_ZIP", None).define("RC_NO_THREADS", None);
    for sub in ["src", "src/rapi", "src/rcheevos", "src/rhash"] {
        println!("cargo::rerun-if-changed={}", dir.join(sub).display());
        for f in std::fs::read_dir(dir.join(sub)).unwrap().flatten().map(|f| f.path()) {
            let name = f.file_name().unwrap().to_string_lossy().into_owned();
            // Le déchiffrement 3DS et les archives ne servent pas ici.
            if name.ends_with(".c") && !matches!(name.as_str(), "aes.c" | "hash_encrypted.c" | "hash_zip.c" | "rc_validate.c") { b.file(f); }
        }
    }
    println!("cargo::rerun-if-changed=src/lien.c");
    b.file("src/lien.c").warnings(false).compile("rcheevos");
}
