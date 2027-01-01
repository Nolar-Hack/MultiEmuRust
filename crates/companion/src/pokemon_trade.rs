//! Échanges, première et seconde générations.
use super::*;
use crate::trade::{EGG, MAIL, Mon, NO_SAVE, STRANGER, Team};

/// Où sont les choses dans la sauvegarde des versions occidentales.
struct Layout { owner: usize, team: usize, owned: usize, seen: usize, sum: (usize, usize) }

/// Un Pokémon sorti d'une équipe : sa fiche, le nom de son dresseur, le sien.
pub(crate) struct Packet { sheet: Vec<u8>, owner: [u8; 11], name: [u8; 11] }

pub(crate) struct Side<'a> { gb: Gb<'a>, own: Pokemon, at: Layout }

/// Force à un niveau donné : celle de l'espèce, ce qui est né avec lui, ce que les combats ont apporté.
fn force(base: u8, own: u8, fought: u16, level: u8, hp: bool) -> u16 {
    let root = (0..255u32).find(|r| r * r >= fought as u32).unwrap_or(255);
    let v = ((base as u32 + own as u32) * 2 + root / 4) * level as u32 / 100;
    (v + if hp { level as u32 + 10 } else { 5 }).min(999) as u16
}

fn big(s: &[u8], a: usize) -> u16 { u16::from_be_bytes([s[a], s[a + 1]]) }

impl<'a> Side<'a> {
    /// Vie, attaque, défense, vitesse, spécial de cette fiche si elle était de l'espèce `id` ;
    /// la seconde génération compte le spécial deux fois.
    fn forces(&self, s: &[u8], id: u8) -> Vec<u16> {
        let (fought, born, n) = if self.own.game.second { (11, 21, 6) } else { (17, 27, 5) };
        let own = [s[born] >> 4, s[born] & 15, s[born + 1] >> 4, s[born + 1] & 15];
        let life = own.iter().fold(0, |a, v| a << 1 | v & 1);
        let (bank, at) = self.own.stats(self.gb, id);
        (0..n).map(|k| force(self.gb.rom(bank, at + 1 + k as u16), if k == 0 { life } else { own[k.min(4) - 1] }, big(s, fought + 2 * k.min(4)), self.level(s), k == 0)).collect()
    }
    /// Pour les essais : forces écrites par le jeu, puis les nôtres ; et une fiche changée d'espèce.
    #[cfg(test)]
    pub(crate) fn proof(&self, save: &[u8], i: usize) -> (Vec<u16>, Vec<u16>) {
        let s = &save[self.places(i)[0]..];
        let (at, n) = if self.own.game.second { (36, 6) } else { (34, 5) };
        ((0..n).map(|k| big(s, at + 2 * k)).collect(), self.forces(s, s[0]))
    }
    #[cfg(test)]
    pub(crate) fn turn(&self, save: &mut [u8], i: usize, id: u8, held: u8) {
        let [at, _, name] = self.places(i);
        save[at] = id;
        save[self.at.team + 1 + i] = id;
        if self.own.game.second { save[at + 1] = held }
        let (bank, from) = self.own.game.species;
        for k in 0..10 { save[name + k] = self.gb.rom(bank, from + (id as u16 - 1) * 10 + k as u16) }
        save[name + 10] = 0x50;
        let s = save[at..at + self.size()].to_vec();
        let (stats, hp) = if self.own.game.second { (36, 34) } else { (34, 1) };
        for (k, v) in self.forces(&s, id).into_iter().enumerate() { save[at + stats + 2 * k..at + stats + 2 * k + 2].copy_from_slice(&v.to_be_bytes()) }
        save.copy_within(at + stats..at + stats + 2, at + hp);
        let (sum, to) = self.sum(save);
        save[to..to + sum.len()].copy_from_slice(&sum);
    }
    pub(crate) fn new(core: &'a dyn Core) -> Option<Self> {
        let (gb, own) = (Gb::new(core)?, open(core)?);
        let at = match own.game.edition {
            Edition::Red | Edition::Yellow => Layout { owner: 0x2598, team: 0x2F2C, owned: 0x25A3, seen: 0x25B6, sum: (0x2598, 0x3523) },
            Edition::Gold => Layout { owner: 0x200B, team: 0x288A, owned: 0x2A4C, seen: 0x2A6C, sum: (0x2009, 0x2D69) },
            Edition::Crystal => Layout { owner: 0x200B, team: 0x2865, owned: 0x2A27, seen: 0x2A47, sum: (0x2009, 0x2B83) },
        };
        Some(Self { gb, own, at })
    }
    pub(crate) fn generation(&self) -> u8 { if self.own.game.second { 2 } else { 1 } }
    fn size(&self) -> usize { if self.own.game.second { 48 } else { 44 } }
    /// Fiche, nom du dresseur et surnom du membre `i`.
    fn places(&self, i: usize) -> [usize; 3] {
        let first = self.at.team + 8;
        [first + i * self.size(), first + 6 * self.size() + i * 11, first + 6 * self.size() + 66 + i * 11]
    }
    /// Somme calculée, et sa place. Cristal la range bien plus loin que ce qu'elle couvre.
    fn sum(&self, save: &[u8]) -> (Vec<u8>, usize) {
        let (from, to) = self.at.sum;
        let all = save[from..to].iter().fold(0u16, |s, b| s.wrapping_add(*b as u16));
        if self.own.game.second { (all.to_le_bytes().to_vec(), if self.own.game.edition == Edition::Crystal { 0x2D0D } else { to }) } else { (vec![!(all as u8)], to) }
    }
    fn count(&self, save: &[u8]) -> Result<usize, &'static str> {
        if save.len() < 0x8000 { return Err(NO_SAVE) }
        let (sum, at) = self.sum(save);
        let n = save[self.at.team] as usize;
        if save[at..at + sum.len()] != sum[..] || !(1..=6).contains(&n) { return Err(NO_SAVE) }
        Ok(n)
    }
    fn level(&self, sheet: &[u8]) -> u8 { sheet[if self.own.game.second { 31 } else { 33 }] }
    fn stuck(&self, save: &[u8], i: usize) -> Option<&'static str> {
        if !self.own.game.second { return None }
        if save[self.at.team + 1 + i] == 0xFD { return Some(EGG) }
        matches!(save[self.places(i)[0] + 1], 0x9E | 0xB5..=0xBD).then_some(MAIL)
    }

    pub(crate) fn team(&mut self, save: &[u8]) -> Result<Team, &'static str> {
        let french = self.own.game.french;
        let read = |at: usize| text(french, |k| save[at + k as usize], 11);
        let mons = (0..self.count(save)?).map(|i| {
            let [sheet, _, name] = self.places(i);
            let (id, level) = (save[sheet], self.level(&save[sheet..]));
            if !self.own.valid(self.gb, id, level) { return Err(STRANGER) }
            let (bank, at) = self.own.stats(self.gb, id);
            let first = if self.own.game.second { 7 } else { 6 };
            let mut types = vec![self.gb.rom(bank, at + first), self.gb.rom(bank, at + first + 1)];
            types.dedup();
            let stuck = self.stuck(save, i);
            let species = self.own.species_name(self.gb, id);
            Ok(Mon { name: if stuck == Some(EGG) { "Œuf".into() } else { read(name) }, species, level, types: types.into_iter().map(kind).collect(), picture: self.own.picture(self.gb, id), stuck })
        }).collect::<Result<_, _>>()?;
        Ok(Team { owner: read(self.at.owner), mons })
    }

    pub(crate) fn take(&self, save: &[u8], i: usize) -> Result<Packet, &'static str> {
        if i >= self.count(save)? { return Err(NO_SAVE) }
        if let Some(why) = self.stuck(save, i) { return Err(why) }
        let [sheet, owner, name] = self.places(i);
        let word = |a: usize| std::array::from_fn(|k| save[a + k]);
        Ok(Packet { sheet: save[sheet..sheet + self.size()].to_vec(), owner: word(owner), name: word(name) })
    }
    /// Forces et types de l'espèce, puis ce que font ses attaques : pareils dans les deux jeux, ou pas d'échange.
    fn known(&self, p: &Packet) -> Option<Vec<u8>> {
        if !self.own.valid(self.gb, p.sheet[0], self.level(&p.sheet)) { return None }
        let (second, (bank, at)) = (self.own.game.second, self.own.stats(self.gb, p.sheet[0]));
        let mut out: Vec<u8> = (0..if second { 9 } else { 8 }).map(|i| self.gb.rom(bank, at + i)).collect();
        for m in p.sheet[if second { 2..6 } else { 8..12 }].iter().filter(|m| **m != 0) {
            let ((bank, at), size) = (self.own.game.moves, if second { 7 } else { 6 });
            out.extend((1..6).map(|i| self.gb.rom(bank, at + (*m as u16 - 1) * size + i)));
        }
        Some(out)
    }
    pub(crate) fn accepts(&self, from: &Self, p: &Packet) -> Result<(), &'static str> {
        self.known(p).filter(|k| Some(k) == from.known(p).as_ref()).map(|_| ()).ok_or(STRANGER)
    }

    /// Ce que devient l'espèce quand on l'échange, et l'objet que cela consomme.
    fn change(&self, id: u8, held: u8) -> Option<u8> {
        let (second, (bank, table)) = (self.own.game.second, self.own.game.evolutions);
        // Pierre Stase : il ne change pas.
        if second && held == 0x70 { return None }
        let mut p = self.gb.rom16(bank, table + (id as u16 - 1) * 2);
        for _ in 0..8 {
            let b = |i: u16| self.gb.rom(bank, p.wrapping_add(i));
            match b(0) {
                0 => break,
                3 if !second || b(1) == 0xFF || b(1) == held => return Some(b(2)),
                k => p = p.wrapping_add(if k == 2 && !second || k == 5 { 4 } else { 3 }),
            }
        }
        None
    }

    pub(crate) fn give(&mut self, save: &mut [u8], i: usize, p: &Packet) -> Result<Option<String>, &'static str> {
        let (second, gb) = (self.own.game.second, self.gb);
        let (mut s, mut name, old) = (p.sheet.clone(), p.name, p.sheet[0]);
        let mut ids = vec![old];
        // Le nouveau dresseur repart de l'amitié ordinaire.
        if second { s[27] = 70 }
        let new = self.change(old, s[1]).filter(|n| self.own.valid(gb, *n, self.level(&s)));
        if let Some(new) = new {
            ids.push(new);
            let (stats, hp) = if second { (36, 34) } else { (34, 1) };
            let before = big(&s, stats);
            for (k, v) in self.forces(&s, new).into_iter().enumerate() { s[stats + 2 * k..stats + 2 * k + 2].copy_from_slice(&v.to_be_bytes()) }
            let now = if big(&s, hp) == 0 { 0 } else { big(&s, hp).saturating_add(big(&s, stats).saturating_sub(before)) };
            s[hp..hp + 2].copy_from_slice(&now.to_be_bytes());
            s[0] = new;
            if second {
                // L'objet qui le fait changer disparaît ; sans objet demandé, il garde le sien.
                if self.change(old, 0).is_none() { s[1] = 0 }
            } else {
                let (bank, at) = self.own.stats(gb, new);
                (s[5], s[6]) = (gb.rom(bank, at + 6), gb.rom(bank, at + 7));
            }
            // Sans surnom, il prend le nom de sa nouvelle espèce.
            let called = |id: u8| -> [u8; 11] {
                let (bank, at) = self.own.game.species;
                std::array::from_fn(|k| if k < 10 { gb.rom(bank, at + (id as u16 - 1) * 10 + k as u16) } else { 0x50 })
            };
            let end = |n: &[u8; 11]| n.iter().take_while(|c| **c != 0x50).copied().collect::<Vec<_>>();
            if end(&name) == end(&called(old)) { name = called(new) }
        }
        let [sheet, owner, own_name] = self.places(i);
        save[sheet..sheet + s.len()].copy_from_slice(&s);
        save[owner..owner + 11].copy_from_slice(&p.owner);
        save[own_name..own_name + 11].copy_from_slice(&name);
        save[self.at.team + 1 + i] = s[0];
        for id in ids {
            let n = if second { id } else { gb.rom(self.own.game.art[0].0, self.own.game.art[0].1 + id as u16 - 1) }.wrapping_sub(1) as usize;
            for list in [self.at.owned, self.at.seen] { save[list + n / 8] |= 1 << (n % 8) }
        }
        let (sum, at) = self.sum(save);
        save[at..at + sum.len()].copy_from_slice(&sum);
        Ok(new.map(|n| self.own.species_name(gb, n)))
    }
}
