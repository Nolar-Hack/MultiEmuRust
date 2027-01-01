//! Les échanges de Pokémon entre deux parties du joueur, sans second appareil.

use crate::config::write_atomic;
use companion::trade::{Cart, Team};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime};

/// Un jeu Pokémon de la bibliothèque, avec sa sauvegarde.
#[derive(Clone, PartialEq)]
pub struct Spot { pub name: String, source: String, system: &'static str, save: PathBuf }
pub struct Card { pub spot: Spot, pub generation: u8, pub team: Result<Team, &'static str> }

#[derive(Default)]
pub struct Trades {
    pub cards: Vec<Card>,
    /// Les jeux arrivent un à un : les lire prend un moment.
    reading: Option<Receiver<Card>>,
    /// Le dernier échange : chaque sauvegarde, avant et après.
    last: Option<[(PathBuf, Vec<u8>, Vec<u8>); 2]>,
    copies: PathBuf,
}

/// Le nom suffit à ne pas ouvrir toute la bibliothèque ; la cartouche dira si c'est bien un jeu connu.
pub fn maybe(system: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    matches!(system, "gb" | "gbc" | "gba") && (name.contains("pokemon") || name.contains("pokémon"))
}

impl Trades {
    pub fn new(copies: PathBuf) -> Self { Self { copies, ..Self::default() } }
    pub fn busy(&self) -> bool { self.reading.is_some() }
    pub fn can_undo(&self) -> bool { self.last.is_some() }

    /// Relit les équipes de tous les jeux qui ont une sauvegarde.
    pub fn read(&mut self, library: &crate::library::Library, saves: &Path) {
        let mut spots: Vec<Spot> = vec![];
        for s in library.shelves.iter() {
            for g in s.games.iter().filter(|g| maybe(s.system, &g.name)) {
                // Un dossier peut mêler Game Boy et Game Boy Color : la cartouche dira laquelle.
                let place = |id: &str| saves.join(id).join(format!("{}.srm", g.name));
                if ["gb", "gbc", "gba"].iter().any(|id| place(id).is_file()) { spots.push(Spot { name: g.name.clone(), source: g.source.clone(), system: s.system, save: saves.into() }) }
            }
        }
        self.cards.clear();
        let (send, list) = channel();
        self.reading = Some(list);
        std::thread::spawn(move || {
            let mut seen: Vec<PathBuf> = vec![];
            for mut spot in spots {
                let Ok(cart) = open(&spot) else { continue };
                spot.save = spot.save.join(cart.1.id).join(format!("{}.srm", spot.name));
                // Le même jeu rangé deux fois n'a qu'une partie.
                if seen.contains(&spot.save) { continue }
                seen.push(spot.save.clone());
                // Une version bricolée ou inconnue n'est pas montrée.
                let Some(generation) = companion::trade::generation(&cart) else { continue };
                let Ok(save) = std::fs::read(&spot.save) else { continue };
                let team = companion::trade::team(&cart, &save);
                if send.send(Card { spot, generation, team }).is_err() { return }
            }
        });
    }
    /// Vrai si la liste a changé.
    pub fn poll(&mut self) -> bool {
        let Some(r) = &self.reading else { return false };
        let before = self.cards.len();
        loop {
            match r.try_recv() {
                Ok(c) => self.cards.push(c),
                Err(std::sync::mpsc::TryRecvError::Empty) => return self.cards.len() != before,
                Err(_) => { self.reading = None; return true }
            }
        }
    }

    /// Échange deux Pokémon, chacun donné par son jeu et son rang. Rend ce qu'il faut en dire.
    pub fn swap(&mut self, a: (usize, usize), b: (usize, usize)) -> Result<String, String> {
        let (x, y) = (self.cards.get(a.0).ok_or("")?, self.cards.get(b.0).ok_or("")?);
        if x.spot.save == y.spot.save { return Err(crate::lang::tr("Choisissez deux jeux différents.").into_owned()) }
        let read = |s: &Spot| std::fs::read(&s.save).map_err(|e| format!("{} : {e}", s.name));
        let (one, two) = (read(&x.spot)?, read(&y.spot)?);
        let done = companion::trade::swap((&open(&x.spot)?, &one, a.1), (&open(&y.spot)?, &two, b.1)).map_err(|e| crate::lang::tr(e).into_owned())?;
        let name = |c: &Card, i: usize| c.team.as_ref().ok().and_then(|t| t.mons.get(i)).map_or(String::new(), |m| m.name.clone());
        let mut said = crate::lang::tr(&format!("{} échangé contre {}", name(x, a.1), name(y, b.1))).into_owned();
        for e in done.evolved.iter().flatten() { said += &format!("  ·  {} {e}", crate::lang::tr("Évolution :")) }
        let [after, other] = done.saves;
        let files = [(x.spot.save.clone(), one, after), (y.spot.save.clone(), two, other)];
        // Une copie de chaque sauvegarde d'abord : sans elle, on ne touche à rien.
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        for (path, before, _) in &files {
            let kept = self.copies.join(format!("{now} {}", path.file_name().unwrap_or_default().to_string_lossy()));
            write_atomic(&kept, before).map_err(|e| format!("{} : {e}", kept.display()))?;
        }
        replace(&files[0].0, &files[0].2)?;
        if let Err(e) = replace(&files[1].0, &files[1].2) {
            // Jamais un Pokémon en double ou perdu : l'autre partie revient comme elle était.
            replace(&files[0].0, &files[0].1)?;
            return Err(e);
        }
        self.last = Some(files);
        Ok(crate::lang::quote(&said))
    }

    /// Remet les deux parties d'avant le dernier échange, si aucune n'a été jouée depuis.
    pub fn undo(&mut self) -> Result<(), String> {
        let Some(files) = self.last.take() else { return Ok(()) };
        if files.iter().any(|(p, _, after)| std::fs::read(p).ok().as_ref() != Some(after)) {
            return Err(crate::lang::tr("Une des deux parties a été jouée depuis : rien n'est changé.").into_owned());
        }
        replace(&files[0].0, &files[0].1)?;
        replace(&files[1].0, &files[1].1).or_else(|e| replace(&files[0].0, &files[0].2).and(Err(e)))
    }
}

fn open(s: &Spot) -> Result<Cart, String> {
    #[cfg(target_os = "android")]
    if s.source.starts_with("content://") {
        let copy = crate::android::borrow(&s.source)?;
        let r = crate::game::cartridge(&copy, s.system);
        let _ = std::fs::remove_file(&copy);
        return r.map(|(system, rom)| Cart(rom, system));
    }
    crate::game::cartridge(Path::new(&s.source), s.system).map(|(system, rom)| Cart(rom, system))
}
/// Écrit une sauvegarde, datée après tout état gardé en quittant : le jeu repartira d'elle, et non de cet état.
fn replace(path: &Path, data: &[u8]) -> Result<(), String> {
    write_atomic(path, data).map_err(|e| format!("{} : {e}", path.display()))?;
    let later = SystemTime::now() + Duration::from_secs(12);
    std::fs::File::options().write(true).open(path).and_then(|f| f.set_modified(later)).map_err(|e| format!("{} : {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_gives_back_both_games_unless_played_since() {
        let d = std::env::temp_dir().join("multirust-echanges");
        let _ = std::fs::remove_dir_all(&d);
        let (a, b) = (d.join("a.srm"), d.join("b.srm"));
        let last = || Some([(a.clone(), vec![1], vec![2]), (b.clone(), vec![3], vec![4])]);
        let mut t = Trades { last: last(), ..Trades::new(d.join("copies")) };
        (replace(&a, &[2]).unwrap(), replace(&b, &[4]).unwrap());
        // Datée plus tard qu'un état gardé à l'instant.
        assert!(std::fs::metadata(&a).unwrap().modified().unwrap() > SystemTime::now() + Duration::from_secs(10));
        t.undo().unwrap();
        assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()), (vec![1], vec![3]));
        t.last = last();
        assert!(t.undo().is_err());
        assert_eq!(std::fs::read(&a).unwrap(), [1]);
        assert!(!t.can_undo());
        assert!(maybe("gba", "Pokemon - Version Emeraude (France)") && !maybe("psx", "Pokemon") && !maybe("gb", "Tetris"));
    }
}
