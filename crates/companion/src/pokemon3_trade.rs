//! Échanges, troisième génération : Rubis, Saphir, Émeraude, Rouge Feu et Vert Feuille.
use super::*;
use crate::trade::{EGG, MAIL, Mon, NATIONAL, NO_SAVE, STRANGER, Team};

const BLOCK: usize = 0x1000;
/// La partie la plus récente : la place de ses quatorze morceaux, et la longueur que couvre la somme de chacun.
struct Saved { at: [usize; 14], len: [usize; 14] }

pub(crate) struct Packet([u8; 100]);
pub(crate) struct Side<'a> { rom: Mem<'a>, own: Pokemon }

fn word(d: &[u8], a: usize) -> u32 { u32::from_le_bytes([d[a], d[a + 1], d[a + 2], d[a + 3]]) }
fn half(d: &[u8], a: usize) -> u16 { u16::from_le_bytes([d[a], d[a + 1]]) }
fn sum(d: &[u8]) -> u16 {
    let s = d.chunks_exact(4).fold(0u32, |s, w| s.wrapping_add(word(w, 0)));
    (s as u16).wrapping_add((s >> 16) as u16)
}

/// Referme une fiche : sa somme, puis son contenu brouillé.
fn seal(sheet: &mut [u8; 100], data: &[u16]) {
    let key = word(sheet, 0) ^ word(sheet, 4);
    let check = data.iter().fold(0u16, |s, h| s.wrapping_add(*h));
    sheet[0x1C..0x1E].copy_from_slice(&check.to_le_bytes());
    for (k, w) in data.chunks_exact(2).enumerate() {
        sheet[0x20 + 4 * k..0x24 + 4 * k].copy_from_slice(&((w[0] as u32 | (w[1] as u32) << 16) ^ key).to_le_bytes());
    }
}

impl Saved {
    /// Deux parties se suivent dans la sauvegarde : le jeu reprend la plus récente qui soit entière.
    fn find(d: &[u8]) -> Option<Self> {
        (0..2).filter_map(|slot| {
            let (mut at, mut len, mut turn) = ([usize::MAX; 14], [0; 14], 0);
            for k in 0..14 {
                let a = (slot * 14 + k) * BLOCK;
                let b = d.get(a..a + BLOCK)?;
                let id = half(b, 0xFF4) as usize;
                if word(b, 0xFF8) != 0x0801_2025 || id > 13 { return None }
                // Sa longueur dépend du jeu ; au-delà, tout est à zéro et la plus grande convient aussi.
                len[id] = [0xF80, 0xF2C, 0xF24, 0xF08, 0xEE8, 0xC40, 0x890, 0x7D0, 0x450].into_iter().find(|n| sum(&b[..*n]) == half(b, 0xFF6))?;
                (at[id], turn) = (a, word(b, 0xFFC));
            }
            at.iter().all(|a| *a != usize::MAX).then_some((turn, Self { at, len }))
        }).max_by_key(|(turn, _)| *turn).map(|(_, s)| s)
    }
    /// Place d'un octet de la partie, comptée comme en mémoire : l'aventure, coupée en quatre morceaux.
    fn story(&self, a: usize) -> usize { self.at[1 + a / 0xF80] + a % 0xF80 }
    /// Le dresseur : un seul morceau.
    fn trainer(&self, a: usize) -> usize { self.at[0] + a }
    fn close(&self, d: &mut [u8]) {
        for (a, len) in self.at.iter().zip(self.len) {
            let s = sum(&d[*a..a + len]).to_le_bytes();
            d[a + 0xFF6..a + 0xFF8].copy_from_slice(&s);
        }
    }
}

impl<'a> Side<'a> {
    pub(crate) fn new(core: &'a dyn Core) -> Option<Self> {
        if core.info().id != "gba" { return None }
        let own = open(core)?;
        (own.tables.national != 0 && own.tables.evolutions != 0).then(|| Self { rom: Mem::new(core), own })
    }
    /// La même cartouche, avec cette fiche seule en mémoire.
    fn with<'b>(&self, sheet: &'b [u8]) -> Mem<'b> where 'a: 'b { Mem { rom: self.rom.rom, ewram: sheet, iwram: &[] } }
    /// Vie, attaque, défense, vitesse, puis les deux forces spéciales, pour l'espèce que dit `data`.
    fn write_forces(&self, sheet: &mut [u8; 100], data: &[u16], blocks: [usize; 4]) {
        let [growth, _, efforts, misc] = blocks;
        let level = sheet[0x54] as u32;
        let genes = data[misc + 2] as u32 | (data[misc + 3] as u32) << 16;
        let nature = (word(sheet, 0) % 25) as usize;
        for k in 0..6usize {
            let base = self.rom.b(self.own.tables.stats + data[growth] as u32 * 28 + k as u32) as u32;
            let fought = data[efforts + k / 2].to_le_bytes()[k % 2] as u32;
            let v = (2 * base + (genes >> (5 * k) & 31) + fought / 4) * level / 100;
            let v = if k == 0 { v + level + 10 } else {
                // Le caractère avantage une force et en diminue une autre.
                let (up, down) = (nature / 5 == k - 1, nature % 5 == k - 1);
                (v + 5) * if up == down { 100 } else if up { 110 } else { 90 } / 100
            };
            sheet[0x58 + 2 * k..0x5A + 2 * k].copy_from_slice(&(v as u16).to_le_bytes());
        }
    }
    /// Pour les essais : forces écrites par le jeu, puis les nôtres ; et une fiche changée d'espèce.
    #[cfg(test)]
    pub(crate) fn proof(&self, save: &[u8], i: usize) -> (Vec<u16>, Vec<u16>) {
        let read = |s: &[u8]| (0..6).map(|k| half(s, 0x58 + 2 * k)).collect::<Vec<_>>();
        let mut sheet = self.take(save, i).unwrap().0;
        let before = read(&sheet);
        let copy = sheet;
        let (data, blocks) = self.own.unlock(self.with(&copy), 0x0200_0000).unwrap();
        self.write_forces(&mut sheet, &data, blocks);
        (before, read(&sheet))
    }
    #[cfg(test)]
    pub(crate) fn turn(&self, save: &mut [u8], i: usize, id: u16, held: u16) {
        let copy = self.take(save, i).unwrap().0;
        let mut sheet = copy;
        let (mut data, blocks) = self.own.unlock(self.with(&copy), 0x0200_0000).unwrap();
        (data[blocks[0]], data[blocks[0] + 1]) = (id, held);
        self.write_forces(&mut sheet, &data, blocks);
        sheet.copy_within(0x58..0x5A, 0x56);
        sheet[8..18].copy_from_slice(&self.rom.from(self.own.tables.species + id as u32 * 11)[..10]);
        seal(&mut sheet, &data);
        let s = self.open(save).unwrap().0;
        let at = self.member_at(&s, i);
        save[at..at + 100].copy_from_slice(&sheet);
        s.close(save);
    }
    fn team_at(&self) -> usize { if self.own.game.hoenn { 0x234 } else { 0x34 } }
    fn member_at(&self, s: &Saved, i: usize) -> usize { s.story(self.team_at() + 4 + i * 100) }
    fn open(&self, save: &[u8]) -> Result<(Saved, usize), &'static str> {
        let s = Saved::find(save).ok_or(NO_SAVE)?;
        let n = save[s.story(self.team_at())] as usize;
        if (1..=6).contains(&n) { Ok((s, n)) } else { Err(NO_SAVE) }
    }
    fn stuck(&self, sheet: &[u8]) -> Result<Option<&'static str>, &'static str> {
        let (data, blocks) = self.own.unlock(self.with(sheet), 0x0200_0000).ok_or(STRANGER)?;
        Ok(if data[blocks[3] + 3] & 0x4000 != 0 { Some(EGG) } else if sheet[0x55] != 0xFF { Some(MAIL) } else { None })
    }

    pub(crate) fn team(&mut self, save: &[u8]) -> Result<Team, &'static str> {
        let (s, n) = self.open(save)?;
        let mons = (0..n).map(|i| {
            let at = self.member_at(&s, i);
            let sheet = save[at..at + 100].to_vec();
            let stuck = self.stuck(&sheet)?;
            let m = Mem { rom: self.rom.rom, ewram: &sheet, iwram: &[] };
            let (data, blocks) = self.own.unlock(m, 0x0200_0000).ok_or(STRANGER)?;
            let id = data[blocks[0]];
            let mut types = self.own.types(m, id).to_vec();
            types.dedup();
            let species = self.own.species_name(m, id);
            Ok(Mon { name: if stuck == Some(EGG) { "Œuf".into() } else { m.text(0x0200_0008, 10) }, species, level: sheet[0x54], types: types.into_iter().map(typed).collect(), picture: self.own.picture(m, id), stuck })
        }).collect::<Result<_, _>>()?;
        let a = s.trainer(0);
        Ok(Team { owner: self.with(&save[a..a + 8]).text(0x0200_0000, 7), mons })
    }

    pub(crate) fn take(&self, save: &[u8], i: usize) -> Result<Packet, &'static str> {
        let (s, n) = self.open(save)?;
        if i >= n { return Err(NO_SAVE) }
        let at = self.member_at(&s, i);
        let sheet: [u8; 100] = std::array::from_fn(|k| save[at + k]);
        self.stuck(&sheet)?.map_or(Ok(Packet(sheet)), Err)
    }
    fn known(&self, p: &Packet) -> Option<Vec<u8>> {
        let m = self.with(&p.0);
        let (data, blocks) = self.own.unlock(m, 0x0200_0000)?;
        let id = data[blocks[0]];
        // Deoxys n'a pas les mêmes forces d'un jeu à l'autre : c'est voulu.
        let from = if self.own.number(m, id) == 386 { 6 } else { 0 };
        let mut out: Vec<u8> = (from..8).map(|i| m.b(self.own.tables.stats + id as u32 * 28 + i)).collect();
        out.extend(self.own.number(m, id).to_le_bytes());
        for k in data[blocks[1]..blocks[1] + 4].iter().filter(|k| **k != 0) {
            if *k > 354 { return None }
            out.extend((1..5).map(|i| m.b(self.own.tables.move_data + *k as u32 * 12 + i)));
        }
        Some(out)
    }
    pub(crate) fn accepts(&self, from: &Self, save: &[u8], p: &Packet) -> Result<(), &'static str> {
        self.known(p).filter(|k| Some(k) == from.known(p).as_ref()).ok_or(STRANGER)?;
        let (s, _) = self.open(save)?;
        let m = self.with(&p.0);
        let (data, blocks) = self.own.unlock(m, 0x0200_0000).ok_or(STRANGER)?;
        if self.closed(save, &s) && self.own.number(m, data[blocks[0]]) > 151 { Err(NATIONAL) } else { Ok(()) }
    }
    /// Rouge Feu et Vert Feuille, avant le Pokédex national.
    fn closed(&self, save: &[u8], s: &Saved) -> bool { !self.own.game.hoenn && save[s.trainer(0x1B)] != 0xB9 }

    pub(crate) fn give(&mut self, save: &mut [u8], i: usize, p: &Packet) -> Result<Option<String>, &'static str> {
        let (s, _) = self.open(save)?;
        let mut sheet = p.0;
        let m = self.with(&p.0);
        let (mut data, blocks) = self.own.unlock(m, 0x0200_0000).ok_or(STRANGER)?;
        let growth = blocks[0];
        let (old, held) = (data[growth], data[growth + 1]);
        data[growth + 4] = data[growth + 4] & 0xFF | 70 << 8;
        // Sauf avec la Pierre Stase, il change s'il évolue par échange, parfois grâce à l'objet qu'il porte.
        let mut new = None;
        for k in 0..5 {
            let e = self.own.tables.evolutions + old as u32 * 40 + k * 8;
            let (how, with, to) = (m.h(e), m.h(e + 2), m.h(e + 4));
            if held == 195 || !(1..=411).contains(&to) || !(how == 5 || how == 6 && with == held) { continue }
            if self.closed(save, &s) && self.own.number(m, to) > 151 { continue }
            if how == 6 { data[growth + 1] = 0 }
            new = Some(to);
            break;
        }
        if let Some(to) = new {
            data[growth] = to;
            let before = half(&sheet, 0x58);
            self.write_forces(&mut sheet, &data, blocks);
            let hp = half(&sheet, 0x56);
            let now = if hp == 0 { 0 } else { hp.saturating_add(half(&sheet, 0x58).saturating_sub(before)) };
            sheet[0x56..0x58].copy_from_slice(&now.to_le_bytes());
            let called = |id: u16| -> Vec<u8> { m.from(self.own.tables.species + id as u32 * 11).iter().take(10).take_while(|c| **c != 0xFF).copied().collect() };
            if sheet[8..18].iter().take_while(|c| **c != 0xFF).copied().collect::<Vec<_>>() == called(old) {
                sheet[8..18].fill(0xFF);
                let name = called(to);
                sheet[8..8 + name.len()].copy_from_slice(&name);
            }
        }
        seal(&mut sheet, &data);
        let at = self.member_at(&s, i);
        save[at..at + 100].copy_from_slice(&sheet);
        // « Vu » est écrit à trois endroits, et le jeu veut qu'ils soient d'accord.
        let copies = match (self.own.game.hoenn, self.own.game.pointers) { (true, true) => [0x988, 0x3B24], (true, false) => [0x938, 0x3A8C], _ => [0x5F8, 0x3A18] };
        for id in [Some(old), new].into_iter().flatten() {
            let n = self.own.number(m, id).max(1) as usize - 1;
            for a in [s.trainer(0x28), s.trainer(0x5C), s.story(copies[0]), s.story(copies[1])] { save[a + n / 8] |= 1 << (n % 8) }
        }
        s.close(save);
        Ok(new.map(|n| self.own.species_name(m, n)))
    }
}
