//! Les programmes des puces d'origine appartiennent à leurs fabricants : ils ne sont pas dans le dépôt.
//! Ceux posés dans `src/firmware/` sont pris ; sans eux tout se compile, et les jeux concernés disent ce qui manque.

use std::path::Path;

const FILES: [(&str, u64); 9] = [("ipl", 64), ("cx4", 3072), ("dsp1", 8192), ("dsp1b", 8192), ("dsp2", 8192), ("dsp3", 8192), ("dsp4", 8192), ("st010", 53248), ("st011", 53248)];

fn main() {
    let dir = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("src/firmware");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut out = String::new();
    for (name, size) in FILES {
        let file = dir.join(format!("{name}.rom"));
        let there = std::fs::metadata(&file).is_ok_and(|m| m.len() == size);
        let from = if there { format!("include_bytes!({file:?})") } else { "&[]".into() };
        out += &format!("pub static {}: &[u8] = {from};\n", name.to_uppercase());
        if !there { println!("cargo::warning=puce Super Nintendo absente : src/firmware/{name}.rom ({size} octets)") }
    }
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("firmware.rs"), out).unwrap();
}
