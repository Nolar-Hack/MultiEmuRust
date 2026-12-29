//! Relevé de tout ce qu'une cartouche pose sur ses cartes : objets, cachettes,
//! dresseurs, portes. Fait une fois ; seuls les drapeaux « déjà pris » sont relus.

use crate::{Picture, Spot, SpotKind, Thing, Zone};
use std::sync::Arc;

#[derive(Clone)]
pub struct Find {
    pub place: (u8, u8),
    pub x: i16,
    pub y: i16,
    pub kind: SpotKind,
    pub name: String,
    pub note: String,
    /// Drapeau levé une fois l'objet pris ou le dresseur battu, dans la forme propre au jeu.
    pub flag: Option<u32>,
    pub picture: Option<Arc<Picture>>,
}

/// Ce qui se trouve sur la carte affichée ; `at` donne le centre d'une case dans l'image.
pub fn spots(all: &[Find], here: (u8, u8), taken: impl Fn(u32) -> bool, at: impl Fn(i32, i32) -> (f32, f32)) -> Vec<Spot> {
    all.iter().filter(|f| f.place == here && f.kind != SpotKind::Person).map(|f| {
        let (x, y) = at(f.x as i32, f.y as i32);
        Spot { x, y, kind: f.kind, name: f.name.clone(), note: f.note.clone(), done: f.flag.is_some_and(&taken), picture: f.picture.clone() }
    }).collect()
}

/// Les mêmes, rangés par lieu ; `names[i]` nomme `all[i]`. Le lieu du joueur vient en tête.
pub fn zones(all: &[Find], names: &[String], here: &str, taken: impl Fn(u32) -> bool) -> Vec<Zone> {
    let mut out: Vec<Zone> = vec![];
    for (f, name) in all.iter().zip(names) {
        if !matches!(f.kind, SpotKind::Item | SpotKind::Hidden | SpotKind::Chest) || f.flag.is_none() || name.is_empty() {
            continue;
        }
        let t = Thing {
            note: if f.kind == SpotKind::Hidden { "caché".into() } else { f.note.clone() }, picture: f.picture.clone(),
            ..Thing::found(&f.name, f.flag.is_some_and(&taken))
        };
        match out.iter_mut().find(|z| z.name == *name) {
            Some(z) => z.things.push(t),
            None => out.push(Zone { name: name.clone(), here: name == here, things: vec![t] }),
        }
    }
    out.sort_by_key(|z| (!z.here, z.things.iter().all(|t| t.have)));
    out
}

/// Bosquets : réunit les cases voisines et rend, pour les plus grands, celle du milieu.
pub fn groves(cells: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut left: std::collections::HashSet<(i32, i32)> = cells.iter().copied().collect();
    let mut all: Vec<Vec<(i32, i32)>> = vec![];
    for c in cells {
        if !left.remove(c) {
            continue;
        }
        let mut g = vec![*c];
        let mut i = 0;
        while i < g.len() {
            let (x, y) = g[i];
            for dy in -2..=2 {
                for dx in -2..=2 {
                    if left.remove(&(x + dx, y + dy)) {
                        g.push((x + dx, y + dy));
                    }
                }
            }
            i += 1;
        }
        if g.len() >= 4 {
            all.push(g);
        }
    }
    all.sort_by_key(|g| std::cmp::Reverse(g.len()));
    all.iter().take(8).map(|g| {
        let n = g.len() as i32;
        let (mx, my) = (g.iter().map(|c| c.0).sum::<i32>() / n, g.iter().map(|c| c.1).sum::<i32>() / n);
        *g.iter().min_by_key(|c| (c.0 - mx).pow(2) + (c.1 - my).pow(2)).unwrap_or(&g[0])
    }).collect()
}

#[test]
fn groves_join_near_cells_only() {
    let mut c: Vec<(i32, i32)> = (0..3).flat_map(|x| (0..3).map(move |y| (x, y))).collect();
    c.extend((20..22).flat_map(|x| (0..2).map(move |y| (x, y))));
    c.push((50, 50));
    assert_eq!(groves(&c), [(1, 1), (20, 0)]);
}
