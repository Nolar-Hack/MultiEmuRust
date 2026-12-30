//! `secteur image.chd numéro [combien]` : montre le début de chaque secteur, et la liste des pistes.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut d = disc::Disc::open(vec![(a[1].clone(), Box::new(std::fs::File::open(&a[1]).unwrap()))]).unwrap();
    d.tracks.iter().for_each(|t| println!("{t:?}"));
    let from: i32 = a[2].parse().unwrap();
    for n in from..from + a.get(3).map_or(1, |n| n.parse().unwrap()) {
        let mut s = [0; disc::SECTOR];
        let ok = d.read(n, &mut s);
        println!("{n} {ok} {:02X?} {:02X?}", &s[12..24], &s[24..80]);
    }
}
