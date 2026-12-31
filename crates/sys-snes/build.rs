//! Les programmes des puces d'origine appartiennent à leurs fabricants : ils ne sont pas dans le dépôt.
//! Ceux posés dans `src/firmware/` sont pris ; sans eux tout se compile, et on les met dans le dossier des bios.
//! `SANS_PUCES=1` les laisse dehors même s'ils sont là : pour une version à partager.

use std::path::Path;

const FILES: [(&str, u64); 9] = [("ipl", 64), ("cx4", 3072), ("dsp1", 8192), ("dsp1b", 8192), ("dsp2", 8192), ("dsp3", 8192), ("dsp4", 8192), ("st010", 53248), ("st011", 53248)];

fn main() {
    let dir = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("src/firmware");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", dir.display());
    println!("cargo::rerun-if-env-changed=SANS_PUCES");
    let bare = std::env::var_os("SANS_PUCES").is_some();
    let mut out = String::from("static BUILT: [&[u8]; 9] = [");
    for (name, size) in FILES {
        let file = dir.join(format!("{name}.rom"));
        let there = !bare && std::fs::metadata(&file).is_ok_and(|m| m.len() == size);
        let from = if there { format!("include_bytes!({file:?})") } else { "&[]".into() };
        out += &format!("{from}, ");
    }
    out += "];\n";
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("firmware.rs"), out).unwrap();
}
