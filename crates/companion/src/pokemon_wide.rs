//! Vue élargie des Pokémon de la première génération : l'image du jeu au centre, et la suite de la carte autour.

use super::*;

#[path = "pokemon_tilt.rs"]
mod tilt;
#[path = "pokemon_dressed.rs"]
mod dressed;
#[path = "pokemon_arena.rs"]
mod arena;

/// Numéro d'un lieu ; dans la seconde génération, son groupe puis son rang.
type Spot = (u8, u8);

/// Un lieu posé autour de celui du joueur : son coin en cases de 16 points, sa taille en blocs.
struct Land { map: Spot, x: i32, y: i32, w: i32, h: i32, blocks: (u8, u16), tiles: u8 }

pub struct Wide {
    /// Lieu pour lequel la suite a été préparée, et ses voisins.
    map: Option<(Spot, u8)>,
    lands: Vec<Land>,
    /// Bloc qui borde le lieu, et la table des décors.
    edge: u8,
    sets: Option<(usize, u8)>,
    shades: Vec<u8>,
    /// Couleur de chaque teinte : quatre par palette du décor, puis des personnages. Une seule palette dans la première génération.
    ink: [[u8; 4]; 64],
    /// Décors des voisins, sortis de leur compression (seconde génération).
    packs: HashMap<u8, Vec<u8>>,
    /// Cases de l'écran qui portent un texte ou un menu.
    text: Vec<bool>,
    /// Les cases dessinées, avec leur décor ; leur coin et leur largeur, en cases de 8 points.
    grid: Vec<(u8, u8)>,
    frame: (i32, i32, i32),
    tilt: tilt::Tilt,
    pub(super) arena: arena::Arena,
    /// Dernier lieu dessiné.
    drawn: Option<(Spot, u8)>,
    /// Images depuis lesquelles la vue d'avant est gardée.
    held: u32,
    /// Garder la vue d'avant, cette fois.
    pub(super) keep: bool,
    /// L'écran montre autre chose : le lieu se dessine de mémoire, sans le comparer.
    pub(super) blind: bool,
}

impl Default for Wide {
    fn default() -> Self {
        Self {
            map: None, lands: vec![], edge: 0, sets: None, shades: vec![], ink: [[0; 4]; 64], packs: HashMap::new(), text: vec![], grid: vec![], frame: (0, 0, 0),
            tilt: Default::default(), arena: Default::default(), drawn: None, held: 0, keep: false, blind: false,
        }
    }
}

impl Wide {
    /// L'écran s'est vidé : l'attente d'une image juste recommence à zéro.
    pub(super) fn rest(&mut self) { self.held = 0 }
}

/// Ce qui vient d'être dessiné : coin de la vue en points du lieu, largeur d'une ligne et début de la première.
struct View { x: i32, y: i32, row: usize, from: usize }

/// Teinte du décor pour chaque teinte d'un personnage ; la première est transparente.
const BODY: [usize; 4] = [0, 0, 1, 3];

/// Un point d'un dessin de deux cases sur deux.
fn look(gb: Gb, first: usize, u: i32, v: i32) -> usize {
    // Un rang au-delà de 512 : seconde moitié de la mémoire vidéo.
    let p = (first + (v / 8 * 2 + u / 8) as usize) * 16 + (v % 8) as usize * 2;
    let bit = |i: usize| (gb.vram.get(p + i).copied().unwrap_or(0) >> (7 - u % 8) & 1) as usize;
    bit(0) | bit(1) << 1
}

impl Pokemon {
    fn spot(&self, gb: Gb) -> Spot { (gb.ram(self.game.map), if self.game.second { gb.ram(self.game.map + 1) } else { 0 }) }

    /// Numéro du décor en cours.
    fn scene(&self, gb: Gb) -> u8 { gb.ram(self.game.size - if self.game.second { 5 } else { 1 }) }

    /// Fiche d'un lieu, posé à l'endroit donné ; puis le bloc qui le borde, et ses voisins avec leur coin, en cases.
    fn land(&self, gb: Gb, map: Spot, x: i32, y: i32) -> (Land, u8, Vec<(Spot, i32, i32)>) {
        let second = self.game.second;
        let (bank, head, tiles) = if second {
            let (b, list) = self.game.places[0];
            let at = gb.rom16(b, list + (map.0.max(1) as u16 - 1) * 2).wrapping_add((map.1.max(1) as u16 - 1) * 9);
            (gb.rom(b, at), gb.rom16(b, at + 3), gb.rom(b, at + 1))
        } else {
            let [list, banks] = self.game.extra.headers();
            let (b, at) = (gb.rom(banks.0, banks.1 + map.0 as u16), gb.rom16(list.0, list.1 + map.0 as u16 * 2));
            (b, at, gb.rom(b, at))
        };
        let size = |head: u16, bank: u8| (gb.rom(bank, head + 1) as i32, gb.rom(bank, head + 2) as i32);
        let (h, w) = size(head, bank);
        let blocks = if second { (gb.rom(bank, head + 3), gb.rom16(bank, head + 4)) } else { (bank, gb.rom16(bank, head + 3)) };
        let sides = gb.rom(bank, head + if second { 11 } else { 9 });
        let mut at = head + if second { 12 } else { 10 };
        let mut out = vec![];
        // Nord, sud, ouest, est : onze octets chacun, ou douze quand le numéro en prend deux.
        for side in 0..4 {
            if sides >> (3 - side) & 1 == 0 { continue }
            let next = (gb.rom(bank, at), if second { gb.rom(bank, at + 1) } else { 0 });
            at += second as u16;
            let (b, n) = if second {
                let (b, list) = self.game.places[0];
                let e = gb.rom16(b, list + (next.0.max(1) as u16 - 1) * 2).wrapping_add((next.1.max(1) as u16 - 1) * 9);
                (gb.rom(b, e), gb.rom16(b, e + 3))
            } else {
                let [list, banks] = self.game.extra.headers();
                (gb.rom(banks.0, banks.1 + next.0 as u16), gb.rom16(list.0, list.1 + next.0 as u16 * 2))
            };
            let (nh, nw) = size(n, b);
            let (dy, dx) = (gb.rom(bank, at + 7) as i8 as i32, gb.rom(bank, at + 8) as i8 as i32);
            out.push(match side { 0 => (next, -dx, -nh * 2), 1 => (next, -dx, h * 2), 2 => (next, -nw * 2, -dy), _ => (next, w * 2, -dy) });
            at += 11;
        }
        let edge = if second { gb.rom(bank, head) } else { gb.rom(bank, gb.rom16(bank, at)) };
        (Land { map, x, y, h, w, blocks, tiles }, edge, out)
    }

    /// Le lieu du joueur, puis ses voisins et les leurs.
    fn survey_wide(&self, gb: Gb, wide: &mut Wide) {
        let g = &self.game;
        let (map, tiles) = (self.spot(gb), self.scene(gb));
        let (here, edge, near) = self.land(gb, map, 0, 0);
        wide.edge = edge;
        wide.lands = vec![here];
        let mut todo = std::collections::VecDeque::from([(0, 0, near)]);
        while let Some((x, y, near)) = todo.pop_front() {
            for (next, dx, dy) in near {
                if wide.lands.len() >= 12 || wide.lands.iter().any(|l| l.map == next) { continue }
                let (l, _, n) = self.land(gb, next, x + dx, y + dy);
                todo.push_back((l.x, l.y, n));
                wide.lands.push(l);
            }
        }
        // La fiche du décor en cours est en mémoire : la retrouver dans la cartouche donne toute la table.
        let size = self.card();
        let now: Vec<u8> = (0..size as u16 - 1).map(|i| gb.ram(g.tileset + i)).collect();
        // Certains décors y sont écrits plusieurs fois : c'est le premier qu'on trouve.
        let first = match tiles { _ if g.second => tiles, 4 => 1, 6 => 2, 7 => 5, 10 | 12 => 9, t => t };
        wide.sets = gb.rom.windows(now.len()).position(|w| w == now).and_then(|p| p.checked_sub(first as usize * size)).map(|p| (p, tiles));
        if g.second && let Some((table, _)) = wide.sets {
            for set in wide.lands.iter().map(|l| l.tiles) {
                let at = |i: usize| gb.rom.get(table + set as usize * size + i).copied().unwrap_or(0);
                wide.packs.entry(set).or_insert_with(|| gfx::unpack_lz(gb, at(0), u16::from_le_bytes([at(1), at(2)]), 0x1000));
            }
        }
        wide.map = Some((map, tiles));
    }

    /// Le dessin d'un point : teinte de 0 à 3. `x` et `y` en cases de 8 points depuis le coin du lieu.
    fn tile_at(&self, gb: Gb, wide: &Wide, x: i32, y: i32) -> (u8, u8) {
        let g = &self.game;
        let (bx, by) = (x.div_euclid(4), y.div_euclid(4));
        let cell = (y.rem_euclid(4) * 4 + x.rem_euclid(4)) as u16;
        let here = &wide.lands[0];
        let block = if (0..here.w).contains(&bx) && (0..here.h).contains(&by) {
            Some((gb.ram(g.blocks.wrapping_add(((by + 3) * (here.w + 6) + bx + 3) as u16)), here.tiles))
        } else {
            wide.lands[1..].iter().find(|l| (l.x * 2..l.x * 2 + l.w * 4).contains(&x) && (l.y * 2..l.y * 2 + l.h * 4).contains(&y)).map(|l| {
                let (u, v) = ((x - l.x * 2) / 4, (y - l.y * 2) / 4);
                (gb.rom(l.blocks.0, l.blocks.1.wrapping_add((v * l.w + u) as u16)), l.tiles)
            })
        };
        let (block, set) = block.unwrap_or((wide.edge, here.tiles));
        // Un voisin peut commencer au milieu d'un bloc du nôtre.
        let cell = if let Some(l) = wide.lands[1..].iter().find(|l| !((0..here.w).contains(&bx) && (0..here.h).contains(&by)) && (l.x * 2..l.x * 2 + l.w * 4).contains(&x) && (l.y * 2..l.y * 2 + l.h * 4).contains(&y)) {
            ((y - l.y * 2).rem_euclid(4) * 4 + (x - l.x * 2).rem_euclid(4)) as u16
        } else { cell };
        let (bank, defs) = self.set(gb, wide, set);
        (gb.rom(bank, defs.wrapping_add(block as u16 * 16 + cell)), set)
    }

    /// Taille de la fiche d'un décor.
    fn card(&self) -> usize { if self.game.second { 15 } else { 12 } }

    /// Palette d'une case, et le quatrième bit pour la seconde moitié de la mémoire vidéo.
    fn tint(&self, gb: Gb, wide: &Wide, tile: u8, set: u8) -> u8 {
        if !self.game.second { return 0 }
        let list = match wide.sets {
            Some((table, now)) if set != now => {
                let at = |i: usize| gb.rom.get(table + set as usize * 15 + 13 + i).copied().unwrap_or(0);
                u16::from_le_bytes([at(0), at(1)])
            }
            _ => gb.ram16(self.game.colors.0),
        };
        gb.rom(self.game.colors.1, list.wrapping_add(tile as u16 / 2)) >> (4 * (tile & 1)) & 15
    }

    /// Banque d'un décor et adresse de ses blocs.
    fn set(&self, gb: Gb, wide: &Wide, set: u8) -> Rom {
        let t = self.game.tileset;
        match wide.sets {
            Some((table, now)) if set != now => {
                let p = table + set as usize * self.card() + if self.game.second { 3 } else { 0 };
                let at = |i: usize| gb.rom.get(p + i).copied().unwrap_or(0);
                (at(0), u16::from_le_bytes([at(1), at(2)]))
            }
            _ if self.game.second => (gb.ram(t + 3), gb.ram16(t + 4)),
            _ => (gb.ram(t), gb.ram16(t + 1)),
        }
    }

    /// Les seize octets d'une case : en mémoire vidéo pour le décor en cours, car l'eau et les fleurs y bougent.
    fn bits(&self, gb: Gb, wide: &Wide, tile: u8, set: u8, tint: u8) -> [u8; 16] {
        if self.game.second {
            let high = tint & 8 != 0;
            if let Some(pack) = wide.packs.get(&set).filter(|_| wide.blind || wide.sets.is_some_and(|s| s.1 != set)) {
                let p = ((tile & 0x7F) as usize + if high { 0x60 } else { 0 }) * 16;
                return std::array::from_fn(|i| pack.get(p + i).copied().unwrap_or(0));
            }
            let p = if high { 0x3000 + (tile as usize & 0x7F) * 16 } else { (0x1000 + tile as i8 as isize * 16) as usize };
            return std::array::from_fn(|i| gb.vram.get(p + i).copied().unwrap_or(0));
        }
        match wide.sets {
            Some((table, now)) if set != now || wide.blind => {
                // Les décors jumeaux ne sont pas tous au même rang : la fiche en mémoire fait foi pour celui du lieu.
                let p = table + match set { 4 => 1, 6 => 2, 7 => 5, 10 | 12 => 9, t => t } as usize * 12;
                let at = |i: usize| gb.rom.get(p + i).copied().unwrap_or(0);
                let (bank, gfx) = (at(0), u16::from_le_bytes([at(3), at(4)]));
                std::array::from_fn(|i| gb.rom(bank, gfx.wrapping_add(tile as u16 * 16 + i as u16)))
            }
            _ => std::array::from_fn(|i| gb.vram.get(0x1000 + (tile as usize & 0x7F) * 16 + i).copied().unwrap_or(0)),
        }
    }

    /// Dessine le décor autour du joueur, sans personne ; rien quand on n'est pas en train de marcher.
    fn paint(&self, gb: Gb, wide: &mut Wide, screen: &Frame, (w, h): (usize, usize), colors: &[[u8; 4]]) -> Option<View> {
        let g = &self.game;
        // Taille nulle : la partie n'est pas commencée, et l'écran blanc ressemblerait à un lieu vide.
        if (screen.width, screen.height) != (160, 144) || gb.ram(g.size) == 0 || gb.ram(g.size + 1) == 0 { return None }
        let map = (self.spot(gb), self.scene(gb));
        if wide.map != Some(map) { self.survey_wide(gb, wide) }
        let (y, x) = (gb.ram(g.at) as i32, gb.ram(g.at + 1) as i32);
        // Les vraies couleurs, quand le jeu les range en mémoire ; sinon elles se devinent en comparant à l'écran.
        let exact = g.second && colors.len() == 32768;
        // Coin de l'écran, en cases de 8 points : le joueur est toujours au même endroit.
        let cells = || (0..18).flat_map(|v| (0..20).map(move |u| (u, v)));
        let fits = |u: i32, v: i32, dx: i32, dy: i32| self.tile(gb, u as u8, v as u8) == self.tile_at(gb, wide, (x + dx - 4) * 2 + u, (y + dy - 4) * 2 + v).0;
        let same = |dx: i32, dy: i32| (cells().filter(|(u, v)| fits(*u, *v, dx, dy)).count(), dx, dy);
        let way = |a: u16| (gb.ram(a) as i8).clamp(-1, 1) as i32;
        let (vx, vy) = if g.second { (0, 0) } else { (way(0xC105), way(0xC103)) };
        // Un texte ou un menu cache une partie du lieu ; un combat le remplace tout entier.
        let mut best = if wide.blind { (360, 0, 0) } else { same(0, 0) };
        for (dx, dy) in if g.second { vec![(0, 1), (0, -1), (1, 0), (-1, 0)] } else { vec![(vx, vy)] } {
            if best.0 < 350 { best = best.max(same(dx, dy)) }
        }
        let (alike, tx, ty) = best;
        if alike < 110 {
            // Une porte : le lieu a déjà changé en mémoire, et l'ancien s'efface encore à l'écran.
            if wide.drawn.is_some_and(|d| d != map) && wide.held < 90 { (wide.held, wide.keep) = (wide.held + 1, true) }
            return None;
        }
        // Les lettres et les cadres ont des numéros élevés ; certains décors aussi, mais ceux-là sont à leur place.
        wide.text = cells().map(|(u, v)| !wide.blind && self.tile(gb, u as u8, v as u8) >= 0x60 && (!g.second || !fits(u, v, tx, ty))).collect();
        let left = if g.second || wide.blind { 0 } else { gb.ram(g.stride) as i32 };
        let done = if (1..8).contains(&left) { (8 - left) * 2 } else { 0 };
        let (px, py) = ((x - 4) * 16 + vx * done, (y - 4) * 16 + vy * done);
        // Un peu de marge : la mémoire peut avoir un temps d'avance sur l'image, d'un pas entier dans la seconde génération.
        let m: i32 = if g.second { 16 } else { 4 };
        let (sw, sh) = (w + 2 * m as usize, h + 2 * m as usize);
        let (mx, my) = ((w as i32 - 160) / 2, (h as i32 - 144) / 2);
        let (ox, oy) = (px - mx - m, py - my - m);
        wide.shades.clear();
        wide.shades.resize(sw * sh, 0);
        let mut ready: HashMap<(u8, u8), (u8, [u8; 16])> = Default::default();
        wide.grid.clear();
        wide.frame = (ox.div_euclid(8), oy.div_euclid(8), (ox + sw as i32 - 1).div_euclid(8) - ox.div_euclid(8) + 1);
        for ty in oy.div_euclid(8)..=(oy + sh as i32 - 1).div_euclid(8) {
            for tx in ox.div_euclid(8)..=(ox + sw as i32 - 1).div_euclid(8) {
                let (tile, set) = self.tile_at(gb, wide, tx, ty);
                wide.grid.push((tile, set));
                let (pal, data) = *ready.entry((tile, set)).or_insert_with(|| {
                    let tint = self.tint(gb, wide, tile, set);
                    (if exact { (tint & 7) * 4 } else { 0 }, self.bits(gb, wide, tile, set, tint))
                });
                for v in 0..8 {
                    let row = ty * 8 + v - oy;
                    if !(0..sh as i32).contains(&row) { continue }
                    for u in 0..8 {
                        let col = tx * 8 + u - ox;
                        if !(0..sw as i32).contains(&col) { continue }
                        let bit = |b: u8| b >> (7 - u) & 1;
                        wide.shades[row as usize * sw + col as usize] = pal | bit(data[v as usize * 2]) | bit(data[v as usize * 2 + 1]) << 1;
                    }
                }
            }
        }
        if wide.blind {
            // Les couleurs du lieu, si on les a déjà vues ; sinon celles de l'écran, du plus clair au plus sombre.
            if wide.ink[..4] == [[0; 4]; 4] {
                let light = |c: &&[u8; 4]| c[0] as u32 + c[1] as u32 + c[2] as u32;
                let (a, b) = (*screen.pixels.iter().max_by_key(light)?, *screen.pixels.iter().min_by_key(light)?);
                wide.ink = std::array::from_fn(|i| std::array::from_fn(|k| ((a[k] as u32 * (3 - i as u32 % 4) + b[k] as u32 * (i as u32 % 4)) / 3) as u8));
            }
            return Some(View { x: px - mx, y: py - my, row: sw, from: m as usize * sw + m as usize });
        }
        if exact {
            let (bank, at) = g.palettes;
            // Ce que l'écran montre vient après la version de base, fondus compris.
            for i in 0..64u16 {
                let at = at + 0x80 + i * 2;
                wide.ink[i as usize] = colors[(u16::from_le_bytes([gb.ram_bank(bank, at), gb.ram_bank(bank, at + 1)]) & 0x7FFF) as usize];
            }
        }
        // Le décalage exact : celui où chaque teinte tombe toujours sur la même couleur.
        let score = |dx: i32, dy: i32, step: usize| {
            let mut seen: [Vec<([u8; 4], u32)>; 4] = Default::default();
            let mut sum = 0;
            for v in (0..144).step_by(5 * step) {
                for u in (0..160).step_by(3) {
                    let s = wide.shades[(v + my + m + dy) as usize * sw + (u + mx + m + dx) as usize] as usize;
                    let c = screen.pixels[v as usize * 160 + u as usize];
                    if exact { sum += (wide.ink[s] == c) as u32; continue }
                    match seen[s].iter_mut().find(|k| k.0 == c) { Some(k) => k.1 += 1, None => seen[s].push((c, 1)) }
                }
            }
            let best = seen.map(|s| s.into_iter().max_by_key(|k| k.1));
            (sum + best.iter().flatten().map(|k| k.1).sum::<u32>(), best)
        };
        let (dx, dy) = if g.second {
            // Au milieu d'un pas, le décalage va jusqu'à une case, dans un sens ou dans l'autre.
            (-16..=16).map(|i| (i, 0)).chain((-16..=16).map(|i| (0, i))).max_by_key(|(a, b)| (score(*a, *b, 3).0, -a.abs() - b.abs()))?
        } else if (vx, vy) == (0, 0) { (0, 0) } else {
            [-4, 4, -3, 3, -2, 2, -1, 1, 0].iter().map(|s| (vx * s, vy * s)).max_by_key(|(a, b)| score(*a, *b, 1).0)?
        };
        let (sum, best) = score(dx, dy, 1);
        // D'un lieu à l'autre, la mémoire change avant l'image : pendant ce court instant, rien ne correspond.
        // Sans texte ni menu, la vue d'avant reste affichée.
        if !wide.text.contains(&true) && sum * 100 < 29 * 54 * 88 && wide.held < 40 {
            (wide.held, wide.keep) = (wide.held + 1, true);
            return None;
        }
        (wide.held, wide.drawn) = (0, Some(map));
        // Un menu fausse le compte des couleurs : on garde alors celles d'avant.
        let clear = alike > 340 || wide.ink[..4] == [[0; 4]; 4];
        best.iter().enumerate().for_each(|(i, b)| if let Some((c, _)) = b && (clear || wide.ink[i][3] == 0) { wide.ink[i] = *c });
        Some(View { x: px - mx + dx, y: py - my + dy, row: sw, from: (m + dy) as usize * sw + (m + dx) as usize })
    }

    /// L'image du jeu agrandie de tous côtés jusqu'à `size`.
    pub(super) fn wide(&self, gb: Gb, wide: &mut Wide, screen: &Frame, size: (usize, usize), colors: &[[u8; 4]]) -> Option<Picture> {
        let (w, h) = (size.0.max(160), size.1.max(144));
        let view = self.paint(gb, wide, screen, (w, h), colors)?;
        #[cfg(feature = "essai")]
        if let Some(p) = std::env::var_os("FEU") {
            static DRESS: std::sync::OnceLock<Option<crate::pokemon3::dress::Dress>> = std::sync::OnceLock::new();
            let d = DRESS.get_or_init(|| crate::pokemon3::dress::Dress::new(std::fs::read(p).ok()?, [137162468, 137162492]));
            if std::env::var_os("FOULE").is_some() && let Some(d) = d {
                let mut rgba = vec![90; w * h * 4];
                for i in 0..d.count() as usize { if let Some((aw, ah, art)) = d.folk(i as u32, 0) { for (k, c) in art.iter().enumerate() {
                    let (x, y) = (i % 20 * 34 + k % aw, i / 20 * 36 + k / aw);
                    if c[3] != 0 && aw <= 32 && ah <= 32 && x < w && y < h { rgba[(y * w + x) * 4..][..4].copy_from_slice(c) }
                } } }
                return Some(Picture { width: w, height: h, rgba });
            }
            if let Some(d) = d { return Some(self.dressed(gb, wide, d, &view, (w, h))) }
            println!("Rouge Feu illisible");
        }
        let (mx, my) = ((w - 160) / 2, (h - 144) / 2);
        let mut rgba = vec![0; w * h * 4];
        for v in 0..h {
            let from = view.from + v * view.row;
            for u in 0..w { rgba[(v * w + u) * 4..][..4].copy_from_slice(&wide.ink[wide.shades[from + u] as usize]) }
        }
        wide.arena.back.clone_from(&rgba);
        // Les autres personnages du lieu, même hors de l'écran du jeu.
        for (sx, sy, first, flip) in self.others(gb) {
            let (left, top) = (sx - view.x, sy - 4 - view.y);
            for v in 0..16i32 {
                for u in 0..16i32 {
                    let (a, b) = (left + u, top + v);
                    if !(0..w as i32).contains(&a) || !(0..h as i32).contains(&b) { continue }
                    let c = look(gb, first, if flip { 15 - u } else { u }, v);
                    if c > 0 { rgba[(b as usize * w + a as usize) * 4..][..4].copy_from_slice(&wide.ink[BODY[c]]) }
                }
            }
        }
        #[cfg(feature = "essai")]
        if std::env::var_os("SANS_CENTRE").is_some() { return Some(Picture { width: w, height: h, rgba }) }
        // Au centre, l'image du jeu telle quelle.
        for v in 0..144usize {
            let at = ((v + my) * w + mx) * 4;
            rgba[at..at + 640].copy_from_slice(screen.pixels[v * 160..][..160].as_flattened());
        }
        Some(Picture { width: w, height: h, rgba })
    }

    /// Les personnages du lieu : leur coin en points, leur dessin en mémoire vidéo, et s'il est retourné.
    fn others(&self, gb: Gb) -> Vec<(i32, i32, usize, bool)> {
        if self.game.second { return vec![] }
        (1..16u16).filter_map(|i| {
            let (pic, y, x, slot) = (gb.ram(0xC100 + i * 16), gb.ram(0xC204 + i * 16) as i32, gb.ram(0xC205 + i * 16) as i32, gb.ram(0xC20E + i * 16) as usize);
            if pic == 0 || x < 4 || y < 4 || slot == 0 || self.hidden(gb, i as u8) { return None }
            let face = gb.ram(0xC109 + i * 16) & 12;
            // Dix personnages de douze cases, puis les objets immobiles, de quatre.
            let (first, flip) = if slot >= 11 { (0x78 + (slot - 11) * 4, false) } else { ((slot - 1) * 12 + [0, 4, 8, 8][face as usize / 4], face == 12) };
            Some(((x - 4) * 16, (y - 4) * 16, first, flip))
        }).collect()
    }

    /// Un personnage que l'histoire a retiré du lieu.
    fn hidden(&self, gb: Gb, who: u8) -> bool {
        let flags = self.game.extra.toggled();
        // Couples personnage et numéro de drapeau, jusqu'à FF.
        (0..16u16).map(|i| flags + 0x28 + i * 2).map(|a| (gb.ram(a), gb.ram(a + 1))).take_while(|p| p.0 != 0xFF)
            .any(|(k, n)| k == who && gb.ram(flags + n as u16 / 8) >> (n % 8) & 1 != 0)
    }
}
