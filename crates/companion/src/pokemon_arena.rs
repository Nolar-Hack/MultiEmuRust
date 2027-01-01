//! Les combats et les menus dans la vue élargie : le lieu reste en fond, et ce que montre le jeu se répartit devant.

use super::*;

#[derive(Default)]
pub struct Arena {
    /// Le dernier décor dessiné, sans personne ; puis la dernière image entière.
    pub back: Vec<u8>,
    pub full: Vec<u8>,
    /// Le décor adouci, préparé au début du combat.
    soft: Vec<u8>,
    /// De 0, tout au centre, à 1, chacun de son côté.
    apart: f32,
    /// Un combat vient d'avoir lieu.
    fought: bool,
    /// Le combat tel qu'il était avant qu'un menu le cache : chaque point, et s'il est vide.
    field: Vec<([u8; 4], bool)>,
    /// Barres de vie affichées alors.
    bars: (bool, bool),
    /// Images passées à attendre un cadre entier.
    late: u32,
}

impl Arena {
    /// On marche de nouveau : le prochain combat repartira de zéro.
    pub fn leave(&mut self) {
        self.soft.clear();
        self.field.clear();
        (self.apart, self.fought) = (0.0, false);
    }
}

/// Case vide, et premier dessin qui n'appartient ni au décor ni aux Pokémon.
const VOID: u8 = 0x7F;
const SIGN: u8 = 0x62;
/// Part de blanc dans le fond d'un combat.
const MIST: u32 = 90;

/// Moyenne de chaque point avec ses voisins, dans un sens puis dans l'autre.
fn soften(from: &[u8], w: usize, h: usize) -> Vec<u8> {
    const R: usize = 3;
    let mut a = from.to_vec();
    for (len, lines, step, jump) in [(w, h, 4, w * 4), (h, w, w * 4, 4)] {
        let b = a.clone();
        for l in 0..lines {
            for c in 0..3 {
                let at = |i: usize| b[l * jump + i.min(len - 1) * step + c] as u32;
                let mut sum = (0..R).map(at).sum::<u32>() + at(0) * (R as u32 + 1);
                for i in 0..len {
                    sum += at(i + R);
                    sum -= if i > R { at(i - R - 1) } else { at(0) };
                    a[l * jump + i * step + c] = (sum / (2 * R as u32 + 1)) as u8;
                }
            }
        }
    }
    a
}

/// Mélange d'une couleur sur une autre, de 0 à 255.
fn blend(out: &mut [u8], c: [u8; 4], part: u32) {
    (0..3).for_each(|i| out[i] = ((out[i] as u32 * (255 - part) + c[i] as u32 * part) / 255) as u8);
}

/// Les cadres ouverts : du coin en haut à gauche jusqu'aux deux autres.
fn frames(t: &[u8]) -> Vec<[i32; 4]> {
    let tile = |u: i32, v: i32| t[(v * 20 + u) as usize];
    (0..360).filter(|i| t[*i as usize] == 0x79).filter_map(|i| {
        let (u, v) = (i % 20, i / 20);
        let r = (u + 1..20).find(|x| tile(*x, v) == 0x7B)?;
        let b = (v + 1..18).find(|y| tile(u, *y) == 0x7D)?;
        Some([u, v, r + 1, b + 1])
    }).collect()
}

impl Pokemon {
    /// Le passage vers un combat noircit l'écran case par case : toute la vue s'assombrit d'autant.
    pub(in crate::pokemon) fn dusk(&self, gb: Gb, arena: &Arena, (w, h): (usize, usize)) -> Option<Picture> {
        let all: Vec<u8> = (0..18).flat_map(|v| (0..20).map(move |u| (u, v))).map(|(u, v)| self.tile(gb, u, v)).collect();
        let dark = all.iter().filter(|t| **t == 0xFF).count() as u32;
        if dark == 0 || arena.full.len() != w * h * 4 || all.iter().any(|t| (0x60..0xFF).contains(t)) { return None }
        let rgba = arena.full.iter().enumerate().map(|(i, c)| if i % 4 == 3 { 255 } else { (*c as u32 * (360 - dark) / 360) as u8 }).collect();
        Some(Picture { width: w, height: h, rgba })
    }

    /// Combat, ou menu qui prend tout l'écran.
    pub(in crate::pokemon) fn stage(&self, gb: Gb, arena: &mut Arena, screen: &Frame, (w, h): (usize, usize)) -> Option<Picture> {
        if gb.ram(self.game.size) == 0 || (screen.width, screen.height) != (160, 144) { return None }
        if arena.back.len() != w * h * 4 {
            if gb.ram(self.game.battle) == 0 { return None }
            // Partie reprise en plein combat : pas encore de lieu à montrer, un fond uni en tient lieu.
            arena.back = [150, 190, 160, 255].repeat(w * h);
            arena.soft.clear();
        }
        if arena.soft.is_empty() { arena.soft = soften(&arena.back, w, h) }
        arena.fought |= gb.ram(self.game.battle) != 0;
        let k = (h / 144).max(1) as i32;
        let (wi, hi) = (w as i32, h as i32);
        let (ox, oy) = ((wi - 160 * k) / 2, (hi - 144 * k) / 2);
        // Les cases préparées par le jeu, et celles que l'écran montre vraiment, deux ou trois images plus tard.
        let soon: Vec<u8> = (0..18).flat_map(|v| (0..20).map(move |u| (u, v))).map(|(u, v)| self.tile(gb, u, v)).collect();
        let t = [0x1800, 0x1C00].map(|m| (0..360).map(|i| gb.vram.get(m + i / 20 * 32 + i % 20).copied().unwrap_or(0)).collect::<Vec<u8>>())
            .into_iter().max_by_key(|t| t.iter().zip(&soon).filter(|(a, b)| a == b).count())?;
        let tile = |u: i32, v: i32| t[(v * 20 + u) as usize];
        // Un cadre à moitié arrivé à l'écran : la vue d'avant reste, le temps qu'il soit entier.
        let mut boxes = frames(&t);
        if arena.fought && boxes != frames(&soon) && arena.late < 8 && arena.apart > 0.0 {
            arena.late += 1;
            return Some(Picture { width: 0, height: 0, rgba: vec![] });
        }
        arena.late = 0;
        // Deux cadres qui se touchent partagent un coin : en bas, tout ce qui n'est pas vide en est un.
        let low = |u: &i32| (13..18).any(|v| t[(v * 20 + u) as usize] != VOID);
        if let (Some(a), Some(b)) = ((0..20).find(low), (0..20).rev().find(low)) { boxes.push([a, 12, b + 1, 18]) }
        let boxed = |u: i32, v: i32| boxes.iter().any(|b| (b[0]..b[2]).contains(&u) && (b[1]..b[3]).contains(&v));
        let sign = |u: i32, v: i32| tile(u, v) >= SIGN && tile(u, v) != VOID && !boxed(u, v);
        let any = |us: std::ops::Range<i32>, vs: std::ops::Range<i32>| vs.into_iter().any(|v| us.clone().any(|u| sign(u, v)));
        let pixel = |x: i32, y: i32| screen.pixels[(y * 160 + x) as usize];

        // Équipe, sac, fiche d'un Pokémon : l'écran entier, devant le lieu assombri.
        if !arena.fought || any(12..20, 0..7) || any(0..9, 5..12) {
            let mut rgba: Vec<u8> = arena.soft.iter().enumerate().map(|(i, c)| if i % 4 == 3 { 255 } else { (*c as u32 * 2 / 5) as u8 }).collect();
            for y in 0..144 * k {
                for x in 0..160 * k {
                    rgba[(((oy + y) * wi + ox + x) * 4) as usize..][..4].copy_from_slice(&pixel(x / k, y / k));
                }
            }
            return Some(Picture { width: w, height: h, rgba });
        }

        // La couleur du fond, la plus répandue : les éclairs et les fondus la changent, et le lieu suit.
        let mut seen: Vec<([u8; 4], u32)> = vec![];
        for (x, y) in (0..96).step_by(3).flat_map(|y| (0..160).step_by(3).map(move |x| (x, y))) {
            let c = pixel(x, y);
            match seen.iter_mut().find(|s| s.0 == c) { Some(s) => s.1 += 1, None => seen.push((c, 1)) }
        }
        let paper = seen.iter().max_by_key(|s| s.1)?.0;
        let mut rgba: Vec<u8> = arena.soft.iter().enumerate()
            .map(|(i, c)| if i % 4 == 3 { 255 } else { ((*c as u32 * (255 - MIST) + 255 * MIST) / 255 * paper[i % 4] as u32 / 255) as u8 }).collect();

        // Chacun rejoint son côté une fois l'arrivée finie, quand le premier texte s'écrit.
        // Un menu par-dessus le combat : on montre derrière ce qu'il y avait avant.
        let masked = boxes.iter().any(|b| b[1] < 12) && !arena.field.is_empty();
        let (theirs, ours) = if masked { arena.bars } else { (any(0..11, 0..4), any(9..20, 7..12)) };
        if theirs || ours || (13..17).any(|v| (1..19).any(|u| tile(u, v) != VOID)) { arena.apart = (arena.apart + 1.0 / 24.0).min(1.0) }
        let s = arena.apart * arena.apart * (3.0 - 2.0 * arena.apart);
        let go = |n: i32| (n as f32 * s) as i32;
        let (side, edge, down) = (go(ox * 18 / 25), go(ox - 8 * k), go(oy - 4 * k));

        // Le fond blanc relié au vide s'efface ; celui enfermé dans un dessin reste. Un contour peut
        // être ouvert d'un point ou deux : on n'avance que là où un carré entier est vide.
        let mut clear = vec![false; 160 * 96];
        // Les barres de vie, qui s'écartent, ne ferment pas le contour d'un dessin.
        let bar = |x: i32, y: i32| theirs && x < 88 && y < 32 || ours && x >= 72 && y >= 56;
        let mut been = vec![false; 168 * 104];
        let mut todo: Vec<(i32, i32)> = (-4..160).flat_map(|x| [(x, -4)]).chain((-4..88).flat_map(|y| [(-4, y), (159, y)])).collect();
        todo.extend((0..12).flat_map(|v| (0..20).map(move |u| (u, v))).filter(|(u, v)| tile(*u, *v) == VOID).map(|(u, v)| (u * 8 + 2, v * 8 + 2)));
        while let Some((x, y)) = todo.pop() {
            if !(-4..160).contains(&x) || !(-4..96).contains(&y) || std::mem::replace(&mut been[((y + 4) * 168 + x + 4) as usize], true) { continue }
            // Le dessin de dos est deux fois plus gros, ses trous aussi ; il continue sous le bord du bas.
            let size = if x < 72 && y > 28 { 5 } else { 3 };
            let all = || (0..size).flat_map(|v| (0..size).map(move |u| (x + u, y + v)));
            if all().any(|(a, b)| (x < 72 && b > 95) || ((0..160).contains(&a) && (0..96).contains(&b) && pixel(a, b) != paper && !bar(a, b))) { continue }
            all().filter(|(a, b)| (0..160).contains(a) && (0..96).contains(b) && pixel(*a, *b) == paper).for_each(|(a, b)| clear[(b * 160 + a) as usize] = true);
            todo.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
        }

        // Les recoins trop étroits pour ce carré : on y avance encore de quelques points, pas plus.
        for _ in 0..3 {
            let edge: Vec<usize> = (0..clear.len()).filter(|i| {
                let (x, y) = ((i % 160) as i32, (i / 160) as i32);
                let near = |a: i32, b: i32| (0..160).contains(&a) && (0..96).contains(&b) && clear[(b * 160 + a) as usize];
                !clear[*i] && pixel(x, y) == paper && (near(x - 1, y) || near(x + 1, y) || near(x, y - 1) || near(x, y + 1))
            }).collect();
            edge.into_iter().for_each(|i| clear[i] = true);
        }
        if !masked {
            arena.field = clear.iter().enumerate().map(|(i, c)| (screen.pixels[i], *c)).collect();
            arena.bars = (theirs, ours);
        }
        let field = &arena.field;

        // Le sol sous chacun, puis un cadre sous les barres de vie.
        let filled = |us: std::ops::Range<i32>, vs: std::ops::Range<i32>| vs.into_iter().any(|y| us.clone().any(|x| !field[(y * 160 + x) as usize].1));
        for (on, x, y, r) in [(filled(96..160, 8..56), 124, 54, 40), (filled(0..72, 48..96), 36, 95, 46)] {
            if !on { continue }
            let (cx, cy) = if x > 80 { (ox + x * k + side, oy + y * k) } else { (ox + x * k - side, oy + y * k + down) };
            let (rx, ry) = (r * k, r * k / 5);
            for (v, u) in (-ry..=ry).flat_map(|v| (-rx..=rx).map(move |u| (v, u))) {
                let d = (u * u) as f32 / (rx * rx) as f32 + (v * v) as f32 / (ry * ry) as f32;
                let (a, b) = (cx + u, cy + v);
                if d > 1.0 || !(0..wi).contains(&a) || !(0..hi).contains(&b) { continue }
                let (c, part) = if d > 0.82 { ([0, 0, 0, 255], 70.0) } else { (paper, 150.0) };
                blend(&mut rgba[((b * wi + a) * 4) as usize..], c, (part * s) as u32);
            }
        }
        let mut panel = |x0: i32, y0: i32, x1: i32, y1: i32, dx: i32, dy: i32| {
            for (y, x) in (y0 * k..y1 * k).flat_map(|y| (x0 * k..x1 * k).map(move |x| (y, x))) {
                let rim = (x - x0 * k).min(x1 * k - 1 - x).min(y - y0 * k).min(y1 * k - 1 - y);
                let corner = (x - x0 * k).min(x1 * k - 1 - x) + (y - y0 * k).min(y1 * k - 1 - y) < 2 * k;
                let (a, b) = (ox + x + dx, oy + y + dy);
                if corner || !(0..wi).contains(&a) || !(0..hi).contains(&b) { continue }
                let (c, part) = if rim < k { ([24, 24, 24, 255], 200.0) } else { (paper, 225.0) };
                blend(&mut rgba[((b * wi + a) * 4) as usize..], c, (part * s) as u32);
            }
        };
        if theirs { panel(3, -3, 91, 34, -edge, 0) }
        if ours { panel(70, 53, 162, 95, edge, down - 3 * k) }

        // Les quatre morceaux de l'écran, chacun à sa place.
        for y in 0..96 {
            for x in 0..160 {
                let (c, void) = field[(y * 160 + x) as usize];
                if void { continue }
                let (dx, dy) = match (x, y) {
                    (..88, ..32) => (if theirs { -edge } else { side }, 0),
                    (72.., 56..) => (if ours { edge } else { -side }, if ours { down - 3 * k } else { down }),
                    (72.., _) => (side, 0),
                    _ => (-side, down),
                };
                for (b, a) in (0..k).flat_map(|b| (0..k).map(move |a| (b, a))) {
                    let (a, b) = (ox + x * k + dx + a, oy + y * k + dy + b);
                    if (0..wi).contains(&a) && (0..hi).contains(&b) { rgba[((b * wi + a) * 4) as usize..][..4].copy_from_slice(&c) }
                }
            }
        }
        // Les textes et les menus par-dessus tout.
        for b in &boxes {
            for (y, x) in (b[1] * 8 * k..b[3] * 8 * k).flat_map(|y| (b[0] * 8 * k..b[2] * 8 * k).map(move |x| (y, x))) {
                let (u, v) = (ox + x, oy + y + down);
                if (0..hi).contains(&v) { rgba[((v * wi + u) * 4) as usize..][..4].copy_from_slice(&pixel(x / k, y / k)) }
            }
        }
        Some(Picture { width: w, height: h, rgba })
    }
}
