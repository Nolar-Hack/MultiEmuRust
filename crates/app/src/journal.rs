//! Ce que le joueur a fait, dans n'importe quel jeu, noté sans rien demander :
//! lieux vus, vies perdues, meilleur score.

use companion::{Icon, Status};
use std::collections::HashSet;
use std::path::PathBuf;

/// Au-delà, un jeu aux décors sans fin remplirait le fichier.
const MANY: usize = 5000;

#[derive(Default)]
pub struct Journal {
    path: PathBuf,
    places: HashSet<u64>,
    /// Lieux nouveaux et vies perdues depuis l'ouverture ; vies perdues en tout.
    pub fresh: usize,
    pub lost: (u32, u32),
    /// Meilleur score, et celui d'avant cette partie.
    pub best: u64,
    before: u64,
    told: bool,
    /// Valeur vue, et depuis combien d'images.
    place: Option<(u64, u32)>,
    score: Option<(u64, u32)>,
    lives: Option<(u32, u32)>,
    dirty: bool,
    pub story: crate::story::Story,
}

impl Journal {
    pub fn load(path: PathBuf) -> Self {
        let mut j = Self { story: crate::story::Story::load(path.with_added_extension("aventure")), path, ..Default::default() };
        for (k, v) in std::fs::read_to_string(&j.path).unwrap_or_default().lines().filter_map(|l| l.split_once('=')) {
            match k {
                "lieux" => j.places = v.split(' ').filter_map(|x| u64::from_str_radix(x, 16).ok()).collect(),
                "vies" => j.lost.1 = v.parse().unwrap_or(0),
                "score" => j.best = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        j.before = j.best;
        j
    }

    pub fn places(&self) -> usize {
        self.places.len()
    }

    /// La partie vient de faire un saut : rien n'a été gagné ni perdu.
    pub fn jumped(&mut self) {
        (self.place, self.score, self.lives) = (None, None, None);
        self.story.jumped();
    }

    /// À chaque image montrée. Rend le score s'il vient de battre celui des parties d'avant.
    pub fn watch(&mut self, tick: u32, second: u32, status: &Status, played: bool) -> Option<u64> {
        // Une démonstration joue toute seule : elle ne compte pas.
        if !played {
            return None;
        }
        self.story.watch(tick, second, status);
        /// Depuis combien d'images la valeur tient.
        fn held<T: PartialEq + Copy>(old: &mut Option<(T, u32)>, new: Option<T>, tick: u32) -> u32 {
            let Some(v) = new else { *old = None; return 0 };
            match old {
                Some((o, at)) if *o == v => tick.wrapping_sub(*at),
                _ => { *old = Some((v, tick)); 0 }
            }
        }
        let place = status.map.as_ref().map(|m| m.place);
        if held(&mut self.place, place, tick) >= second * 2 && self.places.len() < MANY && self.places.insert(place.unwrap()) {
            self.fresh += 1;
            self.dirty = true;
        }
        let lives = status.facts.iter().find(|f| f.icon == Icon::Life).and_then(|f| f.value.parse::<u32>().ok());
        if let (Some((a, at)), Some(b)) = (self.lives, lives) && b + 1 == a && tick.wrapping_sub(at) >= second {
            self.lost = (self.lost.0 + 1, self.lost.1 + 1);
            self.dirty = true;
        }
        held(&mut self.lives, lives, tick);
        let score = status.facts.iter().find(|f| f.label == "Score").and_then(|f| f.value.parse::<u64>().ok());
        // Un score qui tient deux secondes n'est pas un chiffre de passage.
        if held(&mut self.score, score, tick) >= second * 2 && score > Some(self.best) {
            self.best = score.unwrap();
            self.dirty = true;
            if self.before > 0 && !std::mem::replace(&mut self.told, true) {
                return score;
            }
        }
        None
    }

    pub fn save(&mut self) {
        self.story.save();
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let mut list: Vec<_> = self.places.iter().map(|p| format!("{p:x}")).collect();
        list.sort();
        let text = format!("score={}\nvies={}\nlieux={}\n", self.best, self.lost.1, list.join(" "));
        if let Err(e) = crate::config::write_atomic(&self.path, text.as_bytes()) {
            crate::log(&format!("journal : {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion::Fact;

    #[test]
    fn notes_records_and_lost_lives_once() {
        let dir = std::env::temp_dir().join(format!("multiemurust-journal-{}", std::process::id()));
        let status = |lives: u32, score: u32| Status { facts: vec![
            Fact { icon: Icon::Life, label: "Vies", value: lives.to_string() }, Fact { icon: Icon::Badge, label: "Score", value: score.to_string() },
        ], ..Default::default() };
        let mut tick = 0;
        let mut run = |j: &mut Journal, n: u32, s: &Status, played| (0..n).filter_map(|_| { tick += 1; j.watch(tick, 60, s, played) }).count();
        let mut j = Journal::load(dir.join("a.txt"));
        run(&mut j, 300, &status(3, 9000), false);
        assert_eq!((j.best, j.lost), (0, (0, 0)));
        assert_eq!(run(&mut j, 300, &status(3, 100), true) + run(&mut j, 300, &status(2, 100), true), 0);
        assert_eq!((j.best, j.lost), (100, (1, 1)));
        j.save();
        let mut j = Journal::load(dir.join("a.txt"));
        assert_eq!((j.best, j.lost), (100, (0, 1)));
        assert_eq!(run(&mut j, 300, &status(3, 250), true) + run(&mut j, 300, &status(3, 300), true), 1);
        // Un chargement n'est pas une mort.
        j.jumped();
        run(&mut j, 200, &status(2, 300), true);
        assert_eq!((j.best, j.lost.0), (300, 0));
        let _ = std::fs::remove_dir_all(dir);
    }
}
