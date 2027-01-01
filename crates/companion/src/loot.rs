//! Inventaire de n'importe quel jeu, tiré des codes connus : « Have Red Key »
//! dit où est rangée la clé rouge. On lit cette mémoire, on n'y écrit jamais.

use crate::{Hint, Icon, Shelf, Thing, facts};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Read {
    /// Présent dès que la valeur n'est pas nulle.
    Any,
    Bits(u8),
    /// Un choix parmi plusieurs valeurs de la même adresse.
    Same(u8),
    /// Quantité ; vrai pour un décimal codé.
    Count(bool),
}
#[derive(Clone, Debug)]
struct Loot { shelf: usize, name: String, at: u32, how: Read }

const SHELVES: [(&str, Icon); 6] = [("Armes", Icon::Sword), ("Équipement", Icon::Star), ("Magie", Icon::Energy), ("Clés", Icon::Key), ("Objets", Icon::Bag), ("Débloqué", Icon::Badge)];

/// Ce qui n'est ni un objet, ni compréhensible sans le code.
const NOT: &[&str] = &[
    "all", "every", "everything", "any", "anywhere", "best", "max", "maximum", "most", "max.", "full", "infinite", "unlimited", "inf", "lots", "lot", "only", "after", "when", "while", "instead", "doesn", "don",
    "no", "not", "without", "if", "you", "your", "using", "press", "effect", "always", "never", "code", "note", "see", "debug", "mode", "menu", "cheat", "test", "random",
    "life", "lives", "health", "energy", "hp", "mp", "pp", "sp", "ep", "tp", "money", "gold", "cash", "coins", "coin", "gp", "gil", "credits", "credit", "continues", "continue", "time", "timer", "clock", "score", "points",
    "exp", "experience", "level", "levels", "speed", "strength", "defense", "attack", "vitality", "stamina", "dexterity", "agility", "accuracy", "luck", "intelligence", "wisdom", "power", "pow", "fuel", "oxygen", "air", "gas",
    "slot", "position", "digit", "quantity", "modifier", "p2", "p3", "p4", "2p", "2", "p", "opponent", "cpu", "enemy", "enemies", "boss", "rival", "player", "players", "stage", "stages", "world", "round", "rounds", "rank", "ranking",
    "invincible", "invincibility", "invisible", "jump", "jumps", "moon", "walk", "hit", "hits", "damage", "outs", "strikes", "downs", "timeouts", "frame", "frames", "minutes", "seconds", "wins", "win", "ending", "character", "characters",
    "status", "stats", "type", "usage", "use", "activated", "enabled", "enable", "disable", "access", "available", "slots", "handling", "engine", "engines", "tires", "money", "percent", "st", "nd", "rd", "th", "part", "set", "meter", "bar",
    "lap", "laps", "race", "sound", "music", "screen", "cursor", "select", "start", "press", "button", "controls", "control", "fatality", "yard", "yards", "battle", "battles", "turns", "turn", "able", "ability", "abilities", "skill", "skills",
    "live", "ships", "gametime", "shots", "tries", "ammo's", "mm", "continues", "option", "options", "costume", "costumes", "outfit", "track", "tracks", "course", "courses",
    "to", "for", "at", "from", "both", "unit", "troops", "cars", "car", "rate", "size", "different", "extra", "special", "items", "item", "weapons", "weapon", "things", "stuff", "more", "many", "less", "one", "next", "other", "first", "last",
    "played", "completed", "complete", "beaten", "beat", "password", "stat", "shooting", "head", "body", "big", "good", "great", "loads", "tons", "plenty", "bonus", "hard", "easy", "normal", "expert", "difficulty", "game", "games", "level's", "charge",
];
const ARMS: &[&str] = &["sword", "swords", "gun", "guns", "shot", "shots", "blade", "axe", "axes", "knife", "knives", "bow", "arrow", "arrows", "missile", "missiles", "beam", "rifle", "pistol", "shotgun", "shotguns", "launcher", "laser", "lasers", "cannon", "hammer", "whip", "dagger", "daggers", "spear", "lance", "bomb", "bombs", "grenade", "grenades", "granades", "dynamite", "bullets", "ammo", "rocket", "rockets", "shuriken", "shurikens", "boomerang", "boomerangs", "flamethrower", "thrower", "uzi", "torpedoes", "torpedo", "mines", "mace", "club", "saber", "rod", "buster", "machinegun", "machine", "chaingun", "crossbow", "spread", "plasma", "molotov", "shells", "clip", "clips", "homing", "staff", "katana", "nunchaku", "darts", "harpoon", "bazooka", "magnum", "claw", "claws"];
const WORN: &[&str] = &["armor", "armour", "shield", "shields", "boots", "helmet", "helm", "ring", "suit", "vest", "gloves", "glove", "gauntlet", "gauntlets", "cape", "cloak", "robe", "tunic", "shoes", "belt", "bracelet", "amulet", "necklace", "mail", "cap", "hat", "mask", "coat", "flippers", "earring", "armlet", "goggles", "jacket", "wings", "crown"];
const SPELLS: &[&str] = &["spell", "spells", "magic", "magics", "crystal", "crystals", "orb", "orbs", "scroll", "scrolls", "summon", "esper", "tome", "book", "medallion", "rune", "runes", "alchemy"];
const KEYS: &[&str] = &["key", "keys", "keycard", "card", "pass", "passkey"];

/// Noms courants : français, et vrai si le mot est féminin.
const NOUNS: &[(&str, &str, bool)] = &[
    ("sword", "Épée", true), ("shield", "Bouclier", false), ("shields", "Boucliers", false), ("key", "Clé", true), ("keys", "Clés", true), ("card", "Carte", true), ("bomb", "Bombe", true), ("bombs", "Bombes", true), ("bow", "Arc", false),
    ("arrow", "Flèche", true), ("arrows", "Flèches", true), ("missile", "Missile", false), ("missiles", "Missiles", false), ("boots", "Bottes", true), ("shoes", "Chaussures", true), ("armor", "Armure", true), ("armour", "Armure", true),
    ("helmet", "Casque", false), ("ring", "Anneau", false), ("rings", "Anneaux", false), ("potion", "Potion", true), ("potions", "Potions", true), ("map", "Carte", true), ("compass", "Boussole", true), ("raft", "Radeau", false), ("ladder", "Échelle", true),
    ("candle", "Bougie", true), ("flute", "Flûte", true), ("lamp", "Lampe", true), ("hammer", "Marteau", false), ("axe", "Hache", true), ("axes", "Haches", true), ("knife", "Couteau", false), ("knives", "Couteaux", false), ("dagger", "Dague", true),
    ("daggers", "Dagues", true), ("whip", "Fouet", false), ("boomerang", "Boomerang", false), ("boomerangs", "Boomerangs", false), ("rod", "Baguette", true), ("wand", "Baguette", true), ("staff", "Bâton", false), ("cape", "Cape", true), ("cloak", "Cape", true),
    ("gloves", "Gants", false), ("glove", "Gant", false), ("grenades", "Grenades", true), ("grenade", "Grenade", true), ("bullets", "Balles", true), ("ammo", "Munitions", true), ("rockets", "Roquettes", true), ("rocket", "Roquette", true), ("pistol", "Pistolet", false),
    ("shotgun", "Fusil à pompe", false), ("laser", "Laser", false), ("rope", "Corde", true), ("herb", "Herbe", true), ("herbs", "Herbes", true), ("food", "Nourriture", true), ("water", "Eau", true), ("egg", "Œuf", false), ("eggs", "Œufs", false),
    ("crystal", "Cristal", false), ("crystals", "Cristaux", false), ("orb", "Orbe", false), ("gem", "Gemme", true), ("gems", "Gemmes", true), ("jewel", "Joyau", false), ("star", "Étoile", true), ("stars", "Étoiles", true), ("book", "Livre", false),
    ("scroll", "Parchemin", false), ("mirror", "Miroir", false), ("crown", "Couronne", true), ("torch", "Torche", true), ("letter", "Lettre", true), ("bottle", "Flacon", false), ("meat", "Viande", true), ("bread", "Pain", false), ("apple", "Pomme", true), ("apples", "Pommes", true),
    ("seeds", "Graines", true), ("mushroom", "Champignon", false), ("feather", "Plume", true), ("hearts", "Cœurs", false), ("heart", "Cœur", false), ("medal", "Médaille", true), ("medals", "Médailles", true), ("spell", "Sort", false), ("spells", "Sorts", false),
    ("dynamite", "Dynamite", true), ("flashlight", "Lampe torche", true), ("mask", "Masque", false), ("bracelet", "Bracelet", false), ("amulet", "Amulette", true), ("belt", "Ceinture", true), ("spear", "Lance", true), ("lance", "Lance", true), ("bell", "Cloche", true),
    ("cross", "Croix", true), ("shurikens", "Shurikens", false), ("diamond", "Diamant", false), ("diamonds", "Diamants", false), ("oil", "Huile", true), ("robe", "Robe", true), ("suit", "Combinaison", true), ("vest", "Gilet", false), ("hat", "Chapeau", false),
    ("shovel", "Pelle", true), ("pickaxe", "Pioche", true), ("ticket", "Billet", false), ("passport", "Passeport", false), ("torpedoes", "Torpilles", true), ("tent", "Tente", true), ("tents", "Tentes", true), ("medicine", "Remède", false), ("rock", "Pierre", true), ("rocks", "Pierres", true), ("stone", "Pierre", true), ("stones", "Pierres", true),
];
/// Précisions : masculin, féminin.
const WHICH: &[(&str, &str, &str)] = &[
    ("red", "rouge", "rouge"), ("blue", "bleu", "bleue"), ("green", "vert", "verte"), ("yellow", "jaune", "jaune"), ("white", "blanc", "blanche"), ("black", "noir", "noire"), ("purple", "violet", "violette"), ("pink", "rose", "rose"), ("orange", "orange", "orange"), ("brown", "marron", "marron"),
    ("gold", "en or", "en or"), ("golden", "d'or", "d'or"), ("silver", "d'argent", "d'argent"), ("iron", "de fer", "de fer"), ("steel", "d'acier", "d'acier"), ("bronze", "de bronze", "de bronze"), ("wooden", "de bois", "de bois"), ("wood", "de bois", "de bois"), ("leather", "de cuir", "de cuir"), ("diamond", "de diamant", "de diamant"), ("crystal", "de cristal", "de cristal"), ("bone", "d'os", "d'os"),
    ("magic", "magique", "magique"), ("magical", "magique", "magique"), ("fire", "de feu", "de feu"), ("flame", "de feu", "de feu"), ("ice", "de glace", "de glace"), ("thunder", "de foudre", "de foudre"), ("lightning", "de foudre", "de foudre"), ("water", "d'eau", "d'eau"), ("wind", "du vent", "du vent"), ("earth", "de terre", "de terre"), ("light", "de lumière", "de lumière"), ("dark", "des ténèbres", "des ténèbres"),
    ("small", "(petit)", "(petite)"), ("large", "(grand)", "(grande)"), ("super", "super", "super"), ("holy", "sacré", "sacrée"), ("dragon", "du dragon", "du dragon"), ("power", "de puissance", "de puissance"), ("master", "de maître", "de maître"), ("skull", "crâne", "crâne"), ("life", "de vie", "de vie"), ("smart", "intelligent", "intelligente"), ("smoke", "fumigène", "fumigène"), ("throwing", "de lancer", "de lancer"), ("moon", "de lune", "de lune"), ("sun", "du soleil", "du soleil"), ("silk", "de soie", "de soie"), ("poison", "empoisonné", "empoisonnée"),
];

/// Traduit un nom simple et sûr ; les autres restent comme les joueurs les connaissent.
fn french(name: &str) -> String {
    let low = name.to_lowercase();
    let words: Vec<&str> = low.split(' ').collect();
    let noun = words.last().and_then(|w| NOUNS.iter().find(|n| n.0 == *w));
    let which: Option<Vec<_>> = words[..words.len().saturating_sub(1)].iter().map(|w| WHICH.iter().find(|x| x.0 == *w)).collect();
    if let (Some((_, noun, she)), Some(which)) = (noun, which) {
        let many = noun.ends_with(['s', 'x']) && !noun.ends_with("oix");
        return which.iter().rev().fold(noun.to_string(), |t, (_, m, f)| {
            let w = if *she { f } else { m };
            // Seules les couleurs simples s'accordent.
            let s = if many && !w.contains([' ', '\'', '(']) && !w.ends_with('s') && !matches!(*w, "super" | "marron" | "orange") { "s" } else { "" };
            format!("{t} {w}{s}")
        });
    }
    name.split(' ').map(|w| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
    }).collect::<Vec<_>>().join(" ")
}

/// Nom de l'objet, quantité annoncée, et s'il s'agit d'un déblocage.
fn named(code: &str) -> Option<(String, bool, bool)> {
    let mut deep = 0;
    // Ce qui est entre parenthèses précise le code, pas l'objet.
    let bare: String = code.replace("&amp;", "&").replace("&quot;", "").chars().filter(|c| {
        match c { '(' | '[' => deep += 1, ')' | ']' => { deep -= 1; return false }, _ => {} }
        deep <= 0
    }).collect::<String>().replace('\\', " \\ ").replace('>', " > ");
    let low = code.to_lowercase();
    if ["p2", "p3", "p4", "player 2", "player 3", "player 4", "not ", "p1 &"].iter().any(|t| low.contains(t)) {
        return None;
    }
    let mut words: Vec<&str> = bare.split_whitespace().collect();
    let (many, open) = match words.first()?.to_lowercase().as_str() {
        "infinite" | "unlimited" | "inf." => (true, false),
        "have" | "got" | "own" | "obtain" | "obtained" | "equip" => (false, false),
        "unlock" => (false, true),
        _ if words.last().is_some_and(|w| w.eq_ignore_ascii_case("unlocked")) => { words.pop(); words.insert(0, ""); (false, true) }
        _ => return None,
    };
    words.remove(0);
    // « Weapons> Shotgun » : la rubrique ne fait pas partie du nom.
    if let Some(i) = words.iter().rposition(|w| matches!(*w, "\\" | ">")) { words.drain(..=i); }
    let mut many = many;
    while let Some(w) = words.first().map(|w| w.to_lowercase()) {
        if w.bytes().all(|b| b.is_ascii_digit()) { many = true } else if !matches!(w.as_str(), "the" | "a" | "an" | "some" | "of" | "infinite" | "x") { break }
        words.remove(0);
    }
    while words.last().is_some_and(|w| matches!(w.to_lowercase().as_str(), "p1" | "left" | "remaining" | "obtained" | "unlocked" | "equipped" | "inventory" | "in")) { words.pop(); }
    let name = words.join(" ").trim_matches(['-', '.', ',', ':', '!', ' ', '*']).to_string();
    let bad = |w: &str| NOT.contains(&w.to_lowercase().as_str()) || w.contains(['/', '&', '+', '?', '=', ',', '$', '%', ';', ':', '#']);
    // « Fire » seul n'est rien ; « Weapon 30 » non plus.
    if words.is_empty() || words.len() > 4 || !(3..=26).contains(&name.chars().count()) || words.iter().any(|w| bad(w)) || words.iter().any(|w| w.bytes().any(|b| b.is_ascii_digit())) || !name.is_ascii() {
        return None;
    }
    Some((name, many, open))
}

pub struct Bag { list: Vec<Loot>, /// Changements récents de chaque adresse : un décor qui bouge n'est pas un objet.
    calm: HashMap<u32, (u8, u16)> }

impl Bag {
    pub fn new(system: &str, hints: &[Hint]) -> Self {
        // Adresse, valeur écrite, nom, quantité annoncée, déblocage.
        let mut raw: Vec<(u32, u8, String, bool, bool)> = vec![];
        for h in hints {
            let (Some((name, many, open)), [p]) = (named(&h.name), &h.patches[..]) else { continue };
            let bytes = p.value.to_le_bytes();
            let md = matches!(system, "md" | "n64");
            // Un mot : l'octet qui porte la valeur.
            let (at, v) = match (p.wide, bytes) {
                (false, [v, _]) => (p.addr, v),
                (true, [v, 0]) => (p.addr + if md && p.addr & 1 == 0 { 1 } else { 0 }, v),
                (true, [0, v]) => (p.addr + if md { 0 } else { 1 }, v),
                (true, [v, w]) if v == w => (p.addr, v),
                _ => continue,
            };
            let name = french(&name);
            if v == 0 || p.compare.is_some() || !facts::is_ram(system, at) || raw.iter().any(|r| r.2 == name) {
                continue;
            }
            raw.push((at, v, name, many, open));
        }
        let mut list: Vec<Loot> = raw.iter().map(|(at, v, name, many, open)| {
            let peers: Vec<u8> = raw.iter().filter(|r| r.0 == *at && !r.3).map(|r| r.1).collect();
            let how = if *many || matches!(v, 0x63 | 0x99 | 0x62 | 0x09) && peers.len() < 2 {
                Read::Count(*v == 0x99)
            } else if peers.len() < 2 {
                if v.is_power_of_two() && *v > 2 { Read::Bits(*v) } else { Read::Any }
            } else if peers.iter().all(|p| p.is_power_of_two()) && !(peers.len() == 2 && peers.contains(&1) && peers.contains(&2)) {
                Read::Bits(*v)
            } else {
                Read::Same(*v)
            };
            let low = name.to_lowercase();
            // Le classement regarde aussi le nom d'origine des mots traduits.
            let is = |set: &[&str]| low.split(' ').any(|w| set.contains(&w) || NOUNS.iter().any(|n| n.1.eq_ignore_ascii_case(w) && set.contains(&n.0) || n.1.to_lowercase() == w && set.contains(&n.0)));
            let shelf = if *open { 5 } else if is(KEYS) { 3 } else if is(WORN) { 1 } else if is(ARMS) { 0 } else if is(SPELLS) { 2 } else { 4 };
            Loot { shelf, name: name.clone(), at: *at, how }
        }).collect();
        // Une ou deux trouvailles ne font pas un inventaire, mais restent bonnes à savoir.
        list.truncate(400);
        Self { list, calm: HashMap::new() }
    }
    pub fn forget(&mut self, known: impl Fn(u32) -> bool) {
        self.list.retain(|l| !known(l.at));
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    /// À appeler deux fois par seconde.
    pub fn shelves(&mut self, read: impl Fn(u32) -> u8) -> Vec<Shelf> {
        let mut out: Vec<Shelf> = SHELVES.iter().map(|(title, icon)| Shelf { title, icon: *icon, things: vec![] }).collect();
        let mut seen = std::collections::HashSet::new();
        for l in &self.list {
            let v = read(l.at);
            let c = self.calm.entry(l.at).or_insert((v, 0));
            if seen.insert(l.at) {
                c.1 = if c.0 != v { (c.1 + 24).min(240) } else { c.1.saturating_sub(1) };
                c.0 = v;
            }
            if c.1 > 120 {
                continue;
            }
            let mut t = Thing::found(&l.name, match l.how {
                Read::Any | Read::Count(_) => v != 0 && v != 0xFF,
                Read::Bits(m) => v & m == m,
                Read::Same(x) => v == x,
            });
            // Une valeur pleine de uns vaut « oui » quand on attend un seul drapeau.
            if l.how == Read::Any && v == 0xFF { t.have = true }
            if let Read::Count(bcd) = l.how && t.have {
                let n = if bcd && v & 15 < 10 && v >> 4 < 10 { (v >> 4) * 10 + (v & 15) } else { v };
                if n <= 200 { t.count = n as u32 }
            }
            if matches!(l.how, Read::Same(_)) && t.have { t.note = "en service".into() }
            out[l.shelf].things.push(t);
        }
        out.retain(|s| !s.things.is_empty());
        out
    }
}

/// Pour les outils de contrôle.
#[doc(hidden)]
pub fn listing(system: &str, hints: &[Hint]) -> Vec<String> {
    Bag::new(system, hints).list.iter().map(|l| format!("{}: {} @{:X} {:?}", SHELVES[l.shelf].0, l.name, l.at, l.how)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use emu_core::cheat::Patch;

    #[test]
    fn headings_are_not_part_of_a_name() {
        for (code, name) in [("Unlock Weapons> Far Sight", "Far Sight"), ("Have\\Magic Beans", "Magic Beans"), ("Have Options\\Rose Brooch", "Rose Brooch")] {
            assert_eq!(named(code).map(|n| n.0).as_deref(), Some(name), "{code}");
        }
    }

    #[test]
    fn known_codes_become_an_inventory() {
        let h = |name: &str, addr, value| Hint { name: name.into(), patches: vec![Patch { addr, value, compare: None, wide: false }] };
        let mut b = Bag::new("nes", &[h("Have Red Key", 0x600, 1), h("Have 99 Magic Arrows", 0x601, 0x63), h("Have Max Health", 0x602, 9), h("Have Sword", 0x603, 1), h("Have Fire Sword", 0x603, 4), h("Unlock Zorg (P2)", 0x604, 1), h("Infinite Bombs", 0x605, 9)]);
        let s = b.shelves(|a| [1, 12, 0, 5, 0, 0][(a - 0x600) as usize]);
        let all: Vec<_> = s.iter().flat_map(|s| s.things.iter().map(|t| (s.title, t.name.as_str(), t.have, t.count))).collect();
        assert_eq!(all, [("Armes", "Flèches magiques", true, 12), ("Armes", "Épée", true, 0), ("Armes", "Épée de feu", true, 0), ("Armes", "Bombes", false, 0), ("Clés", "Clé rouge", true, 0)]);
        assert_eq!(french("Golden Axes"), "Haches d'or");
        assert_eq!(french("Triforce piece"), "Triforce Piece");
    }
}
