//! Le même décor en relief : caméra penchée, maisons et arbres dressés, personnages debout.
//!
//! Le dessin d'origine montre déjà la façade et le toit l'un au-dessus de l'autre. La façade se
//! dresse à sa place, le toit part vers l'arrière, et ce qu'ils cachaient redevient du sol.

use super::*;

/// Une case de 16 points du décor, rangée d'après ce qu'elle représente.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Flat,
    Stand,
    /// Le haut d'un grand arbre, porté par la case du dessous.
    Crown,
    Wall,
    Roof,
    Rock,
    /// Table, lit, comptoir : plus bas qu'un rocher.
    Low,
}

#[derive(Default)]
pub struct Tilt {
    depth: Vec<f32>,
    kinds: Vec<Kind>,
    /// Le sol, une fois retiré tout ce qui se dresse.
    floor: Vec<u8>,
    /// Silhouette d'une case, sans le fond blanc qui l'entoure.
    back: Vec<u8>,
    cut: HashMap<[(u8, u8); 4], [u16; 16]>,
}

/// Inclinaison de la caméra au-dessus du sol, distance au joueur, et points d'écran par point du jeu.
const PITCH: f32 = 46.0;
const FAR: f32 = 430.0;
const ZOOM: f32 = 2.4;
/// Vu de si haut, ce qui est debout paraît tassé : on l'étire d'autant.
const TALL: f32 = 1.25;
/// Hauteur d'un rocher.
const CLIFF: f32 = 11.0;

#[derive(Clone, Copy)]
struct Spot { x: f32, y: f32, z: f32, u: f32, v: f32 }

struct Scene<'a> {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
    depth: &'a mut [f32],
    /// Point du sol au centre de l'image.
    eye: (f32, f32),
    sin: f32,
    cos: f32,
    lens: f32,
    ink: [[u8; 4]; 64],
}

impl Scene<'_> {
    /// Sur l'écran : position, puis l'inverse de la distance.
    fn project(&self, x: f32, y: f32, z: f32) -> [f32; 3] {
        let (dx, dy) = (x - self.eye.0, y - self.eye.1);
        let far = (FAR - dy * self.cos - z * self.sin).max(1.0);
        [self.w as f32 / 2.0 + self.lens * dx / far, self.h as f32 / 2.0 + self.lens * (dy * self.sin - z * self.cos) / far, 1.0 / far]
    }

    /// Une surface à quatre coins. `pick` donne la teinte d'un point du dessin, ou rien s'il est transparent.
    /// `ghost` : ce qui est caché se devine encore.
    fn quad(&mut self, c: [Spot; 4], light: f32, ghost: bool, pick: impl Fn(i32, i32) -> Option<usize>) {
        let p = c.map(|s| self.project(s.x, s.y, s.z));
        let (w, h) = (self.w as f32, self.h as f32);
        if p.iter().all(|p| p[0] < 0.0) || p.iter().all(|p| p[0] >= w) || p.iter().all(|p| p[1] < 0.0) || p.iter().all(|p| p[1] >= h) { return }
        let light = (light * 256.0) as u32;
        let ink = &self.ink;
        let ink = |s: usize| { let [r, g, b, _] = ink[s & 63]; let k = |c: u8| (c as u32 * light >> 8) as u8; [k(r), k(g), k(b), 255] };
        for t in [[0, 1, 2], [0, 2, 3]] {
            let [a, b, d] = t.map(|i| p[i]);
            let area = (b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1]);
            if area.abs() < 1e-3 { continue }
            let edge = |k: fn(f32, f32) -> f32, i: usize| k(k(a[i], b[i]), d[i]);
            let (top, bottom) = (edge(f32::min, 1).max(0.0).ceil() as usize, edge(f32::max, 1).min(self.h as f32 - 1.0));
            let (left, right) = (edge(f32::min, 0).max(0.0), edge(f32::max, 0).min(self.w as f32 - 1.0));
            if bottom < 0.0 || right < left { continue }
            // Chaque valeur change d'autant à chaque pas : tout se calcule de proche en proche.
            let slope = |k: [f32; 3]| {
                let (e, f) = (k[1] - k[0], k[2] - k[0]);
                ((e * (d[1] - a[1]) - f * (b[1] - a[1])) / area, (f * (b[0] - a[0]) - e * (d[0] - a[0])) / area)
            };
            let at = |i: usize, k: usize| match k { 0 => p[i][2], 1 => c[i].u * p[i][2], _ => c[i].v * p[i][2] };
            let parts = [0, 1, 2].map(|k| { let v = t.map(|i| at(i, k)); (v[0], slope(v)) });
            let sides = [(b, d), (d, a), (a, b)].map(|(m, n)| (m, n[0] - m[0], n[1] - m[1]));
            for y in top..=bottom as usize {
                let fy = y as f32;
                // Bornes de la ligne dans le triangle.
                let (mut from, mut to) = (left, right);
                for (m, ex, ey) in sides {
                    let (base, step) = ((ex * (fy - m[1]) + ey * m[0]) * area.signum(), -ey * area.signum());
                    if step.abs() < 1e-6 { if base < 0.0 { to = -1.0 } } else if step > 0.0 { from = from.max(-base / step) } else { to = to.min(-base / step) }
                }
                if to < from { continue }
                let first = from.ceil() as usize;
                let mut v = parts.map(|(s, (gx, gy))| s + gx * (first as f32 - a[0]) + gy * (fy - a[1]));
                for x in first..=to as usize {
                    let i = y * self.w + x;
                    let near = v[0] >= self.depth[i] - 1e-6;
                    if near || ghost {
                        if let Some(s) = pick((v[1] / v[0]).floor() as i32, (v[2] / v[0]).floor() as i32) {
                            let out = &mut self.rgba[i * 4..i * 4 + 4];
                            if near { out.copy_from_slice(&ink(s)); self.depth[i] = v[0] } else {
                                out.iter_mut().zip(ink(s)).for_each(|(o, n)| *o = ((*o as u16 + n as u16) / 2) as u8);
                            }
                        }
                    }
                    (0..3).for_each(|k| v[k] += parts[k].1.0);
                }
            }
        }
    }
}

/// Ce que représente une case, d'après ses quatre dessins. Décor 0 : villes et routes ; 3 : forêts.
/// Ailleurs, on ne sait que ce qui bloque le passage : `solid`, et `high` contre le mur du fond.
fn kind(t: [(u8, u8); 4], solid: bool, high: bool) -> Kind {
    let [(a, set), (b, _), (c, _), (d, _)] = t;
    if set == 3 {
        return match [a, b, c, d] {
            [0x04, 0x05, ..] | [0x06, 0x07, ..] => Kind::Crown,
            [0x24, 0x25, ..] | [0x26, 0x27, ..] | [0x02, 0x03, ..] | [0x21, 0x22, ..] | [0x54, 0x55, ..] => Kind::Stand,
            _ => Kind::Flat,
        };
    }
    if set != 0 {
        return match (solid && c != 0x14, set) {
            // Le dessus des plateaux, dans les grottes : on y marche, en hauteur.
            _ if set == 17 && a == 0x05 => Kind::Rock,
            (false, _) => Kind::Flat,
            (_, 17 | 23) => Kind::Rock,
            _ if high => Kind::Wall,
            _ => Kind::Low,
        };
    }
    match [a, b, c, d] {
        [0x2A, 0x2B, ..] | [0x40, 0x41, ..] | [0x2D, 0x2E, ..] | [0x46, 0x47, ..] | [0x0E, 0x0E, ..] => Kind::Stand,
        [0x01 | 0x11, ..] | [0x05 | 0x06 | 0x07, ..] | [0x08, _, 0x18, _] | [0x12, 0x12, 0x12, 0x12] | [0x15, 0x38, ..] | [0x38, 0x15 | 0x19, ..]
            | [0x4C, 0x53, ..] | [0x53, ..] => Kind::Roof,
        [0x0A | 0x0B | 0x0F | 0x4B | 0x17 | 0x42 | 0x44 | 0x3F, ..] | [0x12, ..] | [0x5A, ..] | [0x15, 0x16, ..] | [0x18, 0x19, ..] | [0x25, 0x26, ..] | [0x28, 0x29, ..] => Kind::Wall,
        [0x22, 0x1F | 0x2F | 0x0A, ..] | [0x23, 0x0A, ..] => Kind::Wall,
        t if t.iter().filter(|t| matches!(t, 0x24 | 0x27 | 0x34 | 0x36 | 0x37)).count() > 1 => Kind::Rock,
        _ => Kind::Flat,
    }
}

/// Seconde génération : d'après ce qu'en fait le jeu (marcher, nager, se cogner) et la palette des quatre dessins.
/// Les façades se trouvent ensuite, sous les toits.
fn kind2(hit: u8, pals: [u8; 4], land: u8, high: bool) -> Kind {
    let many = |p: u8| pals.iter().filter(|q| **q == p).count() > 2;
    // Ce qui arrête le joueur, sauf l'eau.
    let solid = matches!(hit, 0x07 | 0x0F | 0x12 | 0x15 | 0x1A | 0x1D | 0x90..=0x9F);
    match land {
        // Villes et routes.
        1 | 2 => if many(6) && solid { Kind::Roof } else if !solid { Kind::Flat } else if pals.contains(&2) || many(0) { Kind::Stand } else { Kind::Rock },
        // Grottes.
        4 | 7 => if solid { Kind::Rock } else { Kind::Flat },
        _ => if !solid { Kind::Flat } else if high { Kind::Wall } else { Kind::Low },
    }
}

impl Pokemon {
    /// Ce qui arrive au joueur sur une case de 16 points (seconde génération).
    fn hit(&self, gb: Gb, wide: &Wide, x: i32, y: i32) -> u8 {
        let g = &self.game;
        let here = &wide.lands[0];
        let (bx, by) = (x.div_euclid(2), y.div_euclid(2));
        let (block, set, part) = if (0..here.w).contains(&bx) && (0..here.h).contains(&by) {
            (gb.ram(g.blocks.wrapping_add(((by + 3) * (here.w + 6) + bx + 3) as u16)), here.tiles, (x & 1) + (y & 1) * 2)
        } else if let Some(l) = wide.lands[1..].iter().find(|l| (l.x..l.x + l.w * 2).contains(&x) && (l.y..l.y + l.h * 2).contains(&y)) {
            let (u, v) = (x - l.x, y - l.y);
            (gb.rom(l.blocks.0, l.blocks.1.wrapping_add((v / 2 * l.w + u / 2) as u16)), l.tiles, (u & 1) + (v & 1) * 2)
        } else { (wide.edge, here.tiles, (x & 1) + (y & 1) * 2) };
        let (bank, list) = match wide.sets {
            Some((table, now)) if set != now => {
                let at = |i: usize| gb.rom.get(table + set as usize * 15 + 6 + i).copied().unwrap_or(0);
                (at(0), u16::from_le_bytes([at(1), at(2)]))
            }
            _ => (gb.ram(g.tileset + 6), gb.ram16(g.tileset + 7)),
        };
        gb.rom(bank, list.wrapping_add(block as u16 * 4 + part as u16))
    }

    pub(in crate::pokemon) fn tilt(&self, gb: Gb, wide: &mut Wide, screen: &Frame, (w, h): (usize, usize), colors: &[[u8; 4]]) -> Option<Picture> {
        let second = self.game.second;
        // De quoi remplir l'image jusqu'en haut, où la vue porte loin.
        let (aw, ah) = (w * 16 / 10 / 2 / 16 * 16, 384);
        let view = self.paint(gb, wide, screen, (aw, ah), colors)?;
        let mut tilt = std::mem::take(&mut wide.tilt);
        let (gx, gy, gw) = wide.frame;
        let gh = wide.grid.len() as i32 / gw;
        let (left, top) = (view.x, view.y);
        let art = |x: i32, y: i32| {
            let (x, y) = (x - left, y - top);
            if x < 0 || y < 0 || x >= aw as i32 || y >= ah as i32 { 0 } else { wide.shades[view.from + y as usize * view.row + x as usize] as usize }
        };
        // Cases de 16 points entièrement connues.
        let (cx, cy) = (gx.div_euclid(2) + (gx & 1), gy.div_euclid(2) + (gy & 1));
        let (cw, ch) = ((gx + gw).div_euclid(2) - cx, (gy + gh).div_euclid(2) - cy);
        let four = |x: i32, y: i32| [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(u, v)| wide.grid[(((y + cy) * 2 + v - gy) * gw + (x + cx) * 2 + u - gx) as usize]);
        // Les cases où l'on marche, pour le décor du lieu ; rien ne se dresse hors de ses limites.
        let now = wide.lands[0].tiles;
        let (wide_by, high_by) = (wide.lands[0].w * 2, wide.lands[0].h * 2);
        let list = wide.sets.map_or(0, |(p, now)| p + now as usize * 12 + 5);
        let list = u16::from_le_bytes([0, 1].map(|i| gb.rom.get(list + i).copied().unwrap_or(0)));
        let free: Vec<u8> = (0..64).map(|i| gb.rom(1, list.wrapping_add(i))).take_while(|t| *t != 0xFF).collect();
        // Ville, route, intérieur, grotte… dans la fiche du lieu de la seconde génération.
        let land = if second {
            let ((group, map), (bank, list)) = (self.spot(gb), self.game.places[0]);
            gb.rom(bank, gb.rom16(bank, list + (group.max(1) as u16 - 1) * 2).wrapping_add((map.max(1) as u16 - 1) * 9 + 2))
        } else { 0 };
        let solid = |x: i32, y: i32| {
            (0..wide_by).contains(&(x + cx)) && (0..high_by).contains(&(y + cy)) && { let t = four(x, y)[2]; t.1 == now && !free.contains(&t.0) }
        };
        tilt.kinds.clear();
        tilt.kinds.extend((0..ch).flat_map(|y| (0..cw).map(move |x| (x, y))).map(|(x, y)| {
            let rank = y + cy;
            if second {
                let t = four(x, y);
                let inside = (0..wide_by).contains(&(x + cx)) && (0..high_by).contains(&(y + cy));
                if !inside && !matches!(land, 1 | 2) { return Kind::Flat }
                let hit = self.hit(gb, wide, x + cx, y + cy);
                let up = || self.hit(gb, wide, x + cx, y + cy - 1) == 0x07;
                return kind2(hit, t.map(|(tile, set)| self.tint(gb, wide, tile, set) & 7), land, rank == 0 || rank == 1 && up());
            }
            kind(four(x, y), solid(x, y), rank == 0 || rank == 1 && y > 0 && solid(x, y - 1))
        }));
        // Sous un toit, la façade descend jusqu'au sol, porte comprise.
        if second && matches!(land, 1 | 2) {
            for i in cw as usize..tilt.kinds.len() {
                let (x, y) = (i as i32 % cw, i as i32 / cw);
                let hit = self.hit(gb, wide, x + cx, y + cy);
                if matches!(tilt.kinds[i - cw as usize], Kind::Roof | Kind::Wall) && tilt.kinds[i] != Kind::Roof && matches!(hit, 0x07 | 0x70..=0x7F) && !four(x, y).iter().any(|(t, s)| self.tint(gb, wide, *t, *s) & 7 == 2) {
                    tilt.kinds[i] = Kind::Wall;
                }
            }
        }
        let kinds = &tilt.kinds;
        #[cfg(feature = "essai")]
        if std::env::var_os("CASES").is_some() {
            println!("cases {cx},{cy} {cw}x{ch} lieu {wide_by}x{high_by}");
            for y in 0..ch { println!("{:3} {}", y + cy, (0..cw).map(|x| { let t = four(x, y); let k = match kinds[(y * cw + x) as usize] { Kind::Flat => '.', Kind::Stand => 'S', Kind::Crown => 'C', Kind::Wall => 'W', Kind::Roof => 'R', Kind::Rock => 'K', Kind::Low => 'L' }; format!("{k}{:02x}{:02x}{:02x}{:02x}", t[0].0, t[1].0, t[2].0, t[3].0) }).collect::<Vec<_>>().join(" ")) }
        }
        let what = |x: i32, y: i32| if (0..cw).contains(&x) && (0..ch).contains(&y) { kinds[(y * cw + x) as usize] } else { Kind::Flat };

        // Le sol sous ce qui se dresse : celui de la case voisine la plus proche, d'abord devant.
        let mut near: Vec<(i32, i32)> = (-6..=6).flat_map(|v| (-6..=6).map(move |u| (u, v))).filter(|p| *p != (0, 0)).collect();
        near.sort_by_key(|(u, v)| (u * u + v * v, -v, *u));
        tilt.floor.clear();
        (0..ah).for_each(|y| tilt.floor.extend_from_slice(&wide.shades[view.from + y * view.row..][..aw]));
        for y in 0..ch {
            for x in 0..cw {
                if matches!(what(x, y), Kind::Flat | Kind::Rock | Kind::Low) { continue }
                let free = near.iter().copied().find(|(u, v)| {
                    (0..cw).contains(&(x + u)) && (0..ch).contains(&(y + v)) && what(x + u, y + v) == Kind::Flat && four(x + u, y + v).iter().all(|t| second || !matches!(t.0, 0x14 | 0x31..=0x33)) && (!second || !matches!(self.hit(gb, wide, x + u + cx, y + v + cy), 0x20..=0x3F))
                });
                for v in 0..16 {
                    for u in 0..16 {
                        let (px, py) = ((x + cx) * 16 + u - left, (y + cy) * 16 + v - top);
                        if px < 0 || py < 0 || px >= aw as i32 || py >= ah as i32 { continue }
                        tilt.floor[py as usize * aw + px as usize] = free.map_or(0, |(a, b)| art((x + a + cx) * 16 + u, (y + b + cy) * 16 + v) as u8);
                    }
                }
            }
        }

        tilt.depth.clear();
        tilt.depth.resize(w * h, 0.0);
        let (sin, cos) = PITCH.to_radians().sin_cos();
        let (mx, my) = ((aw as i32 - 160) / 2, (ah as i32 - 144) / 2);
        let eye = ((left + mx + 72) as f32, (top + my + 68) as f32);
        let lens = FAR * ZOOM * w as f32 / 640.0;
        let mut s = Scene { w, h, rgba: vec![0; w * h * 4], depth: &mut tilt.depth, eye, sin, cos, lens, ink: wide.ink };

        // Le sol : sur une ligne de l'écran, tout est à la même distance.
        let sky = wide.ink[0].map(|c| (c as f32 * 0.8) as u8);
        for y in 0..h {
            let k = (y as f32 - h as f32 / 2.0) / lens;
            let dy = k * FAR / (sin + k * cos);
            let far = FAR - dy * cos;
            let row = (eye.1 + dy).floor() as i32 - top;
            let step = far / lens;
            // En seize bits après la virgule : des entiers suffisent, et vont bien plus vite.
            let mut x = ((eye.0 - w as f32 / 2.0 * step - left as f32) * 65536.0) as i32;
            let step = (step * 65536.0) as i32;
            s.depth[y * w..][..w].fill(1.0 / far - 1e-5);
            let line = if (0..ah as i32).contains(&row) { &tilt.floor[row as usize * aw..][..aw] } else { &[][..] };
            for out in s.rgba[y * w * 4..][..w * 4].as_chunks_mut::<4>().0 {
                *out = line.get((x >> 16) as usize).map_or(sky, |c| wide.ink[*c as usize & 63]);
                x += step;
            }
        }

        let mut gaps: Vec<(i32, i32)> = vec![];
        for y in 0..ch {
            for x in 0..cw {
                let (l, b) = (((x + cx) * 16) as f32, ((y + cy + 1) * 16) as f32);
                let r = l + 16.0;
                let (ix, iy) = ((x + cx) * 16, (y + cy) * 16);
                match what(x, y) {
                    Kind::Stand => {
                        let f = b - 4.0;
                        for k in 0..if what(x, y - 1) == Kind::Crown { 2 } else { 1 } {
                            let iy = iy - k * 16;
                            // Coupée par le bord de la vue : sa silhouette serait fausse.
                            if ix < left || iy < top { continue }
                            let mask = *tilt.cut.entry(four(x, y - k)).or_insert_with(|| outline(|u, v| art(ix + u, iy + v)));
                            let (low, v0) = (k as f32 * 16.0 * TALL, iy as f32);
                            let high = low + 16.0 * TALL;
                            let c = |x, z, u, v| Spot { x, y: f, z, u, v };
                            s.quad([c(l, high, l, v0), c(r, high, r, v0), c(r, low, r, v0 + 16.0), c(l, low, l, v0 + 16.0)], 1.0, false, |u, v| {
                                let (a, b) = (u.clamp(ix, ix + 15), v.clamp(iy, iy + 15));
                                (mask[(b - iy) as usize] >> (a - ix) & 1 != 0).then(|| art(a, b))
                            });
                        }
                    }
                    Kind::Wall | Kind::Roof if !matches!(what(x, y + 1), Kind::Wall | Kind::Roof) => {
                        // Un avant-toit compte parfois pour du mur, parfois pour du toit : tout le bâtiment suit sa colonne du milieu.
                        let solid = |x: i32| matches!(what(x, y), Kind::Wall | Kind::Roof) && !matches!(what(x, y + 1), Kind::Wall | Kind::Roof);
                        let (mut a, mut z) = (x, x);
                        while solid(a - 1) { a -= 1 }
                        while solid(z + 1) { z += 1 }
                        let mid = (a + z) / 2;
                        let count = |from: i32, k: Kind| (0..).take_while(|i| what(mid, y - from - i) == k).count() as i32;
                        let front = count(0, Kind::Wall);
                        let roof = count(front, Kind::Roof);
                        let high = (front * 16).max(8) as f32 * TALL;
                        let (deep, rise) = ((roof * 16 + 8) as f32, roof as f32 * 5.0);
                        let back = b - deep;
                        let c = |x, y, z, u, v| Spot { x, y, z, u, v };
                        let (wall, ridge) = (b - front as f32 * 16.0, b - (front + roof) as f32 * 16.0);
                        let sane = move |u: i32, v: i32, t: f32, b: f32| (u.clamp(ix, ix + 15), v.clamp(t as i32, b as i32 - 1));
                        // À côté de la façade, le jeu dessine une ombre : le mur ne commence qu'à son trait noir.
                        let trim = |from: i32, way: i32| {
                            let mut all: Vec<i32> = (wall as i32..b as i32).filter_map(|v| (0..12).find(|i| art(from + way * i, v) & 3 == 3)).collect();
                            all.sort();
                            all.get(all.len() / 2).copied().unwrap_or(0)
                        };
                        let (first, last) = ((a + cx) * 16, (z + cx) * 16 + 15);
                        let (il, ir) = (if x == a { trim(first, 1) } else { 0 }, if x == z { trim(last, -1) } else { 0 });
                        // Entre deux maisons collées aussi : une bande sans trait noir, entre deux longs traits.
                        if x == a || gaps.is_empty() {
                            let dark = |u: i32| (wall as i32..b as i32).filter(|v| art(u, *v) & 3 == 3).count() as i32;
                            let bars: Vec<i32> = (first..=last).filter(|u| front > 0 && dark(*u) * 10 >= front * 16 * 6).collect();
                            gaps = bars.windows(2).map(|p| (p[0] + 1, p[1])).filter(|(m, n)| (4..=16).contains(&(n - m)) && (*m..*n).filter(|u| dark(*u) == 0).count() > 3).collect();
                            gaps.push((i32::MIN, i32::MIN));
                        }
                        if front > 0 {
                            s.quad([c(l, b, high, l, wall), c(r, b, high, r, wall), c(r, b, 0.0, r, b), c(l, b, 0.0, l, b)], 1.0, false, |u, v| { let (u, v) = sane(u, v, wall, b); (u >= ix + il && u <= ix + 15 - ir && (art(u, v) & 3 == 3 || !gaps.iter().any(|(m, n)| (*m..*n).contains(&u)))).then(|| art(u, v)) });
                        }
                        if roof > 0 {
                            s.quad([c(l, back, high + rise, l, ridge), c(r, back, high + rise, r, ridge), c(r, b, high, r, wall), c(l, b, high, l, wall)], 1.0, false, |u, v| {
                                let (u, v) = sane(u, v, ridge, wall);
                                // Le blanc autour du toit n'en fait pas partie.
                                let s = art(u, v);
                                (s & 3 != 0 || (x != a && x != z) || (ridge as i32..v).any(|k| art(u, k) & 3 != 0)).then_some(s)
                            });
                        } else {
                            s.quad([c(l, back, high, l, 0.0), c(r, back, high, r, 0.0), c(r, b, high, r, 1.0), c(l, b, high, l, 1.0)], 0.85, false, |_, _| Some(1));
                        }
                        // Le côté, quand rien ne le touche.
                        for (edge, next) in [(l, x - 1), (r, x + 1)] {
                            if matches!(what(next, y), Kind::Wall | Kind::Roof) || (edge == l) == (edge < eye.0) { continue }
                            let (way, from, cut) = if edge == l { (1, first, il) } else { (-1, last, ir) };
                            // Le mur reprend les lignes de la façade ; le toit, lui, penche vers l'intérieur.
                            let (side, line) = (edge + (way * cut) as f32, {
                                let dark = |i: &i32| (wall as i32..b as i32).filter(|v| art(from + way * i, *v) & 3 == 3).count();
                                from + way * (cut + 1..cut + 8).min_by_key(dark).unwrap_or(0)
                            });
                            if front > 0 {
                                s.quad([c(side, back, high, 0.0, wall), c(side, b, high, deep, wall), c(side, b, 0.0, deep, b), c(side, back, 0.0, 0.0, b)], 0.7, false,
                                    |_, v| Some(art(line, v.clamp(wall as i32, b as i32 - 1))));
                            }
                            if roof > 0 {
                                let lean = (0..16).find(|i| art(from + way * i, ridge as i32 + 2) & 3 != 0).unwrap_or(16) as f32 * way as f32;
                                let tone = art(from + way * 20, ridge as i32 + 9) & !3 | 2;
                                let tip = c(edge + lean, back, high + rise, 0.0, 0.0);
                                s.quad([c(edge, back, high, 0.0, 0.0), tip, tip, c(edge, b, high, 0.0, 0.0)], 0.75, false, |_, _| Some(tone));
                            }
                        }
                    }
                    me @ (Kind::Rock | Kind::Low) => {
                        let z = if me == Kind::Low { 7.0 } else { CLIFF };
                        let c = |x, y, z, u, v| Spot { x, y, z, u, v };
                        let t = b - 16.0;
                        s.quad([c(l, t, z, l, t), c(r, t, z, r, t), c(r, b, z, r, b), c(l, b, z, l, b)], 1.0, false, |u, v| Some(art(u, v)));
                        if what(x, y + 1) != me {
                            s.quad([c(l, b, z, l, b - z), c(r, b, z, r, b - z), c(r, b, 0.0, r, b), c(l, b, 0.0, l, b)], 0.75, false, |u, v| Some(art(u, v.min(iy + 15))));
                        }
                        for (edge, next, u) in [(l, x - 1, ix), (r, x + 1, ix + 15)] {
                            if what(next, y) == me || (edge == l) == (edge < eye.0) { continue }
                            s.quad([c(edge, t, z, t, 0.0), c(edge, b, z, b, 0.0), c(edge, b, 0.0, b, z), c(edge, t, 0.0, t, z)], 0.6, false, |v, _| Some(art(u, v)));
                        }
                    }
                    _ => {}
                }
            }
        }

        tilt.back.clone_from(&s.rgba);
        // Les personnages, tels que le jeu les anime ; au loin, immobiles.
        let (sx, sy) = (left + mx, top + my);
        let mut stand = |x: i32, y: i32, pick: &dyn Fn(i32, i32) -> usize| {
            let (l, b) = (x as f32, (y + 16) as f32);
            let base = if what((x + 8).div_euclid(16) - cx, (y + 8).div_euclid(16) - cy) == Kind::Rock { CLIFF } else { 0.0 };
            let c = |x, z, u, v| Spot { x, y: b, z: z + base, u, v };
            s.quad([c(l, 16.0 * TALL, 0.0, 0.0), c(l + 16.0, 16.0 * TALL, 16.0, 0.0), c(l + 16.0, 0.0, 16.0, 16.0), c(l, 0.0, 0.0, 16.0)], 1.0, true, |u, v| {
                let p = pick(u.clamp(0, 15), v.clamp(0, 15));
                (p & 3 > 0).then(|| if second { p } else { BODY[p] })
            });
        };
        for i in 0..10u16 {
            let part = |k: u16| [0, 1, 2, 3].map(|n| gb.ram(self.game.tilemap - 0xA0 + i * 16 + k * 4 + n) as i32);
            let all = [part(0), part(1), part(2), part(3)];
            let (x, y) = (all.iter().map(|p| p[1]).min().unwrap_or(0), all.iter().map(|p| p[0]).min().unwrap_or(0));
            if y == 0 || y >= 160 || x == 0 || x >= 168 || all.iter().any(|p| p[0] - y > 8 || p[1] - x > 8) { continue }
            stand(sx + x - 8, sy + y - 16 + 4, &|u, v| {
                let Some(p) = all.iter().find(|p| p[1] - x == u / 8 * 8 && p[0] - y == v / 8 * 8) else { return 0 };
                let (a, b) = (if p[3] & 0x20 != 0 { 7 - u % 8 } else { u % 8 }, if p[3] & 0x40 != 0 { 7 - v % 8 } else { v % 8 });
                let color = look(gb, p[2] as usize + if second && p[3] & 8 != 0 { 512 } else { 0 }, a, b);
                // Chaque personnage a sa palette, rangée après celles du décor.
                if second && color > 0 { 32 + (p[3] as usize & 7) * 4 + color } else { color }
            });
        }
        for (x, y, first, flip) in self.others(gb) {
            // Ceux que l'écran du jeu montre sont déjà là.
            if (sx - 15..sx + 160).contains(&x) && (sy - 11..sy + 148).contains(&y) { continue }
            stand(x, y, &|u, v| look(gb, first, if flip { 15 - u } else { u }, v));
        }

        // Les textes et les menus, à plat par-dessus : leurs cases viennent après les 96 du décor.
        let k = h / 180;
        let (ox, oy) = ((w - 160 * k) / 2, (h - 144 * k) / 2);
        for (u, v) in (0..18).flat_map(|v| (0..20).map(move |u| (u, v))).filter(|(u, v)| wide.text[v * 20 + u]) {
            for y in 0..8 * k {
                for x in 0..8 * k {
                    let c = screen.pixels[(v * 8 + y / k) * 160 + u * 8 + x / k];
                    s.rgba[((oy + v * 8 * k + y) * w + ox + u * 8 * k + x) * 4..][..4].copy_from_slice(&c);
                }
            }
        }
        let rgba = s.rgba;
        std::mem::swap(&mut wide.arena.back, &mut tilt.back);
        wide.tilt = tilt;
        Some(Picture { width: w, height: h, rgba })
    }
}

/// Les points d'une case qui ne sont pas le fond : le blanc relié au bord n'en fait pas partie.
fn outline(art: impl Fn(i32, i32) -> usize) -> [u16; 16] {
    let mut keep = [0xFFFFu16; 16];
    let mut todo: Vec<(i32, i32)> = (0..16).flat_map(|i| [(i, 0), (0, i), (15, i), (i, 15)]).collect();
    while let Some((x, y)) = todo.pop() {
        if !(0..16).contains(&x) || !(0..16).contains(&y) || keep[y as usize] >> x & 1 == 0 || art(x, y) & 3 != 0 { continue }
        keep[y as usize] &= !(1 << x);
        todo.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
    }
    keep
}
