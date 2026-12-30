//! Repères posés par le joueur sur la carte du compagnon, un petit fichier par jeu.

use std::path::PathBuf;

/// Position en pixels du jeu, dans le lieu `place`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pin {
    pub place: u64,
    /// Rang dans `ui::dash::PINS`.
    pub kind: u8,
    pub x: i32,
    pub y: i32,
}

#[derive(Default)]
pub struct Pins {
    path: PathBuf,
    pub list: Vec<Pin>,
}

impl Pins {
    pub fn load(path: PathBuf) -> Self {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let list = text.lines().filter_map(|l| {
            let mut w = l.split_whitespace();
            let mut next = || w.next();
            Some(Pin { place: next()?.parse().ok()?, kind: next()?.parse().ok()?, x: next()?.parse().ok()?, y: next()?.parse().ok()? })
        }).collect();
        Self { path, list }
    }
    fn save(&self) -> Result<(), String> {
        let text: String = self.list.iter().map(|p| format!("{} {} {} {}\n", p.place, p.kind, p.x, p.y)).collect();
        crate::config::write_atomic(&self.path, text.as_bytes()).map_err(|e| format!("repères : {e}"))
    }
    pub fn add(&mut self, p: Pin) -> Result<(), String> {
        self.list.push(p);
        self.save()
    }
    pub fn remove(&mut self, p: Pin) -> Result<(), String> {
        self.list.retain(|q| *q != p);
        self.save()
    }
    pub fn clear(&mut self) -> Result<(), String> {
        if self.list.is_empty() {
            return Ok(());
        }
        self.list.clear();
        self.save()
    }
}

#[test]
fn pins_survive_a_restart() {
    let path = std::env::temp_dir().join(format!("multiemurust-reperes-{}.txt", std::process::id()));
    let mut a = Pins::load(path.clone());
    let (p, q) = (Pin { place: u64::MAX, kind: 2, x: -5, y: 900 }, Pin { place: 1, kind: 0, x: 3, y: 4 });
    a.add(p).unwrap();
    a.add(q).unwrap();
    assert_eq!(Pins::load(path.clone()).list, [p, q]);
    a.remove(p).unwrap();
    assert_eq!(Pins::load(path.clone()).list, [q]);
    std::fs::remove_file(path).unwrap();
}
