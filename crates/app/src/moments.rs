//! Points de retour gardés tout seuls, dans n'importe quel jeu : à chaque
//! nouveau lieu, de temps en temps, et juste avant de perdre une vie.

use crate::config::write_atomic;
use crate::game::{pack, unpack};
use companion::{Icon, Picture, Status};
use emu_core::Frame;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Ce que le joueur veut garder. Au-delà de `keep`, les plus anciens s'en vont, les réguliers d'abord.
pub struct Rules { pub place: bool, pub life: bool, pub every: u32, pub keep: usize }

const REGULAR: &str = "En jeu";
const MAGIC: &[u8] = b"MOMENT1\n";

pub struct Moment {
    /// Millisecondes depuis 1970 : aussi le nom du fichier.
    pub id: u64,
    pub label: String,
    pub picture: Arc<Picture>,
}
impl Moment {
    pub fn age(&self) -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH + Duration::from_millis(self.id)).map_or(0, |d| d.as_secs())
    }
}

type Shot = (Vec<u8>, Picture);

pub struct Moments {
    dir: PathBuf,
    /// Du plus ancien au plus récent.
    pub list: Vec<Moment>,
    /// Le joueur a touché à la manette depuis le dernier moment.
    pub played: bool,
    pub rules: Rules,
    /// Les secondes qui viennent de passer : image du jeu, état.
    past: VecDeque<(u32, Shot)>,
    /// Lieu actuel, et depuis quand.
    place: Option<(u64, u32)>,
    kept: Option<u64>,
    lives: Option<u32>,
    last: u32,
    lost: Option<u32>,
}

/// Ce qu'il faut garder maintenant.
enum Take { Now(String), Before(String) }

impl Moments {
    pub fn load(dir: PathBuf) -> Self {
        let mut list: Vec<Moment> = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|f| {
            let id = f.path().file_stem()?.to_str()?.parse().ok()?;
            let (label, picture, _) = read(&std::fs::read(f.path()).ok()?, false)?;
            Some(Moment { id, label, picture: Arc::new(picture) })
        }).collect();
        list.sort_by_key(|m| m.id);
        Self { dir, list, played: false, rules: Rules { place: true, life: true, every: 2, keep: 18 }, past: VecDeque::new(), place: None, kept: None, lives: None, last: 0, lost: None }
    }

    fn path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.moment"))
    }

    pub fn state(&self, id: u64) -> Result<Vec<u8>, String> {
        let d = std::fs::read(self.path(id)).map_err(|_| "Ce moment n'est plus là.".to_string())?;
        read(&d, true).map(|m| m.2).ok_or("Ce moment est illisible.".into())
    }

    /// La partie vient de faire un saut : ne pas le prendre pour une vie perdue.
    pub fn jumped(&mut self) {
        self.past.clear();
        (self.place, self.lives) = (None, None);
    }

    /// À appeler à chaque image montrée. `second` : images par seconde.
    pub fn watch(&mut self, tick: u32, second: u32, status: &Status, frame: &Frame, state: &mut dyn FnMut() -> Vec<u8>) {
        let shot = |f: &Frame| Picture { width: f.width, height: f.height, rgba: bytemuck::cast_slice(&f.pixels).to_vec() };
        if self.past.back().is_none_or(|p| tick.wrapping_sub(p.0) >= second * if p.1.0.len() >= crate::past::HUGE { 15 } else { 2 }) {
            self.past.push_back((tick, (state(), shot(frame))));
            if self.past.len() > if self.past[0].1.0.len() >= crate::past::HUGE { 1 } else { 3 } {
                self.past.pop_front();
            }
        }
        let Some(take) = self.choose(tick, second, status) else { return };
        // Un écran uni ne dirait rien : on attend le suivant.
        let dull = |p: &[[u8; 4]]| {
            let mut n = std::collections::HashMap::new();
            // Quelques milliers de points suffisent. Un niveau très sombre garde plus de 3 % d'autre chose.
            let step = p.len() / 4000 + 1;
            p.iter().step_by(step).for_each(|c| *n.entry(*c).or_insert(0usize) += 1);
            n.values().max().is_none_or(|m| m * 100 >= p.len().div_ceil(step) * 97)
        };
        let (label, (d, picture)) = match take {
            Take::Now(_) if frame.pixels.is_empty() || dull(&frame.pixels) => return,
            Take::Now(l) => (l, (state(), shot(frame))),
            Take::Before(l) => match self.past.pop_front() { Some(p) => (l, p.1), None => return },
        };
        (self.last, self.played) = (tick, false);
        self.add(label, d, picture);
    }

    fn choose(&mut self, tick: u32, second: u32, status: &Status) -> Option<Take> {
        let lives = status.facts.iter().find(|f| f.icon == Icon::Life).and_then(|f| f.value.parse::<u32>().ok());
        let before = self.lives;
        self.lives = lives.or(before);
        if self.rules.life && let (Some(a), Some(b)) = (before, lives) && b + 1 == a && self.lost.is_none_or(|t| tick.wrapping_sub(t) > second * 8) {
            self.lost = Some(tick);
            return Some(Take::Before("Avant de perdre une vie".into()));
        }
        let since = tick.wrapping_sub(self.last);
        if let Some(m) = status.map.as_ref().filter(|_| self.rules.place) {
            match self.place {
                Some((p, at)) if p == m.place => {
                    // Rester un peu : un lieu traversé en un éclair est un menu.
                    if self.kept != Some(p) && self.played && tick.wrapping_sub(at) >= second * 2 && since >= second * 15 {
                        self.kept = Some(p);
                        return Some(Take::Now(if m.title.is_empty() { "Nouveau lieu".into() } else { m.title.clone() }));
                    }
                }
                _ => self.place = Some((m.place, tick)),
            }
        }
        (self.played && since >= second * 60 * self.rules.every).then(|| Take::Now(REGULAR.into()))
    }

    pub fn keep(&mut self, label: &str, state: Vec<u8>, picture: Picture) {
        self.add(label.into(), state, picture);
    }

    fn add(&mut self, label: String, state: Vec<u8>, picture: Picture) {
        let id = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64).max(self.list.last().map_or(0, |m| m.id + 1));
        let (path, picture) = (self.path(id), Arc::new(picture));
        self.list.push(Moment { id, label: label.clone(), picture: picture.clone() });
        let mut gone = vec![];
        while self.list.len() > self.rules.keep.max(6) {
            // Le tout dernier reste, même s'il est régulier.
            let i = self.list[..self.rules.keep.max(6) - 4].iter().position(|m| m.label == REGULAR).unwrap_or(0);
            let id = self.list.remove(i).id;
            gone.push(self.path(id));
        }
        // À part, pour ne pas ralentir le jeu.
        std::thread::spawn(move || {
            if let Err(e) = write_atomic(&path, &write(&label, &picture, &state)) {
                crate::log(&format!("moment : {e}"));
            }
            for g in gone {
                let _ = std::fs::remove_file(g);
            }
        });
    }
}

fn write(label: &str, p: &Picture, state: &[u8]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let small = pack(&p.rgba);
    for n in [label.len(), p.width, p.height, small.len()] {
        out.extend((n as u32).to_le_bytes());
    }
    out.extend(label.bytes());
    out.extend(small);
    out.extend(pack(state));
    out
}

/// L'image seule d'un fichier de moment.
pub fn picture(d: &[u8]) -> Option<Picture> {
    read(d, false).map(|m| m.1)
}

fn read(d: &[u8], whole: bool) -> Option<(String, Picture, Vec<u8>)> {
    let d = d.strip_prefix(MAGIC)?;
    let n = |i: usize| Some(u32::from_le_bytes(d.get(i * 4..i * 4 + 4)?.try_into().ok()?) as usize);
    let (l, width, height, small) = (n(0)?, n(1)?, n(2)?, n(3)?);
    let (label, d) = d.get(16..)?.split_at_checked(l)?;
    let (small, state) = d.split_at_checked(small)?;
    let rgba = unpack(small)?;
    if rgba.len() != width.checked_mul(height)?.checked_mul(4)? {
        return None;
    }
    Some((String::from_utf8(label.to_vec()).ok()?, Picture { width, height, rgba }, if whole { unpack(state)? } else { vec![] }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion::{Fact, Map};

    #[test]
    fn keeps_places_and_the_instant_before_a_lost_life() {
        let dir = std::env::temp_dir().join(format!("multiemurust-moments-{}", std::process::id()));
        let mut m = Moments::load(dir.clone());
        let frame = Frame { width: 2, height: 1, pixels: vec![[1; 4], [2; 4]], ..Default::default() };
        let run = |m: &mut Moments, from: u32, to: u32, place: u64, lives: u32, touch: bool| {
            let mut s = Status { map: Some(Map { place, title: format!("Lieu {place}"), ..Default::default() }), ..Default::default() };
            s.facts.push(Fact { icon: Icon::Life, label: "Vies", value: lives.to_string() });
            for t in from..to {
                m.played |= touch;
                m.watch(t, 60, &s, &frame, &mut || t.to_le_bytes().to_vec());
            }
        };
        // Une démonstration sans joueur ne laisse rien.
        run(&mut m, 0, 12_000, 1, 3, false);
        assert!(m.list.is_empty());
        run(&mut m, 12_000, 12_600, 1, 3, true);
        run(&mut m, 12_600, 13_800, 2, 3, true);
        run(&mut m, 13_800, 13_900, 2, 2, true);
        let names: Vec<_> = m.list.iter().map(|m| m.label.clone()).collect();
        assert_eq!(names, ["Lieu 1", "Lieu 2", "Avant de perdre une vie"]);
        let last = m.list[2].id;
        for _ in 0..200 {
            if m.path(last).exists() { break }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Quelques secondes avant la vie perdue, à l'image 13 800.
        let at = u32::from_le_bytes(m.state(last).unwrap().try_into().unwrap());
        assert!((13_400..13_720).contains(&at), "{at}");
        // Tout se retrouve à la réouverture ; le nombre reste borné.
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(Moments::load(dir.clone()).list.len(), 3);
        run(&mut m, 13_900, 13_900 + 7200 * 30, 2, 2, true);
        assert_eq!(m.list.len(), 18);
        assert!(m.list.iter().any(|m| m.label == "Lieu 1"));
        std::thread::sleep(Duration::from_millis(300));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
