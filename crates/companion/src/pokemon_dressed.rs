//! La vue large des versions Game Boy, habillée avec les dessins de Rouge Feu.

use super::*;
use crate::pokemon3::dress::Dress;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Thing { Path, Grass, Flower, Tall, Water, Bush, Fence, Sign, House, Ledge, Woods }

fn thing(t: [u8; 4]) -> Thing {
    let many = |f: fn(u8) -> bool| t.iter().filter(|t| f(**t)).count();
    match t {
        [0x2A, 0x2B, ..] | [0x40, 0x41, ..] | [0x2D, 0x2E, ..] => Thing::Bush,
        [0x46, 0x47, ..] => Thing::Sign,
        [0x0E, 0x0E, ..] => Thing::Fence,
        _ if t.contains(&0x03) => Thing::Flower,
        _ if many(|t| t == 0x52) > 1 => Thing::Tall,
        _ if many(|t| matches!(t, 0x14 | 0x31..=0x33 | 0x54)) > 1 => Thing::Water,
        _ if many(|t| matches!(t, 0x24 | 0x27 | 0x34 | 0x36 | 0x37)) > 1 => Thing::Ledge,
        _ if many(|t| matches!(t, 0x05..=0x0F | 0x11 | 0x12 | 0x15..=0x1F | 0x22 | 0x25 | 0x26 | 0x28 | 0x29 | 0x2F | 0x38 | 0x3F | 0x42..=0x45 | 0x4A..=0x4F | 0x53 | 0x5A..=0x5D)) > 1 => Thing::House,
        [0x39 | 0x23, ..] => Thing::Path,
        _ => Thing::Grass,
    }
}

const HOME: [[u16; 4]; 4] = [[0x281, 0x282, 0x282, 0x283], [0x289, 0x28A, 0x28A, 0x28B], [0x298, 0x299, 0x29B, 0x29C], [0x2A0, 0x2A3, 0x2A1, 0x2A4]];
const LAB: [[u16; 6]; 5] = [[0x2A8, 0x2A9, 0x2A9, 0x2A9, 0x2A9, 0x2BD], [0x2B0, 0x2B1, 0x2B1, 0x2B1, 0x2B3, 0x2B4], [0x2B8, 0x2B9, 0x2B9, 0x2B9, 0x2BB, 0x2BC], [0x2C0, 0x2C1, 0x2C2, 0x2C3, 0x2C4, 0x2C5], [0x2C8, 0x2C9, 0x2AC, 0x2CB, 0x2CC, 0x2CD]];

impl Pokemon {
    /// Le lieu entier, en blocs de Rouge Feu, puis les personnages. `view` : coin de la vue, en points du lieu.
    pub(super) fn dressed(&self, gb: Gb, wide: &Wide, dress: &Dress, view: &View, (w, h): (usize, usize)) -> Picture {
        const M: i32 = 8;
        let (x0, y0) = (view.x.div_euclid(16) - M, view.y.div_euclid(16) - M);
        let (cw, ch) = (w as i32 / 16 + 2 + 2 * M, h as i32 / 16 + 2 + 2 * M);
        let known = |x: i32, y: i32| wide.lands.iter().any(|l| (l.x..l.x + l.w * 2).contains(&x) && (l.y..l.y + l.h * 2).contains(&y));
        let four = |x: i32, y: i32| [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(u, v)| self.tile_at(gb, wide, (x + x0) * 2 + u, (y + y0) * 2 + v).0);
        let things: Vec<Thing> = (0..ch).flat_map(|y| (0..cw).map(move |x| (x, y))).map(|(x, y)| if known(x + x0, y + y0) { thing(four(x, y)) } else { Thing::Woods }).collect();
        let what = |x: i32, y: i32| if (0..cw).contains(&x) && (0..ch).contains(&y) { things[(y * cw + x) as usize] } else { Thing::Woods };
        let mut ids = vec![0x001u16; things.len()];
        let mut over: Vec<(i32, i32, u16)> = vec![];
        let mut done = vec![false; things.len()];
        // Un bâtiment repose sur le sol clair ; une barrière ou un panneau, sur ce qui l'entoure.
        let light = |x: i32, y: i32| match what(x, y) { Thing::Path => true, Thing::House => true, _ => false };
        let wet = |x: i32, y: i32| what(x, y) == Thing::Water;
        for y in 0..ch {
            for x in 0..cw {
                let i = (y * cw + x) as usize;
                let (gx, gy) = (x + x0, y + y0);
                // Bord d'une zone : lequel des neuf morceaux, d'après ses voisines.
                let side = |f: &dyn Fn(i32, i32) -> bool| (if !f(x - 1, y) { 0 } else if !f(x + 1, y) { 2 } else { 1 }, if !f(x, y - 1) { 0 } else if !f(x, y + 1) { 2 } else { 1 });
                ids[i] = match things[i] {
                    Thing::Path => match side(&light) {
                        (1, 1) => if !light(x + 1, y + 1) { 0x2C7 } else if !light(x - 1, y + 1) { 0x2C6 } else if !light(x + 1, y - 1) { 0x2BF } else if !light(x - 1, y - 1) { 0x2BE } else { 0x296 },
                        (u, v) => [0x28D, 0x28E, 0x28F, 0x295, 0x296, 0x297, 0x29D, 0x29E, 0x29F][(v * 3 + u) as usize],
                    },
                    Thing::Water => match side(&wet) { (0, 0) => 0x2D1, (2, 0) => 0x2D2, (1, 0) => 0x123, (0, _) => 0x12A, (2, _) => 0x12C, _ => 0x12B },
                    Thing::Flower => 0x004,
                    Thing::Tall => 0x00D,
                    Thing::Bush => 0x005,
                    Thing::Fence => 0x284,
                    Thing::Sign => if what(x + 1, y) == Thing::House { 0x2AD } else { 0x002 },
                    Thing::Woods => [[0x01C, 0x01D], [0x014, 0x015]][(gy & 1) as usize][(gx & 1) as usize],
                    Thing::Ledge => 0x087,
                    _ => [0x001, 0x001, 0x008, 0x001, 0x009, 0x001, 0x001, 0x011][(gx * 5 + gy * 3 + (gx * gy >> 2)).rem_euclid(8) as usize],
                };
                if things[i] != Thing::House || done[i] { continue }
                let (mut bw, mut bh) = (1, 1);
                while what(x + bw, y) == Thing::House { bw += 1 }
                while what(x, y + bh) == Thing::House { bh += 1 }
                while (0..bh).any(|v| what(x + bw, y + v) == Thing::House) { bw += 1 }
                for (v, u) in (0..bh).flat_map(|v| (0..bw).map(move |u| (v, u))) { if x + u < cw && y + v < ch { done[((y + v) * cw + x + u) as usize] = true } }
                let rows: Vec<&[u16]> = if bw > 4 { LAB.iter().map(|r| &r[..]).collect() } else { HOME.iter().map(|r| &r[..]).collect() };
                // Le toit dépasse vers le haut, derrière le bâtiment.
                let top = y + bh - rows.len() as i32;
                for (v, row) in rows.iter().enumerate() { for u in 0..bw { let k = (u as usize * row.len() / bw as usize).min(row.len() - 1); over.push((x + u, top + v as i32, row[k])) } }
            }
        }
        for (x, y, id) in over { if (0..cw).contains(&x) && (0..ch).contains(&y) { ids[(y * cw + x) as usize] = id } }

        let mut rgba = vec![0u8; w * h * 4];
        let mut put = |x: i32, y: i32, (aw, ah, art): (usize, usize, &[[u8; 4]]), flip: bool| {
            for (v, u) in (0..ah as i32).flat_map(|v| (0..aw as i32).map(move |u| (v, u))) {
                let (a, b) = (x + u, y + v);
                let c = art[v as usize * aw + if flip { aw - 1 - u as usize } else { u as usize }];
                if c[3] != 0 && (0..w as i32).contains(&a) && (0..h as i32).contains(&b) { rgba[(b as usize * w + a as usize) * 4..][..4].copy_from_slice(&c) }
            }
        };
        let mut ready: HashMap<u16, Vec<[u8; 4]>> = HashMap::new();
        let place = |x: i32, y: i32| ((x + x0) * 16 - view.x, (y + y0) * 16 - view.y);
        for y in 0..ch { for x in 0..cw {
            let (px, py) = place(x, y);
            if px <= -16 || py <= -16 || px >= w as i32 || py >= h as i32 { continue }
            let art = ready.entry(ids[(y * cw + x) as usize]).or_insert_with_key(|id| dress.block(*id, false));
            put(px, py, (16, 16, art), false);
        } }
        // Les personnages, du plus loin au plus près : le jeu dit où ils sont et où ils regardent.
        let mut all: Vec<(i32, i32, u32, u32, bool)> = (0..16u16).filter_map(|i| {
            let at = |a: u16| gb.ram(0xC100 + i * 16 + a);
            if at(0) == 0 || i > 0 && self.hidden(gb, i as u8) { return None }
            let (x, y) = if i == 0 { (view.x + (w as i32 - 160) / 2 + 64, view.y + (h as i32 - 144) / 2 + 64) } else { ((gb.ram(0xC205 + i * 16) as i32 - 4) * 16, (gb.ram(0xC204 + i * 16) as i32 - 4) * 16) };
            let way = (at(9) & 12) / 4;
            let pose = match at(8) & 3 { 1 => 3, 3 => 4, _ => 0 };
            let (stand, flip) = ([0, 1, 2, 2][way as usize], way == 3);
            Some((x, y, if i == 0 { 0 } else { 18 }, if pose == 0 { stand } else { 3 + stand * 2 + pose - 3 }, flip))
        }).collect();
        all.sort_by_key(|p| p.1);
        for (x, y, who, pose, flip) in all {
            if let Some((aw, ah, art)) = dress.folk(who, pose) { put(x - view.x + 8 - aw as i32 / 2, y - view.y + 16 - ah as i32 - 2, (aw, ah, &art), flip) }
        }
        Picture { width: w, height: h, rgba }
    }
}
