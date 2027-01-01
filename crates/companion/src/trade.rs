//! Échanges entre deux sauvegardes de Pokémon de la même génération, sans second appareil.
//!
//! Tout se passe dans les sauvegardes que le jeu a écrites lui-même : le Pokémon change d'équipe avec tout
//! ce qu'il est, évolue s'il évolue par échange, entre au Pokédex, et la somme de contrôle est refaite.
//! Les tables (forces, évolutions, noms) sont lues dans chaque cartouche.

use crate::{Picture, Type, pokemon, pokemon3};
use emu_core::{Core, Frame, Input, Region, Settings, SystemInfo};
use std::sync::Arc;

/// Une cartouche posée là, sans la faire tourner : assez pour lire ses tables.
pub struct Cart(pub Vec<u8>, pub &'static SystemInfo);
impl Core for Cart {
    fn info(&self) -> &'static SystemInfo { self.1 }
    fn run_frame(&mut self, _: &Input, _: &mut Frame) {}
    fn reset(&mut self) {}
    fn configure(&mut self, _: &Settings) {}
    fn save_state(&mut self) -> Vec<u8> { vec![] }
    fn load_state(&mut self, _: &[u8]) -> Result<(), String> { Ok(()) }
    fn memory(&self, r: Region) -> &[u8] { if r == Region::Rom { &self.0 } else { &[] } }
}

/// Un membre de l'équipe.
pub struct Mon {
    pub name: String,
    pub species: String,
    pub level: u8,
    pub types: Vec<Type>,
    pub picture: Option<Arc<Picture>>,
    /// Pourquoi il ne peut pas partir.
    pub stuck: Option<&'static str>,
}
pub struct Team { pub owner: String, pub mons: Vec<Mon> }

pub(crate) const NO_SAVE: &str = "Pas encore de sauvegarde faite dans le jeu, avec son menu Sauver.";
pub(crate) const EGG: &str = "Un œuf ne s'échange pas ici.";
pub(crate) const MAIL: &str = "Il porte une lettre : retirez-la d'abord dans le jeu.";
pub(crate) const STRANGER: &str = "L'autre jeu ne connaît pas ce Pokémon, ou l'a modifié.";
pub(crate) const NATIONAL: &str = "L'autre jeu refuse ce Pokémon tant qu'il n'a pas le Pokédex national.";

enum Side<'a> { Old(pokemon::trade::Side<'a>), New(pokemon3::trade::Side<'a>) }
fn side(core: &dyn Core) -> Option<Side<'_>> {
    pokemon::trade::Side::new(core).map(Side::Old).or_else(|| pokemon3::trade::Side::new(core).map(Side::New))
}

/// Génération du jeu : seuls deux jeux de la même s'échangent. `None` : ce n'est pas un jeu Pokémon connu.
pub fn generation(core: &dyn Core) -> Option<u8> {
    Some(match side(core)? { Side::Old(s) => s.generation(), Side::New(_) => 3 })
}
pub fn team(core: &dyn Core, save: &[u8]) -> Result<Team, &'static str> {
    match side(core).ok_or(STRANGER)? { Side::Old(mut s) => s.team(save), Side::New(mut s) => s.team(save) }
}

/// Le jeu, sa sauvegarde, et le rang du Pokémon qui part.
pub type Offer<'a> = (&'a dyn Core, &'a [u8], usize);
/// Les deux sauvegardes après l'échange, et ce que devient chaque Pokémon arrivé s'il a évolué.
pub struct Done { pub saves: [Vec<u8>; 2], pub evolved: [Option<String>; 2] }

/// Rien n'est écrit : à l'appelant de garder une copie, puis de remplacer les deux fichiers.
pub fn swap(a: Offer, b: Offer) -> Result<Done, &'static str> {
    let (mut one, mut two) = (side(a.0).ok_or(STRANGER)?, side(b.0).ok_or(STRANGER)?);
    let mut saves = [a.1.to_vec(), b.1.to_vec()];
    let evolved = match (&mut one, &mut two) {
        (Side::Old(x), Side::Old(y)) if x.generation() == y.generation() => {
            let (p, q) = (x.take(a.1, a.2)?, y.take(b.1, b.2)?);
            (y.accepts(x, &p)?, x.accepts(y, &q)?);
            [x.give(&mut saves[0], a.2, &q)?, y.give(&mut saves[1], b.2, &p)?]
        }
        (Side::New(x), Side::New(y)) => {
            let (p, q) = (x.take(a.1, a.2)?, y.take(b.1, b.2)?);
            (y.accepts(x, b.1, &p)?, x.accepts(y, a.1, &q)?);
            [x.give(&mut saves[0], a.2, &q)?, y.give(&mut saves[1], b.2, &p)?]
        }
        _ => return Err("Ces deux jeux ne sont pas de la même génération."),
    };
    // Ce qui vient d'être écrit doit se relire.
    (team(a.0, &saves[0])?, team(b.0, &saves[1])?);
    Ok(Done { saves, evolved })
}

#[cfg(test)]
mod tests {
    use super::*;
    const fn info(id: &'static str) -> SystemInfo { SystemInfo { id, name: "", extensions: &[], fps: 60.0, audio_rate: 0.0, buttons: &[], settings: &[], firmware: &[] } }
    static GB: SystemInfo = info("gb");
    static GBA: SystemInfo = info("gba");
    fn say(core: &dyn Core, save: &[u8]) -> String {
        team(core, save).map_or_else(|e| e.into(), |t| format!("{} : {}", t.owner, t.mons.iter().map(|m| format!("{} ({}) N{} {:?}{}", m.name, m.species, m.level, m.types.iter().map(|t| t.name).collect::<Vec<_>>(), m.stuck.unwrap_or(""))).collect::<Vec<_>>().join(", ")))
    }

    /// ECHANGES=dossier : fr, em, ru (.gba), cr, go (.gbc), bl, ye (.gb), et les parties .sav de fr, em, ru et cr.
    /// Les sauvegardes échangées y sont écrites pour être ouvertes dans les jeux.
    #[test]
    #[ignore = "demande de vraies cartouches"]
    fn trades_between_real_games() {
        let dir = std::env::var("ECHANGES").unwrap();
        let read = |n: &str| std::fs::read(format!("{dir}/{n}")).unwrap();
        let [fr, em, ru] = ["fr", "em", "ru"].map(|n| (Cart(read(&format!("{n}.gba")), &GBA), read(&format!("{n}.sav"))));
        for (n, (c, s)) in [("fr", &fr), ("em", &em), ("ru", &ru)] {
            let Some(Side::New(x)) = side(c) else { panic!() };
            let (game, ours) = x.proof(s, 0);
            println!("{n} {} {game:?}", say(c, s));
            assert_eq!(game, ours);
        }
        let d = swap((&em.0, &em.1, 0), (&ru.0, &ru.1, 0)).unwrap();
        println!("em<->ru {} | {} | {:?}", say(&em.0, &d.saves[0]), say(&ru.0, &d.saves[1]), d.evolved);
        // Rouge Feu n'a pas le Pokédex national : Poussifeu n'y entre pas.
        assert_eq!(swap((&fr.0, &fr.1, 0), (&em.0, &em.1, 0)).err(), Some(NATIONAL));
        // Kadabra (64), et Onix (95) avec une Peau Métal (199).
        let (mut a, mut b) = (em.1.clone(), ru.1.clone());
        let (Some(Side::New(x)), Some(Side::New(y))) = (side(&em.0), side(&ru.0)) else { panic!() };
        x.turn(&mut a, 0, 64, 0);
        y.turn(&mut b, 0, 95, 199);
        let d = swap((&em.0, &a, 0), (&ru.0, &b, 0)).unwrap();
        println!("em<->ru {} | {} | {:?}", say(&em.0, &d.saves[0]), say(&ru.0, &d.saves[1]), d.evolved);
        assert_eq!(d.evolved, [Some("STEELIX".into()), Some("ALAKAZAM".into())]);
        for (s, save) in [(&x, &d.saves[0]), (&y, &d.saves[1])] { let (l, r) = s.proof(save, 0); assert_eq!(l, r) }
        for (n, s) in ["em", "ru"].iter().zip(&d.saves) { std::fs::write(format!("{dir}/{n}-apres.sav"), s).unwrap() }
        // Aller et retour : la même équipe, à l'amitié et au Pokédex près.
        let d = swap((&em.0, &em.1, 0), (&ru.0, &ru.1, 0)).unwrap();
        let back = swap((&em.0, &d.saves[0], 0), (&ru.0, &d.saves[1], 0)).unwrap();
        assert_eq!(say(&em.0, &back.saves[0]), say(&em.0, &em.1));

        let [cr, go, bl, ye] = ["cr.gbc", "go.gbc", "bl.gb", "ye.gb"].map(|n| Cart(read(n), &GB));
        let crystal = read("cr.sav");
        let Some(Side::Old(c)) = side(&cr) else { panic!() };
        let (game, ours) = c.proof(&crystal, 0);
        println!("cr {} {game:?}", say(&cr, &crystal));
        assert_eq!(game, ours);
        // Une partie Or faite de la partie Cristal, rangée autrement.
        let Some(Side::Old(g)) = side(&go) else { panic!() };
        let mut gold = vec![0; 0x8000];
        gold[0x200B..0x2016].copy_from_slice(&crystal[0x200B..0x2016]);
        gold[0x288A..0x288A + 428].copy_from_slice(&crystal[0x2865..0x2865 + 428]);
        g.turn(&mut gold, 0, 93, 0);
        let mut other = crystal.clone();
        c.turn(&mut other, 0, 61, 82);
        let d = swap((&cr, &other, 0), (&go, &gold, 0)).unwrap();
        println!("cr<->or {} | {} | {:?}", say(&cr, &d.saves[0]), say(&go, &d.saves[1]), d.evolved);
        assert_eq!(d.evolved[0], Some("GENGAR".into()));
        let (l, r) = c.proof(&d.saves[0], 0);
        assert_eq!(l, r);
        std::fs::write(format!("{dir}/cr-apres.sav"), &d.saves[0]).unwrap();

        // Première génération : Machoc niveau 28 dans Bleu contre Spectrum dans Jaune.
        let (Some(Side::Old(b)), Some(Side::Old(y))) = (side(&bl), side(&ye)) else { panic!() };
        let mut blue = read("bl.sav");
        let make = |side: &pokemon::trade::Side, save: &mut [u8], id: u8| {
            save[0x2F2C] = 1;
            save[0x2F2E] = 0xFF;
            let s = &mut save[0x2F34..0x2F34 + 44];
            s.fill(0);
            (s[8], s[29], s[27], s[28], s[33], s[3]) = (0x21, 35, 0x9A, 0x7B, 28, 28);
            s[14..17].copy_from_slice(&[0, 0x55, 0xC0]);
            save[0x303C..0x3047].copy_from_slice(&[0x80, 0x80, 0x80, 0x50, 0x50, 0x50, 0x50, 0x50, 0x50, 0x50, 0x50]);
            side.turn(save, 0, id, 0);
        };
        make(&b, &mut blue, 0x29);
        let mut yellow = blue.clone();
        make(&y, &mut yellow, 0x93);
        let d = swap((&bl, &blue, 0), (&ye, &yellow, 0)).unwrap();
        println!("bl<->ja {} | {} | {:?}", say(&bl, &d.saves[0]), say(&ye, &d.saves[1]), d.evolved);
        assert_eq!(d.evolved, [Some("GENGAR".into()), Some("MACHAMP".into())]);
        std::fs::write(format!("{dir}/bl-apres.sav"), &d.saves[0]).unwrap();
        assert!(swap((&bl, &blue, 0), (&cr, &crystal, 0)).is_err());
        // Une sauvegarde abîmée ou vide n'est jamais touchée.
        assert_eq!(team(&bl, &[0xFF; 0x8000]).err(), Some(NO_SAVE));
        blue[0x2600] ^= 1;
        assert_eq!(team(&bl, &blue).err(), Some(NO_SAVE));
    }
}
