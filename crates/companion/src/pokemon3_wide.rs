//! Vue élargie des Pokémon de la Game Boy Advance : l'image du jeu au centre, et la suite de la carte autour.

use super::*;

/// Un lieu posé autour de celui du joueur : son coin et sa taille en cases de 16 points, ses blocs et ses deux décors.
struct Land { head: u32, x: i32, y: i32, w: i32, h: i32, map: u32, sets: [u32; 2] }

#[derive(Default)]
pub struct Wide {
    head: [u32; 2],
    lands: Vec<Land>,
    /// Couleurs affichées, fondus compris : leur place en mémoire.
    pals: Option<u32>,
    /// Blocs dessinés des lieux voisins, par décor.
    kept: HashMap<([u32; 2], u16), Vec<[u8; 4]>>,
    scene: Vec<[u8; 4]>,
    /// Dernier décor montré, adouci, pour entourer les combats et les menus.
    back: Vec<u8>,
    size: (usize, usize),
    shift: (i32, i32),
    held: u32,
}

const W: i32 = 240;
const H: i32 = 160;
/// Marge autour de la vue : la mémoire a parfois un pas d'avance sur l'image.
const M: i32 = 16;

impl Pokemon {
    /// Le lieu du joueur, ses voisins, et les leurs.
    fn around(&self, m: Mem, wide: &mut Wide) {
        let here = self.game.map;
        let land = |head: u32, x: i32, y: i32| {
            let l = m.w(head);
            Land { head: l, x, y, w: m.w(l) as i32, h: m.w(l + 4) as i32, map: m.w(l + 12), sets: [m.w(l + 0x10), m.w(l + 0x14)] }
        };
        wide.lands = vec![land(here, 0, 0)];
        let Some(groups) = self.groups.filter(|g| *g != 0) else { return };
        let mut heads = vec![here];
        let mut i = 0;
        while i < wide.lands.len() && wide.lands.len() < 12 {
            let (x, y, w, h) = { let l = &wide.lands[i]; (l.x, l.y, l.w, l.h) };
            let links = m.w(heads[i] + 12);
            let (n, list) = if links >> 24 == 8 { (m.w(links).min(8), m.w(links + 4)) } else { (0, 0) };
            for k in 0..n {
                let c = list + k * 12;
                let next = m.w(m.w(groups + m.b(c + 8) as u32 * 4) + m.b(c + 9) as u32 * 4);
                let mut l = land(next, 0, 0);
                if next >> 24 != 8 || !(1..=256).contains(&l.w) || !(1..=256).contains(&l.h) || wide.lands.iter().any(|o| o.head == l.head) { continue }
                let by = m.w(c + 4) as i32;
                // Bas, haut, gauche, droite ; les autres sens mènent sous l'eau.
                (l.x, l.y) = match m.b(c) { 1 => (x + by, y + h), 2 => (x + by, y - l.h), 3 => (x - l.w, y + by), 4 => (x + w, y + by), _ => continue };
                wide.lands.push(l);
                heads.push(next);
            }
            i += 1;
        }
    }

    /// Dessine un bloc de 16 points : la couche du bas remplit, celle du haut se superpose.
    fn block(&mut self, m: Mem, sets: [u32; 2], block: u16, pals: &[[u8; 4]], vram: Option<&[u8]>) -> Vec<[u8; 4]> {
        let split = if self.game.hoenn { 512 } else { 640 };
        let mut out = vec![pals[0]; 256];
        let set = (block as u32 >= split) as usize;
        let def = m.w(sets[set] + 12) + (block as u32 - set as u32 * split) * 16;
        for cell in 0..8u32 {
            let t = m.h(def + cell * 2) as u32;
            let id = t & 0x3FF;
            let set = (id >= split) as usize;
            let data: [u8; 32] = match vram {
                // Celles du lieu en cours sont déjà en mémoire vidéo, animations comprises.
                Some(v) => v.get(id as usize * 32..).and_then(|d| d.get(..32)).map_or([0; 32], |d| d.try_into().unwrap()),
                None => {
                    let a = m.w(sets[set] + 4);
                    let packed = m.b(sets[set]) != 0;
                    let all = self.tiles.entry(a).or_insert_with(|| if packed { m.unpack(a) } else { m.from(a).get(..0x5000).map(<[u8]>::to_vec) }.map(Arc::new));
                    all.as_ref().and_then(|d| d.get((id - set as u32 * split) as usize * 32..)).and_then(|d| d.get(..32)).map_or([0; 32], |d| d.try_into().unwrap())
                }
            };
            let (ox, oy) = ((cell & 1) as usize * 8, (cell >> 1 & 1) as usize * 8);
            for y in 0..8 {
                let row = if t & 0x800 != 0 { 7 - y } else { y };
                for x in 0..8 {
                    let col = if t & 0x400 != 0 { 7 - x } else { x };
                    let c = (data[row * 4 + col / 2] >> (col % 2 * 4) & 15) as usize;
                    if c != 0 { out[(oy + y) * 16 + ox + x] = pals[(t >> 12) as usize * 16 + c] }
                }
            }
        }
        out
    }

    /// Le décor autour du joueur, sans personne ; rien quand on n'est pas en train de marcher.
    fn paint(&mut self, core: &dyn Core, wide: &mut Wide, screen: &Frame, (w, h): (i32, i32)) -> Option<()> {
        let m = Mem::new(core);
        let (gw, gh, map) = (m.w(self.game.grid) as i32, m.w(self.game.grid + 4) as i32, m.w(self.game.grid + 8));
        let layout = m.w(self.game.map);
        if (screen.width as i32, screen.height as i32) != (W, H) || layout >> 24 != 8 || m.w(layout) as i32 + 15 != gw || m.w(layout + 4) as i32 + 14 != gh { return None }
        let head = [layout, self.groups.unwrap_or(0)];
        if wide.head != head {
            wide.head = head;
            self.around(m, wide);
        }
        let colors = core.colors();
        let color = |c: u16| colors.get((c & 0x7FFF) as usize).copied().unwrap_or(rgb15(c & 0x7FFF));
        let first = if self.game.hoenn { 6 } else { 7 };
        let stock = |sets: [u32; 2]| -> Vec<[u8; 4]> { (0..256u32).map(|i| color(m.h(m.w(sets[(i / 16 >= first) as usize] + 8) + i * 2))).collect() };
        let sets = wide.lands[0].sets;
        // Les couleurs du lieu sont en mémoire deux fois : telles quelles, puis telles qu'affichées.
        if wide.pals.is_none() {
            let base = m.from(m.w(sets[0] + 8)).get(2..0xA0)?;
            wide.pals = m.ewram.chunks_exact(4).position(|c| c[2..] == base[..2]).and_then(|_| (0..m.ewram.len() - 0x800).step_by(4).find(|i| m.ewram[i + 2..].starts_with(base))).map(|i| 0x0200_0000 + i as u32 + 0x400);
        }
        let now: Vec<[u8; 4]> = match wide.pals { Some(at) => (0..256u32).map(|i| color(m.h(at + i * 2))).collect(), None => stock(sets) };
        let pos = self.saves(m)[0];
        let (px, py) = (m.h(pos) as i16 as i32, m.h(pos + 2) as i16 as i32);
        // Coin de la vue, en points du lieu : le joueur est au milieu de l'écran, huit points plus bas que sa case.
        let (mx, my) = ((w - W) / 2, (h - H) / 2);
        let (ox, oy) = ((px - 7) * 16 - mx - M, (py - 5) * 16 + 8 - my - M);
        let (sw, sh) = (w + 2 * M, h + 2 * M);
        wide.scene.clear();
        wide.scene.resize((sw * sh) as usize, [0, 0, 0, 255]);
        let edge = m.w(layout + 8);
        let (bw, bh) = if self.game.hoenn { (2, 2) } else { (m.b(layout + 0x18).clamp(1, 7) as i32, m.b(layout + 0x19).clamp(1, 7) as i32) };
        let vram = core.memory(Region::Vram);
        #[cfg(feature = "essai")]
        if std::env::var_os("CASES").is_some() {
            println!("blocs {:?}", sets);
            for y in 0..wide.lands[0].h { println!("{y:3} {}", (0..wide.lands[0].w).map(|x| { let b = m.h(map + (((y + 7) * gw + x + 7) * 2) as u32); format!("{}{:03x}", if b & 0xC00 != 0 { '#' } else { '.' }, b & 0x3FF) }).collect::<Vec<_>>().join(" ")) }
        }
        #[cfg(feature = "essai")]
        if std::env::var_os("PLANCHE").is_some() {
            // Tous les blocs du lieu, trente-deux par rangée : de quoi choisir les bons.
            let pals = stock(sets);
            for id in 0..1024usize {
                let b = self.block(m, sets, id as u16, &pals, None);
                for v in 0..16 { let at = (id / 32 * 16 + v) * sw as usize + id % 32 * 16; if at + 16 <= wide.scene.len() { wide.scene[at..at + 16].copy_from_slice(&b[v * 16..v * 16 + 16]) } }
            }
            wide.shift = (-M, -M);
            return Some(());
        }
        let mut ready: HashMap<u16, Vec<[u8; 4]>> = HashMap::new();
        for by in oy.div_euclid(16)..=(oy + sh - 1).div_euclid(16) {
            for bx in ox.div_euclid(16)..=(ox + sw - 1).div_euclid(16) {
                let l = &wide.lands[0];
                let inside = (0..l.w).contains(&bx) && (0..l.h).contains(&by);
                let other = wide.lands[1..].iter().find(|l| !inside && (l.x..l.x + l.w).contains(&bx) && (l.y..l.y + l.h).contains(&by));
                let tile: &Vec<[u8; 4]> = if let Some(l) = other {
                    let id = m.h(l.map + (((by - l.y) * l.w + bx - l.x) * 2) as u32) & 0x3FF;
                    let key = (l.sets, id);
                    if !wide.kept.contains_key(&key) {
                        let t = self.block(m, key.0, id, &stock(key.0), None);
                        wide.kept.insert(key, t);
                    }
                    &wide.kept[&key]
                } else {
                    let mut id = if inside { m.h(map + (((by + 7) * gw + bx + 7) * 2) as u32) & 0x3FF } else { 0x3FF };
                    if id == 0x3FF { id = m.h(edge + ((by.rem_euclid(bh) * bw + bx.rem_euclid(bw)) * 2) as u32) & 0x3FF }
                    ready.entry(id).or_insert_with(|| self.block(m, sets, id, &now, Some(vram)))
                };
                for v in 0..16 {
                    let y = by * 16 + v - oy;
                    if !(0..sh).contains(&y) { continue }
                    let x = bx * 16 - ox;
                    let (a, b) = (x.max(0), (x + 16).min(sw));
                    if a < b { wide.scene[(y * sw + a) as usize..(y * sw + b) as usize].copy_from_slice(&tile[(v * 16 + a - x) as usize..(v * 16 + b - x) as usize]) }
                }
            }
        }
        // Le décalage exact, au milieu d'un pas : celui où le décor retombe sur l'image du jeu.
        let score = |dx: i32, dy: i32, step: usize| (0..H).step_by(5 * step).flat_map(|v| (0..W).step_by(4).map(move |u| (u, v)))
            .filter(|(u, v)| wide.scene[((v + my + M + dy) * sw + u + mx + M + dx) as usize] == screen.pixels[(v * W + u) as usize]).count() as i32;
        let (dx, dy) = (-16..=16).map(|i| (i, 0)).chain((-16..=16).map(|i| (0, i))).max_by_key(|(a, b)| (score(*a, *b, 3), -a.abs() - b.abs()))?;
        #[cfg(feature = "essai")]
        if std::env::var_os("SCORE").is_some() { println!("décalage {dx},{dy} : {} sur {}", score(dx, dy, 1), 32 * 60) }
        // Moins d'un tiers de points justes : un combat, un menu, ou un lieu qui change.
        if score(dx, dy, 1) < 32 * 60 / 3 { return None }
        wide.shift = (dx, dy);
        Some(())
    }

    pub(super) fn wide(&mut self, core: &dyn Core, wide: &mut Wide, screen: &Frame, size: (usize, usize)) -> Option<Picture> {
        let (w, h) = (size.0.max(W as usize), size.1.max(H as usize));
        let (mx, my) = ((w - W as usize) / 2, (h - H as usize) / 2);
        let mut rgba = Vec::with_capacity(w * h * 4);
        let fight = self.status.battle.is_some();
        if !fight && self.paint(core, wide, screen, (w as i32, h as i32)).is_some() {
            let sw = w + 2 * M as usize;
            let from = (M + wide.shift.1) as usize * sw + (M + wide.shift.0) as usize;
            (0..h).for_each(|v| rgba.extend_from_slice(wide.scene[from + v * sw..][..w].as_flattened()));
            wide.back.clone_from(&rgba);
            (wide.size, wide.held) = ((w, h), 0);
            #[cfg(feature = "essai")]
            if std::env::var_os("SANS_CENTRE").is_some() { return Some(Picture { width: w, height: h, rgba }) }
        } else {
            // Combat, menu, ou porte qui s'efface : le lieu reste autour, assombri peu à peu.
            if wide.size != (w, h) { return None }
            wide.held = (wide.held + 1).min(20);
            let part = 256 - 8 * wide.held;
            rgba.extend(wide.back.iter().enumerate().map(|(i, c)| if i % 4 == 3 { 255 } else { (*c as u32 * part >> 8) as u8 }));
        }
        for v in 0..H as usize {
            let at = ((v + my) * w + mx) * 4;
            rgba[at..at + 960].copy_from_slice(screen.pixels[v * 240..][..240].as_flattened());
        }
        Some(Picture { width: w, height: h, rgba })
    }
}
