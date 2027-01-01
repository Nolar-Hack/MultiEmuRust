//! Recopie les données d'un disque : `lire jeu.chd sortie.img`, 2 048 octets par secteur.
use std::io::Write;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut d = disc::Disc::open(vec![("jeu.chd".into(), Box::new(std::fs::File::open(&a[1]).unwrap()))]).unwrap();
    let mut out = std::io::BufWriter::new(std::fs::File::create(&a[2]).unwrap());
    let end = d.end();
    for at in (0..end).step_by(512) {
        let n = (end - at).min(512);
        match d.file(&format!("@{at}+{}", n * 2048)) { Some(b) => { out.write_all(&b).unwrap(); out.write_all(&vec![0; n as usize * 2048 - b.len()]).unwrap() } None => out.write_all(&vec![0; n as usize * 2048]).unwrap() }
    }
}
