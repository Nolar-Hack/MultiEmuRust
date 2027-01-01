//! Les décors et les personnages de Rouge Feu, lus dans la cartouche du joueur, pour habiller les versions d'avant.

use super::*;

/// Un dessin : largeur, hauteur, et ses points ; transparent là où l'alpha est nul.
pub type Art = (usize, usize, Vec<[u8; 4]>);

pub struct Dress {
    rom: Vec<u8>,
    /// Les deux moitiés d'un décor : dessins, couleurs, blocs.
    tiles: [Vec<u8>; 2],
    pals: Vec<[u8; 4]>,
    defs: [u32; 2],
    /// Liste des personnages, puis celle de leurs couleurs.
    folks: (u32, u32),
    looks: u32,
}

impl Dress {
    pub fn new(rom: Vec<u8>, sets: [u32; 2]) -> Option<Self> {
        let m = Mem { rom: &rom, ewram: &[], iwram: &[] };
        let cart = |a: u32| a >> 24 == 8;
        // Une fiche de personnage : pas d'étiquette de dessin, une palette connue, une taille raisonnable.
        let card = |a: u32| cart(a) && a & 3 == 0 && m.h(a) == 0xFFFF && (0x1100..0x1120).contains(&m.h(a + 2)) && (8..=128).contains(&m.h(a + 8)) && cart(m.w(a + 28));
        let words = rom.len() as u32 / 4;
        let (mut folks, mut i) = ((0, 0), 0);
        while i < words {
            let n = (i..words).take_while(|j| card(m.w(0x0800_0000 + j * 4))).count() as u32;
            if n > folks.1 { folks = (0x0800_0000 + i * 4, n) }
            i += n.max(1);
        }
        let looks = (0..words - 4).map(|i| 0x0800_0000 + i * 4).find(|a| m.h(a + 4) == 0x1100 && m.h(a + 6) == 0 && cart(m.w(*a)) && cart(m.w(a + 8)) && m.h(a + 12) == 0x1101)?;
        // La liste commence un peu avant : on remonte jusqu'à sa première étiquette.
        let looks = (1..24).map(|k| looks - k * 8).take_while(|a| cart(m.w(*a)) && (0x1100..0x1120).contains(&m.h(a + 4))).last().unwrap_or(looks);
        if folks.1 < 100 { return None }
        let tiles = sets.map(|s| { let a = m.w(s + 4); if m.b(s) != 0 { m.unpack(a) } else { m.from(a).get(..0x5000).map(<[u8]>::to_vec) }.unwrap_or_default() });
        let pals = (0..256u32).map(|i| rgb15(m.h(m.w(sets[(i / 16 >= 7) as usize] + 8) + i * 2) & 0x7FFF)).collect();
        let defs = sets.map(|s| m.w(s + 12));
        Some(Self { tiles, pals, defs, folks, looks, rom })
    }

    fn mem(&self) -> Mem<'_> { Mem { rom: &self.rom, ewram: &[], iwram: &[] } }

    /// Un bloc de 16 points, ses deux couches superposées ; `top` : la couche du haut seule.
    pub fn block(&self, id: u16, top: bool) -> Vec<[u8; 4]> {
        let m = self.mem();
        let mut out = vec![[0; 4]; 256];
        let set = (id >= 640) as usize;
        let def = self.defs[set] + (id as u32 - set as u32 * 640) * 16;
        for cell in if top { 4 } else { 0 }..8u32 {
            let t = m.h(def + cell * 2) as usize;
            let set = (t & 0x3FF >= 640) as usize;
            let Some(data) = self.tiles[set].get(((t & 0x3FF) - set * 640) * 32..).and_then(|d| d.get(..32)) else { continue };
            for (y, x) in (0..8).flat_map(|y| (0..8).map(move |x| (y, x))) {
                let (row, col) = (if t & 0x800 != 0 { 7 - y } else { y }, if t & 0x400 != 0 { 7 - x } else { x });
                let c = (data[row * 4 + col / 2] >> (col % 2 * 4) & 15) as usize;
                if c != 0 { out[((cell as usize >> 1 & 1) * 8 + y) * 16 + (cell as usize & 1) * 8 + x] = self.pals[(t >> 12) * 16 + c] }
            }
        }
        out
    }

    pub fn count(&self) -> u32 { self.folks.1 }

    /// Un personnage dans une de ses poses : 0 à 2, debout de face, de dos, de côté ; puis deux pas pour chaque.
    pub fn folk(&self, who: u32, pose: u32) -> Option<Art> {
        let m = self.mem();
        let card = m.w(self.folks.0 + who * 4);
        let (w, h) = (m.h(card + 8) as usize, m.h(card + 10) as usize);
        let pose = m.w(card + 28) + pose * 8;
        if pose >> 24 != 8 || m.h(pose + 4) as usize != w * h / 2 { return None }
        let data = m.from(m.w(pose)).get(..w * h / 2)?;
        let tag = m.h(card + 2);
        let pal = m.w((0..24).map(|i| self.looks + i * 8).find(|a| m.h(a + 4) == tag)?);
        let mut out = vec![[0; 4]; w * h];
        for (i, p) in out.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let c = data[((y / 8 * (w / 8) + x / 8) * 32) + y % 8 * 4 + x % 8 / 2] >> (x % 2 * 4) & 15;
            if c != 0 { *p = rgb15(m.h(pal + c as u32 * 2) & 0x7FFF) }
        }
        Some((w, h, out))
    }
}
