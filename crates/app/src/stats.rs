//! Le bilan : combien de temps on a joué, à quoi, quel jour, et les jeux finis.

use crate::config::write_atomic;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Jour écrit 20261231. Un mois est le même nombre sans le jour : 202612.
type Day = u32;
/// Console et jeu.
type Game = (String, String);

#[derive(Default)]
pub struct Stats {
    dir: PathBuf,
    /// Secondes de chaque jeu, jour par jour.
    days: BTreeMap<(Day, Game), f64>,
    done: BTreeMap<Game, Day>,
    /// Temps de chaque jeu depuis le début : il était compté avant que les jours le soient.
    all: BTreeMap<Game, f64>,
    dirty: bool,
}

/// Ce qu'on montre d'un mois, ou de toujours.
#[derive(Default, Debug, PartialEq)]
pub struct Sum {
    pub seconds: f64,
    /// Secondes de chaque jour du mois ; vide pour « depuis le début ».
    pub days: Vec<f64>,
    /// Les plus joués d'abord.
    pub systems: Vec<(String, f64)>,
    pub games: Vec<(Game, f64)>,
    pub done: usize,
}

/// En dessous, on a seulement essayé le jeu.
const LEAST: f64 = 60.0;

fn length(month: u32) -> usize {
    let (y, m) = (month / 100, month % 100);
    match m { 2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29, 2 => 28, 4 | 6 | 9 | 11 => 30, _ => 31 }
}

impl Stats {
    pub fn load(dir: PathBuf) -> Self {
        let read = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap_or_default();
        let days = read("jours.txt").lines().filter_map(|l| {
            let mut w = l.splitn(4, '\t');
            let (day, s, sys, name) = (w.next()?.parse().ok()?, w.next()?.parse::<f64>().ok()?, w.next()?, w.next()?);
            Some(((day, (sys.into(), name.into())), s))
        }).collect();
        let done = read("finis.txt").lines().filter_map(|l| {
            let mut w = l.splitn(3, '\t');
            let (day, sys, name) = (w.next()?.parse().ok()?, w.next()?, w.next()?);
            Some(((sys.into(), name.into()), day))
        }).collect();
        let mut s = Self { dir, days, done, ..Default::default() };
        s.refresh();
        s
    }

    /// Relit le temps total de chaque jeu.
    pub fn refresh(&mut self) {
        let list = |p: &Path| std::fs::read_dir(p).into_iter().flatten().flatten().map(|f| f.path());
        self.all = list(&self.dir).filter(|p| p.is_dir()).flat_map(|d| {
            let sys = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
            list(&d).filter(|p| p.extension().is_some_and(|e| e == "txt")).filter_map(|p| {
                let s = std::fs::read_to_string(&p).ok()?.trim().parse().ok()?;
                Some(((sys.clone(), p.file_stem()?.to_string_lossy().into_owned()), s))
            }).collect::<Vec<_>>()
        }).collect();
    }

    pub fn add(&mut self, day: Day, system: &str, name: &str, seconds: f64) {
        *self.days.entry((day, (system.into(), name.into()))).or_default() += seconds;
        self.dirty = true;
    }
    pub fn save(&mut self) {
        if !std::mem::take(&mut self.dirty) { return }
        let text: String = self.days.iter().filter(|d| *d.1 >= 1.0).map(|((d, (s, n)), t)| format!("{d}\t{}\t{s}\t{n}\n", *t as u64)).collect();
        if let Err(e) = write_atomic(&self.dir.join("jours.txt"), text.as_bytes()) { crate::log(&format!("bilan : {e}")) }
    }

    pub fn is_done(&self, system: &str, name: &str) -> bool { self.done.contains_key(&(system.to_string(), name.to_string())) }
    /// Marque un jeu comme fini, ou l'oublie. Rend ce qu'il est devenu.
    pub fn flip(&mut self, day: Day, system: &str, name: &str) -> Result<bool, String> {
        let key = (system.to_string(), name.to_string());
        let on = self.done.remove(&key).is_none();
        if on { self.done.insert(key, day); }
        let text: String = self.done.iter().map(|((s, n), d)| format!("{d}\t{s}\t{n}\n")).collect();
        write_atomic(&self.dir.join("finis.txt"), text.as_bytes()).map_err(|e| format!("jeux finis : {e}"))?;
        Ok(on)
    }

    /// Les mois où il s'est passé quelque chose, et celui-ci, du plus ancien au plus récent.
    pub fn months(&self, today: Day) -> Vec<u32> {
        let mut m: Vec<u32> = self.days.keys().map(|k| k.0).chain(self.done.values().copied()).chain([today]).map(|d| d / 100).collect();
        m.sort();
        m.dedup();
        m
    }

    /// `month` : `None` pour tout depuis le début.
    pub fn sum(&self, month: Option<u32>) -> Sum {
        let mut out = Sum { days: month.map_or(vec![], |m| vec![0.0; length(m)]), ..Default::default() };
        let mut games: BTreeMap<Game, f64> = BTreeMap::new();
        match month {
            None => games.clone_from(&self.all),
            Some(m) => for ((d, g), s) in self.days.range((m * 100, Default::default())..((m + 1) * 100, Default::default())) {
                *games.entry(g.clone()).or_default() += s;
                if let Some(x) = out.days.get_mut((d % 100) as usize - 1) { *x += s }
            },
        }
        let mut systems: BTreeMap<&str, f64> = BTreeMap::new();
        for ((sys, _), s) in &games {
            out.seconds += s;
            *systems.entry(sys).or_default() += s;
        }
        out.systems = systems.into_iter().filter(|s| s.1 >= LEAST).map(|(n, s)| (n.to_string(), s)).collect();
        // Un jeu fini compte, même s'il a été fini ailleurs.
        for (g, d) in &self.done {
            if month.is_none_or(|m| m == d / 100) {
                out.done += 1;
                games.entry(g.clone()).or_default();
            }
        }
        out.games = games.into_iter().filter(|(g, s)| *s >= LEAST || self.done.contains_key(g)).collect();
        out.systems.sort_by(|a, b| b.1.total_cmp(&a.1));
        out.games.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_adds_up_and_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("multiemurust-bilan-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("gb")).unwrap();
        std::fs::write(dir.join("gb/Tetris.txt"), "7200").unwrap();
        std::fs::write(dir.join("gb/Tetris.journal"), "x").unwrap();
        let mut s = Stats::load(dir.clone());
        s.add(20261130, "gb", "Tetris", 500.0);
        s.add(20261201, "gb", "Tetris", 100.0);
        s.add(20261231, "gb", "Tetris", 200.0);
        s.add(20261231, "snes", "Chrono Trigger", 1000.0);
        s.add(20261231, "snes", "Essai", 5.0);
        assert_eq!(s.flip(20261231, "snes", "Chrono Trigger"), Ok(true));
        s.save();
        let s = Stats::load(dir.clone());
        let m = s.sum(Some(202612));
        assert_eq!((m.seconds, m.days.len(), m.days[0], m.days[30], m.done), (1305.0, 31, 100.0, 1205.0, 1));
        assert_eq!(m.systems, [("snes".to_string(), 1005.0), ("gb".to_string(), 300.0)]);
        // Un simple essai n'est pas un jeu joué.
        assert_eq!(m.games.iter().map(|g| g.0.1.as_str()).collect::<Vec<_>>(), ["Chrono Trigger", "Tetris"]);
        assert_eq!(s.months(20270102), [202611, 202612, 202701]);
        let all = s.sum(None);
        assert_eq!((all.seconds, all.games.len(), all.days.len()), (7200.0, 2, 0));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn february_knows_its_length() {
        assert_eq!([202602, 202802, 210002, 200002, 202604].map(length), [28, 29, 28, 29, 30]);
    }
}
