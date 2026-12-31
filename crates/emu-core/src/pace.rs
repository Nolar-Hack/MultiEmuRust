//! La finesse « automatique » : la plus belle image que l'appareil tient sans ralentir.
//!
//! On mesure le temps que prend chaque image. Trop long pendant une seconde et demie : un cran de
//! moins, sans discuter, car la fluidité passe avant la netteté. Large marge pendant plusieurs
//! secondes : un cran de plus. Un cran qui s'est révélé trop lourd n'est retenté que bien plus
//! tard, pour que l'image ne change pas sans arrêt.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;

/// Ce que l'application ajoute au calcul de chaque image (retouches, affichage), en microsecondes.
pub static BESIDE: AtomicU32 = AtomicU32::new(0);

pub struct Pace {
    pub level: u32,
    most: u32,
    /// Part du temps d'une image que prend le calcul, lissée.
    load: f32,
    /// Images écoulées depuis le dernier changement.
    since: u32,
    /// Images à attendre avant de monter.
    patience: u32,
}

const CALM: u32 = 240;
const LOOK: u32 = 75;

impl Pace {
    pub fn new(level: u32, most: u32) -> Self { Self { level, most, load: 0.6, since: 0, patience: CALM } }

    /// Part de l'image d'origine et monte vite : pour une ouverture lourde, comme celle de la PlayStation.
    pub fn rising(most: u32) -> Self { Self { patience: 100, ..Self::new(1, most) } }

    /// Le cran le plus fin qui serve encore à quelque chose.
    pub fn cap(&mut self, most: u32) {
        self.most = most;
        self.level = self.level.min(most);
    }

    /// Une image a pris `spent` sur les `room` disponibles. Vrai si la finesse vient de changer.
    pub fn told(&mut self, spent: Duration, room: Duration) -> bool {
        let spent = spent + Duration::from_micros(BESIDE.load(Relaxed) as u64);
        // Un arrêt isolé (chargement, veille) ne doit pas compter pour cent images.
        let part = (spent.as_secs_f32() / room.as_secs_f32().max(0.001)).min(6.0);
        self.load += (part - self.load) * 0.04;
        // Compté en temps réel : un jeu cinq fois trop lent ne doit pas attendre cinq fois plus longtemps.
        self.since += part.max(1.0) as u32;
        let was = self.level;
        if self.load > 0.88 && self.since > LOOK && self.level > 1 {
            // Juste après une montée : ce cran est trop haut pour ce jeu, on ne le retente pas de sitôt.
            if self.since < 1200 { self.patience = (self.patience * 4).min(60_000) }
            // Très loin du compte : deux crans d'un coup.
            self.level = self.level.saturating_sub(if self.load > 1.8 { 2 } else { 1 }).max(1);
        } else if self.load < 0.5 && self.since > self.patience && self.level < self.most {
            self.level += 1;
        }
        if self.level == was { return false }
        (self.since, self.load) = (0, 0.75);
        true
    }
}

#[test]
fn finds_the_finest_level_that_holds() {
    let room = Duration::from_millis(20);
    let play = |p: &mut Pace, frames: u32, cost: &dyn Fn(u64) -> u64| (0..frames).filter(|_| { let l = p.level as u64; p.told(Duration::from_millis(cost(l)), room) }).count();
    // Chaque cran coûte 8 ms : à trois, on déborde.
    let mut p = Pace::new(2, 4);
    play(&mut p, 3000, &|l| l * 8);
    assert_eq!(p.level, 2);
    let mut p = Pace::new(2, 4);
    play(&mut p, 3000, &|l| l * 2);
    assert_eq!(p.level, 4);
    // Le dessin est trop lourd : on descend.
    let mut p = Pace::new(4, 4);
    play(&mut p, 3000, &|l| 4 + l * 6);
    assert_eq!(p.level, 2);
    // Lent quoi qu'on fasse : au moins, le dessin ne ralentit plus rien.
    let mut p = Pace::new(3, 4);
    play(&mut p, 3000, &|l| 24 + l);
    assert_eq!(p.level, 1);
    // Entre deux crans, elle ne fait pas la navette.
    let mut p = Pace::new(1, 4);
    assert!(play(&mut p, 20_000, &|l| l * 10) < 8);
    // Une ouverture lourde reste simple, puis le jeu monte aussitôt.
    let mut p = Pace::rising(4);
    play(&mut p, 900, &|l| 12 + l * 3);
    assert_eq!(p.level, 1);
    play(&mut p, 600, &|l| l * 2);
    assert_eq!(p.level, 4);
    // Une scène qui s'alourdit pendant l'essai ne la laisse pas coincée en haut.
    let mut p = Pace::new(3, 4);
    play(&mut p, 120, &|l| 1 + l * 7);
    play(&mut p, 1500, &|l| 1 + l * 8);
    assert_eq!(p.level, 2);
    // Même très loin du compte, elle voit que descendre sert.
    let mut p = Pace::new(4, 4);
    play(&mut p, 250, &|l| 2 + l * l * 7);
    assert_eq!(p.level, 1);
    // Une longue pause ne la trouble pas.
    let mut p = Pace::new(2, 2);
    play(&mut p, 500, &|_| 9);
    assert!(!p.told(Duration::from_secs(9), room) && p.level == 2);
}
