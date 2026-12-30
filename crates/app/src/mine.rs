//! Ce que le joueur range à sa façon : ses réglages préférés, l'ordre des
//! rubriques et celui des blocs de l'accueil.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum List { Pins, Tabs, Home }

/// Un changement demandé par le menu.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    /// Ajoute ce réglage aux préférés, ou l'enlève.
    Pin(&'static str),
    /// Déplace une ligne : de cette place à cette autre.
    Move(List, usize, usize),
    /// Montre ou cache une ligne.
    Flip(List, usize),
    /// Comme au départ.
    Reset(List),
}

/// Rubriques et blocs, dans l'ordre de départ.
pub const TABS: [&str; 8] = ["mes", "image", "son", "commandes", "vitesse", "sauvegardes", "compagnon", "console"];
pub const HOME: [&str; 4] = ["reprendre", "recents", "consoles", "favoris"];
const PINS: [&str; 6] = ["video.scale", "bezel.mode", "audio.volume", "emu.fast_speed", "emu.rewind", "ui.color"];

#[derive(Clone, PartialEq, Debug)]
pub struct Item { pub id: String, pub on: bool }

pub struct Mine { path: PathBuf, pins: Vec<Item>, tabs: Vec<Item>, home: Vec<Item> }

fn start(l: List) -> Vec<Item> {
    let ids: &[&str] = match l { List::Pins => &PINS, List::Tabs => &TABS, List::Home => &HOME };
    ids.iter().map(|i| Item { id: i.to_string(), on: true }).collect()
}

const NAMES: [(List, &str); 3] = [(List::Pins, "reglage"), (List::Tabs, "rubrique"), (List::Home, "accueil")];

impl Mine {
    pub fn load(path: PathBuf) -> Self {
        let text = std::fs::read_to_string(&path).ok();
        let read = |l: List| {
            let Some(text) = &text else { return start(l) };
            let word = NAMES.iter().find(|n| n.0 == l).map_or("", |n| n.1);
            let mut list: Vec<Item> = vec![];
            for line in text.lines() {
                let mut w = line.split_whitespace();
                if w.next() == Some(word) && let (Some(id), Some(on)) = (w.next(), w.next()) && !list.iter().any(|i| i.id == id) {
                    list.push(Item { id: id.into(), on: on == "1" });
                }
            }
            if l != List::Pins {
                // Une version plus récente peut avoir d'autres lignes, une plus ancienne en avoir moins.
                let all = start(l);
                list.retain(|i| all.iter().any(|a| a.id == i.id));
                for (at, a) in all.into_iter().enumerate() {
                    if !list.iter().any(|i| i.id == a.id) { list.insert(at.min(list.len()), a) }
                }
            }
            list
        };
        Self { pins: read(List::Pins), tabs: read(List::Tabs), home: read(List::Home), path }
    }

    pub fn list(&self, l: List) -> &[Item] {
        match l { List::Pins => &self.pins, List::Tabs => &self.tabs, List::Home => &self.home }
    }
    fn edit(&mut self, l: List) -> &mut Vec<Item> {
        match l { List::Pins => &mut self.pins, List::Tabs => &mut self.tabs, List::Home => &mut self.home }
    }
    pub fn pinned(&self, key: &str) -> bool {
        self.pins.iter().any(|i| i.id == key)
    }
    pub fn changed(&self, l: List) -> bool {
        self.list(l) != start(l)
    }

    pub fn apply(&mut self, d: Do) -> Result<(), String> {
        match d {
            Do::Pin(key) => if self.pinned(key) { self.pins.retain(|i| i.id != key) } else { self.pins.push(Item { id: key.into(), on: true }) },
            Do::Move(l, from, to) => {
                let list = self.edit(l);
                if from.max(to) < list.len() {
                    let x = list.remove(from);
                    list.insert(to, x);
                }
            }
            // Un réglage préféré n'est pas caché : il quitte la liste.
            Do::Flip(List::Pins, i) => if i < self.pins.len() { self.pins.remove(i); },
            Do::Flip(l, i) => if let Some(x) = self.edit(l).get_mut(i) { x.on = !x.on },
            Do::Reset(l) => *self.edit(l) = start(l),
        }
        let text: String = NAMES.iter().flat_map(|(l, word)| self.list(*l).iter().map(move |i| format!("{word} {} {}\n", i.id, i.on as u8))).collect();
        crate::config::write_atomic(&self.path, text.as_bytes()).map_err(|e| format!("vos rangements : {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_player_arranged_is_kept() {
        let dir = std::env::temp_dir().join(format!("multiemurust-mine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a-ma-facon.txt");
        let mut m = Mine::load(path.clone());
        assert!(!m.changed(List::Tabs) && m.pinned("audio.volume"));
        for d in [Do::Pin("video.zoom"), Do::Pin("audio.volume"), Do::Move(List::Tabs, 0, 2), Do::Flip(List::Home, 1)] {
            m.apply(d).unwrap();
        }
        let m = Mine::load(path.clone());
        assert!(m.pinned("video.zoom") && !m.pinned("audio.volume"));
        assert_eq!(m.list(List::Tabs)[2].id, "mes");
        assert_eq!(m.list(List::Home)[1], Item { id: "recents".into(), on: false });
        // Une ligne inconnue disparaît, une ligne absente revient à sa place.
        std::fs::write(&path, "accueil consoles 1\naccueil machin 1\n").unwrap();
        let mut m = Mine::load(path.clone());
        assert_eq!(m.list(List::Home).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["reprendre", "recents", "consoles", "favoris"]);
        // Tout enlever des préférés est un choix comme un autre.
        assert!(m.list(List::Pins).is_empty());
        m.apply(Do::Reset(List::Pins)).unwrap();
        assert!(!m.changed(List::Pins));
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn preferred_settings_exist() {
        assert!(PINS.iter().all(|p| crate::options::OPTIONS.iter().any(|d| d.key == *p)));
    }
}
