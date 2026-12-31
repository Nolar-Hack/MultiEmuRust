//! Ce que le joueur range à sa façon : l'ordre des rubriques et celui des
//! blocs de l'accueil.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum List { Tabs, Home }

/// Un changement demandé par le menu.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    /// Déplace une ligne : de cette place à cette autre.
    Move(List, usize, usize),
    /// Montre ou cache une ligne.
    Flip(List, usize),
    /// Comme au départ.
    Reset(List),
}

/// Onglets et blocs, dans l'ordre de départ.
pub const TABS: [&str; 7] = ["image", "son", "commandes", "partie", "compagnon", "console", "mes"];
pub const HOME: [&str; 4] = ["reprendre", "recents", "consoles", "favoris"];

#[derive(Clone, PartialEq, Debug)]
pub struct Item { pub id: String, pub on: bool }

pub struct Mine { path: PathBuf, tabs: Vec<Item>, home: Vec<Item> }

fn start(l: List) -> Vec<Item> {
    let ids: &[&str] = match l { List::Tabs => &TABS, List::Home => &HOME };
    ids.iter().map(|i| Item { id: i.to_string(), on: true }).collect()
}

const NAMES: [(List, &str); 2] = [(List::Tabs, "rubrique"), (List::Home, "accueil")];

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
            // Une version plus récente peut avoir d'autres lignes, une plus ancienne en avoir moins.
            let all = start(l);
            list.retain(|i| all.iter().any(|a| a.id == i.id));
            for (at, a) in all.into_iter().enumerate() {
                if !list.iter().any(|i| i.id == a.id) { list.insert(at.min(list.len()), a) }
            }
            list
        };
        Self { tabs: read(List::Tabs), home: read(List::Home), path }
    }

    pub fn list(&self, l: List) -> &[Item] {
        match l { List::Tabs => &self.tabs, List::Home => &self.home }
    }
    fn edit(&mut self, l: List) -> &mut Vec<Item> {
        match l { List::Tabs => &mut self.tabs, List::Home => &mut self.home }
    }
    pub fn changed(&self, l: List) -> bool {
        self.list(l) != start(l)
    }

    pub fn apply(&mut self, d: Do) -> Result<(), String> {
        match d {
            Do::Move(l, from, to) => {
                let list = self.edit(l);
                if from.max(to) < list.len() {
                    let x = list.remove(from);
                    list.insert(to, x);
                }
            }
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
        assert!(!m.changed(List::Tabs));
        for d in [Do::Move(List::Tabs, 0, 2), Do::Flip(List::Home, 1)] {
            m.apply(d).unwrap();
        }
        let m = Mine::load(path.clone());
        assert_eq!(m.list(List::Tabs)[2].id, "image");
        assert_eq!(m.list(List::Home)[1], Item { id: "recents".into(), on: false });
        // Une ligne inconnue disparaît, une ligne absente revient à sa place.
        std::fs::write(&path, "accueil consoles 1\naccueil machin 1\n").unwrap();
        let m = Mine::load(path.clone());
        assert_eq!(m.list(List::Home).iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["reprendre", "recents", "consoles", "favoris"]);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
