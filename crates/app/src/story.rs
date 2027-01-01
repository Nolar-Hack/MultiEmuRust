//! L'aventure du joueur, écrite toute seule : niveaux gagnés, objets trouvés, compagnons,
//! lieux découverts. Au retour, elle rappelle où l'on en était.

use companion::Status;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const MANY: usize = 1500;
/// Plus de nouveautés que cela d'un coup : le jeu vient de charger une partie.
const BURST: usize = 5;
/// Deux parties séparées de moins que cela n'en font qu'une.
const BREAK: u64 = 2 * 3600;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What { Level, Friend, Thing, Arm, Place, Catch }
const KINDS: [(What, &str); 6] = [(What::Level, "niveau"), (What::Friend, "ami"), (What::Thing, "objet"), (What::Arm, "arme"), (What::Place, "lieu"), (What::Catch, "capture")];

#[derive(Clone, PartialEq, Debug)]
pub struct Event {
    /// Secondes depuis 1970.
    pub at: u64,
    pub what: What,
    pub name: String,
    /// Nom écrit par le jeu : il reste dans sa langue.
    pub quoted: bool,
    /// Rayon d'un objet, niveau atteint.
    pub detail: String,
}

/// Le lieu et l'équipe, avec leur niveau.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Here {
    pub place: String,
    pub team: Vec<(String, u8)>,
}

#[derive(Default)]
pub struct Story {
    path: PathBuf,
    /// Du plus ancien au plus récent.
    pub events: Vec<Event>,
    known: HashSet<String>,
    levels: HashMap<String, u8>,
    /// Nouveautés vues, et depuis quelle image : une lecture de passage ne compte pas.
    waiting: HashMap<String, u32>,
    /// Le prochain relevé dit seulement ce qu'on a déjà.
    settling: bool,
    /// Ce jeu montre une équipe : sans elle, la partie n'est pas commencée.
    party: bool,
    /// Où l'on en est, et où l'on en était à l'ouverture.
    here: Here,
    pub then: Here,
    last: u32,
    /// Ouverture du jeu.
    opened: u64,
    dirty: bool,
}

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

pub fn since(at: u64) -> u64 { now().saturating_sub(at) }

impl Story {
    pub fn load(path: PathBuf) -> Self {
        let mut s = Self { path, settling: true, opened: now(), ..Default::default() };
        for l in std::fs::read_to_string(&s.path).unwrap_or_default().lines() {
            let p: Vec<&str> = l.split('\t').collect();
            match p[..] {
                ["connu", k] => { s.known.insert(k.into()); }
                ["niveau", n, l] => if let Ok(l) = l.parse() { s.levels.insert(n.into(), l); },
                ["ici", p] => s.then.place = p.into(),
                ["equipe", n, l] => s.then.team.push((n.into(), l.parse().unwrap_or(0))),
                ["fait", at, what, quoted, name, detail] => if let (Ok(at), Some(k)) = (at.parse(), KINDS.iter().find(|k| k.1 == what)) {
                    s.events.push(Event { at, what: k.0, name: name.into(), quoted: quoted == "1", detail: detail.into() });
                },
                _ => {}
            }
        }
        s.party = !s.levels.is_empty();
        s.here = s.then.clone();
        s
    }

    /// La partie vient de faire un saut : ce qu'elle contient n'a pas été gagné à l'instant.
    pub fn jumped(&mut self) {
        self.waiting.clear();
        self.settling = true;
    }

    /// Une nouvelle partie : tout est à redécouvrir.
    pub fn restart(&mut self) {
        *self = Self { path: std::mem::take(&mut self.path), settling: true, opened: now(), last: self.last, dirty: true, ..Default::default() };
    }

    /// Un relevé par seconde suffit.
    pub fn watch(&mut self, tick: u32, second: u32, s: &Status) {
        if tick.wrapping_sub(self.last) < second { return }
        self.last = tick;
        self.party |= !s.team.is_empty();
        if self.party && s.team.is_empty() { return self.jumped() }
        let clean = |t: &str| t.replace(['\t', '\n'], " ").trim().to_string();

        // Ce qu'on voit, avec la clé qui le reconnaît.
        let mut seen: Vec<(String, Event)> = vec![];
        let at = now();
        let event = |what, name: &str, quoted, detail: &str| Event { at, what, name: clean(name), quoted, detail: detail.into() };
        for (shelf, t) in s.stock.iter().flat_map(|x| x.things.iter().filter(|t| t.have).map(move |t| (x, t))) {
            let what = if shelf.title == "Armes" { What::Arm } else { What::Thing };
            seen.push((format!("o:{}", clean(&t.name)), event(what, &t.name, t.quoted, shelf.title)));
        }
        for m in s.team.iter().filter(|m| m.hero.is_some()) {
            seen.push((format!("a:{}", clean(&m.name)), event(What::Friend, &m.name, true, "")));
        }
        for e in s.dex.iter().filter(|e| e.caught) {
            seen.push((format!("c:{}", e.number), event(What::Catch, &e.name, true, "")));
        }
        let mut here = Here { place: String::new(), team: s.team.iter().map(|m| (clean(&m.name), m.level)).collect() };
        // « Lieu 3 » est un nom de secours : il ne dirait rien.
        if let Some(m) = s.map.as_ref().filter(|m| !m.title.is_empty() && !m.title.starts_with("Lieu ")) {
            here.place = clean(&m.title);
            seen.push((format!("l:{}", clean(&m.title)), event(What::Place, &m.title, false, "")));
        }
        // Une lecture sans lieu, le temps d'un combat, ne fait pas oublier le dernier.
        if here.place.is_empty() { here.place.clone_from(&self.here.place) }
        if here != self.here { (self.here, self.dirty) = (here, true) }
        seen.retain(|(k, e)| !e.name.is_empty() && !self.known.contains(k));
        for m in &s.team {
            if m.level > 0 && self.levels.get(&clean(&m.name)).is_none_or(|l| m.level > *l) {
                seen.push((format!("n:{}:{}", clean(&m.name), m.level), event(What::Level, &m.name, true, &m.level.to_string())));
            }
        }
        // Deux fois le même nom, dans deux rayons ou dans l'équipe : une seule nouvelle.
        let mut keys = HashSet::new();
        seen.retain(|(k, _)| keys.insert(k.clone()));
        self.waiting.retain(|k, _| keys.contains(k));
        for k in &keys { self.waiting.entry(k.clone()).or_insert(tick); }
        seen.retain(|(k, _)| tick.wrapping_sub(self.waiting[k]) >= second * 3);
        // Ce qui est porté est connu, même jamais vu dans le sac.
        for (_, name) in s.team.iter().filter_map(|m| m.hero.as_ref()).flat_map(|h| &h.worn) {
            if self.known.len() < MANY * 3 && !name.is_empty() && self.known.insert(format!("o:{}", clean(name))) { self.dirty = true }
        }
        if seen.is_empty() {
            // Rien en attente : le jeu a fini de se mettre en place.
            if self.waiting.is_empty() { self.settling = false }
            return;
        }
        let quiet = self.settling || seen.iter().filter(|s| s.1.what != What::Level).count() > BURST;
        self.settling = false;
        self.dirty = true;
        for (k, e) in seen {
            self.waiting.remove(&k);
            if e.what == What::Level {
                let level: u8 = e.detail.parse().unwrap_or(0);
                // Un premier niveau, ou un bond, vient d'une partie chargée.
                let up = self.levels.insert(e.name.clone(), level).is_some_and(|old| level - old <= 10);
                if quiet || !up { continue }
                // Plusieurs niveaux de suite : le dernier suffit.
                if let Some(l) = self.events.last_mut().filter(|l| l.what == What::Level && l.name == e.name && l.at >= self.opened) {
                    *l = e;
                    continue;
                }
            } else {
                if self.known.len() < MANY * 3 { self.known.insert(k); }
                if quiet { continue }
            }
            self.events.push(e);
        }
        if self.events.len() > MANY { self.events.drain(..self.events.len() - MANY); }
    }

    /// Les parties, de la plus récente à la plus ancienne ; leurs faits aussi.
    pub fn parts(&self) -> Vec<Vec<&Event>> {
        let mut all: Vec<Vec<&Event>> = vec![];
        for e in self.events.iter().rev() {
            match all.last_mut() {
                Some(p) if p.last().is_some_and(|l| l.at.saturating_sub(e.at) < BREAK) => p.push(e),
                _ => all.push(vec![e]),
            }
        }
        all
    }

    /// La partie d'avant, si elle date assez pour qu'on l'ait oubliée.
    pub fn before(&self) -> Option<Vec<&Event>> {
        let p = self.parts().into_iter().find(|p| p[0].at < self.opened)?;
        (self.opened - p[0].at >= BREAK).then_some(p)
    }

    pub fn save(&mut self) {
        if !std::mem::take(&mut self.dirty) { return }
        let mut known: Vec<_> = self.known.iter().map(|k| format!("connu\t{k}\n")).collect();
        known.extend(self.levels.iter().map(|(n, l)| format!("niveau\t{n}\t{l}\n")));
        known.sort();
        if !self.here.place.is_empty() { known.push(format!("ici\t{}\n", self.here.place)) }
        known.extend(self.here.team.iter().map(|(n, l)| format!("equipe\t{n}\t{l}\n")));
        let facts = self.events.iter().map(|e| {
            let kind = KINDS.iter().find(|k| k.0 == e.what).unwrap().1;
            format!("fait\t{}\t{kind}\t{}\t{}\t{}\n", e.at, e.quoted as u8, e.name, e.detail)
        });
        let text: String = known.into_iter().chain(facts).collect();
        if let Err(e) = crate::config::write_atomic(&self.path, text.as_bytes()) {
            crate::log(&format!("aventure : {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion::{Hero, Icon, Monster, Shelf, Thing};

    fn hero(name: &str, level: u8) -> Monster {
        Monster { name: name.into(), species: name.into(), level, hp: 9, hp_max: 9, status: None, types: vec![], moves: vec![], picture: None, weak: vec![], secret: None, hero: Some(Hero::default()) }
    }
    fn game(team: &[(&str, u8)], bag: &[&str]) -> Status {
        let things = bag.iter().map(|n| Thing { quoted: true, ..Thing::found(n, true) }).collect();
        Status { team: team.iter().map(|t| hero(t.0, t.1)).collect(), stock: vec![Shelf { title: "Objets", icon: Icon::Flask, things }].into(), ..Default::default() }
    }

    #[test]
    fn writes_what_was_won_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("multiemurust-aventure-{}", std::process::id()));
        let mut tick = 0;
        let mut run = |s: &mut Story, seconds: u32, g: &Status| for _ in 0..seconds * 60 { tick += 1; s.watch(tick, 60, g) };
        let mut s = Story::load(dir.join("a"));
        // La partie ouverte contient déjà des choses : rien de neuf.
        run(&mut s, 8, &game(&[("Zidane", 10)], &["Potion"]));
        assert_eq!(s.events, []);
        run(&mut s, 1, &game(&[("Zidane", 10)], &["Potion", "Erreur"]));
        run(&mut s, 8, &game(&[("Zidane", 11), ("Vivi", 9)], &["Potion", "Éther"]));
        run(&mut s, 8, &game(&[("Zidane", 12), ("Vivi", 9)], &["Potion", "Éther"]));
        run(&mut s, 8, &game(&[("Zidane", 12), ("Vivi", 9)], &["Éther"]));
        run(&mut s, 8, &game(&[("Zidane", 12), ("Vivi", 9)], &["Potion", "Éther"]));
        let told: Vec<_> = s.events.iter().map(|e| (e.what, e.name.as_str(), e.detail.as_str())).collect();
        assert_eq!(told, [(What::Thing, "Éther", "Objets"), (What::Friend, "Vivi", ""), (What::Level, "Zidane", "12")]);
        // Un état chargé, puis une partie chargée par le jeu lui-même.
        s.jumped();
        run(&mut s, 8, &game(&[("Zidane", 15)], &["Potion", "Tente"]));
        run(&mut s, 8, &game(&[], &[]));
        run(&mut s, 8, &game(&[("Zidane", 30)], &["A", "B", "C"]));
        run(&mut s, 8, &game(&[("Zidane", 30)], &["D", "E", "F", "G", "H", "I"]));
        assert_eq!(s.events.len(), 3);
        s.save();
        let mut s = Story::load(dir.join("a"));
        assert_eq!(s.events.len(), 3);
        assert!(s.before().is_none());
        s.opened += BREAK + 60;
        assert_eq!(s.before().unwrap()[0].name, "Zidane");
        // L'équipe du dernier relevé attend au retour.
        assert_eq!(s.then.team, [("Zidane".to_string(), 30)]);
        s.restart();
        s.save();
        assert_eq!((Story::load(dir.join("a")).events.len(), s.known.len()), (0, 0));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
