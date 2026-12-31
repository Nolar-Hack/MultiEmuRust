//! Équipement des jeux connus : ce qu'on possède, et ce qui reste à trouver.

use crate::{Icon, Shelf, Thing, facts::{MAJORA, OCARINA, PAPER}};

/// Une chose qu'on peut avoir, et comment elle se lit.
pub enum Own {
    /// Un ou plusieurs bits.
    Bit(&'static str, u32, u8),
    /// Niveau, à partir de 1 ; la suite des noms donne les améliorations.
    Level(&'static [&'static str], u32),
    /// Bits comptés ensemble : nom, adresse, masque, total.
    Ones(&'static str, u32, u8, u32),
    /// Case qui garde un numéro d'objet : ses noms, son adresse, le numéro du premier.
    Slot(&'static [&'static str], u32, u8),
    /// Case vide à 255, pleine sinon.
    Held(&'static str, u32),
    /// Niveau rangé dans quelques bits : décalage, masque.
    Bits(&'static [&'static str], u32, u8, u8),
    /// Nombre simple, puis total s'il est connu.
    Count(&'static str, u32, u32),
}
use Own::*;

pub struct Gear {
    pub system: &'static [&'static str],
    pub title: &'static [&'static str],
    pub shelves: &'static [(&'static str, Icon, &'static [Own])],
}

static FLASK: &[&str] = &["Champignon", "Flacon vide", "Potion rouge", "Potion verte", "Potion bleue", "Fée en flacon", "Abeille", "Abeille dorée"];

pub static GEARS: &[Gear] = &[
    Gear { system: &["nes", "fds"], title: &["legendofzelda", "zeldanodensetsu1hyrulefantasy", "zeldanodensetsuhyrulefantasy"], shelves: &[
        ("Quête", Icon::Star, &[Ones("Triforce de la Sagesse", 0x671, 0xFF, 8)]),
    ] },
    Gear { system: &["nes"], title: &["zeldaiiadventureoflink", "zelda2adventureoflink"], shelves: &[
        ("Objets", Icon::Bag, &[
            Bit("Bougie", 0x785, 0xFF), Bit("Gant", 0x786, 0xFF), Bit("Radeau", 0x787, 0xFF), Bit("Bottes", 0x788, 0xFF),
            Bit("Flûte", 0x789, 0xFF), Bit("Croix", 0x78A, 0xFF), Bit("Marteau", 0x78B, 0xFF), Bit("Clé magique", 0x78C, 0xFF),
        ]),
        ("Magie", Icon::Energy, &[
            Bit("Bouclier", 0x77B, 0xFF), Bit("Saut", 0x77C, 0xFF), Bit("Vie", 0x77D, 0xFF), Bit("Fée", 0x77E, 0xFF),
            Bit("Feu", 0x77F, 0xFF), Bit("Reflet", 0x780, 0xFF), Bit("Énigme", 0x781, 0xFF), Bit("Foudre", 0x782, 0xFF),
        ]),
    ] },
    Gear { system: &["nes", "fds"], title: &["metroid"], shelves: &[
        ("Équipement", Icon::Shield, &[
            Bit("Boule Morphing", 0x6878, 0x10), Bit("Bombes", 0x6878, 1), Bit("Bottes de saut", 0x6878, 2), Bit("Attaque en vrille", 0x6878, 8),
            Bit("Costume Varia", 0x6878, 0x20), Count("Réservoirs d'énergie", 0x6877, 6),
        ]),
        ("Rayons", Icon::Ammo, &[Bit("Rayon long", 0x6878, 4), Bit("Rayon de glace", 0x6878, 0x80), Bit("Rayon à ondes", 0x6878, 0x40)]),
    ] },
    Gear { system: &["gb"], title: &["metroidiireturnofsamus", "metroid2returnofsamus", "metroidii"], shelves: &[
        ("Équipement", Icon::Shield, &[
            Bit("Bombes", 0xD045, 1), Bit("Bottes de saut", 0xD045, 2), Bit("Attaque en vrille", 0xD045, 4), Bit("Saut spatial", 0xD045, 8),
            Bit("Boule bondissante", 0xD045, 16), Bit("Boule araignée", 0xD045, 32), Bit("Costume Varia", 0xD045, 64),
        ]),
    ] },
    Gear { system: &["snes"], title: &["supermetroid"], shelves: &[
        ("Équipement", Icon::Shield, &[
            Bit("Boule Morphing", 0x7E09A4, 4), Bit("Bombes", 0x7E09A5, 0x10), Bit("Boule bondissante", 0x7E09A4, 2), Bit("Attaque en vrille", 0x7E09A4, 8),
            Bit("Costume Varia", 0x7E09A4, 1), Bit("Costume Gravité", 0x7E09A4, 0x20), Bit("Bottes de saut", 0x7E09A5, 1), Bit("Saut spatial", 0x7E09A5, 2),
            Bit("Accélérateur", 0x7E09A5, 0x20), Bit("Grappin", 0x7E09A5, 0x40), Bit("Rayon X", 0x7E09A5, 0x80),
        ]),
        ("Rayons", Icon::Ammo, &[
            Bit("Rayon chargé", 0x7E09A9, 0x10), Bit("Rayon de glace", 0x7E09A8, 2), Bit("Rayon à ondes", 0x7E09A8, 1), Bit("Spazer", 0x7E09A8, 4), Bit("Rayon plasma", 0x7E09A8, 8),
        ]),
    ] },
    Gear { system: &["gba"], title: &["metroidfusion", "metroid4fusion"], shelves: &[
        ("Équipement", Icon::Shield, &[
            Bit("Boule Morphing", 0x300131C, 0x40), Bit("Bottes de saut", 0x300131C, 1), Bit("Accélérateur", 0x300131C, 2), Bit("Saut spatial", 0x300131C, 4),
            Bit("Attaque en vrille", 0x300131C, 8), Bit("Costume Varia", 0x300131C, 0x10), Bit("Costume Gravité", 0x300131C, 0x20),
        ]),
        ("Rayons", Icon::Ammo, &[
            Bit("Rayon chargé", 0x300131A, 1), Bit("Rayon large", 0x300131A, 2), Bit("Rayon plasma", 0x300131A, 4), Bit("Rayon à ondes", 0x300131A, 8), Bit("Rayon de glace", 0x300131A, 0x10),
        ]),
        ("Missiles et bombes", Icon::Bomb, &[
            Bit("Missiles", 0x300131B, 1), Bit("Super missiles", 0x300131B, 2), Bit("Missiles de glace", 0x300131B, 4), Bit("Missiles diffuseurs", 0x300131B, 8),
            Bit("Bombes", 0x300131B, 0x10), Bit("Super bombes", 0x300131B, 0x20),
        ]),
    ] },
    Gear { system: &["gba"], title: &["metroidzeromission"], shelves: &[
        ("Équipement", Icon::Shield, &[
            Bit("Boule Morphing", 0x300153E, 0x40), Bit("Bombes", 0x300153C, 0x80), Bit("Prise de force", 0x300153E, 0x80), Bit("Bottes de saut", 0x300153E, 1),
            Bit("Accélérateur", 0x300153E, 2), Bit("Saut spatial", 0x300153E, 4), Bit("Attaque en vrille", 0x300153E, 8), Bit("Costume Varia", 0x300153E, 0x10),
            Bit("Costume Gravité", 0x300153E, 0x20),
        ]),
        ("Rayons", Icon::Ammo, &[
            Bit("Rayon long", 0x300153C, 1), Bit("Rayon chargé", 0x300153C, 0x10), Bit("Rayon de glace", 0x300153C, 2), Bit("Rayon à ondes", 0x300153C, 4), Bit("Rayon plasma", 0x300153C, 8),
        ]),
    ] },
    Gear { system: &["snes"], title: &["legendofzeldaalinktopast", "zeldanodensetsukamigaminotriforce"], shelves: &[
        ("Équipement", Icon::Shield, &[
            Level(&["Épée de combat", "Excalibur", "Épée trempée", "Épée d'or"], 0x7EF359), Level(&["Bouclier", "Bouclier de feu", "Bouclier miroir"], 0x7EF35A),
            Level(&["Tunique bleue", "Tunique rouge"], 0x7EF35B), Level(&["Gants de puissance", "Gants du titan"], 0x7EF354),
            Bit("Bottes de Pégase", 0x7EF355, 0xFF), Bit("Palmes", 0x7EF356, 0xFF), Bit("Perle de lune", 0x7EF357, 0xFF),
        ]),
        ("Flacons", Icon::Flask, &[Level(FLASK, 0x7EF35C), Level(FLASK, 0x7EF35D), Level(FLASK, 0x7EF35E), Level(FLASK, 0x7EF35F)]),
        ("Quête", Icon::Star, &[Ones("Pendentifs", 0x7EF374, 7, 3), Ones("Cristaux", 0x7EF37A, 0x7F, 7), Count("Quarts de cœur", 0x7EF36B, 4)]),
    ] },
    Gear { system: &["gba"], title: &["legendofzeldaminishcap", "zeldanodensetsufushiginoboushi"], shelves: &[
        ("Équipement", Icon::Shield, &[
            Bit("Épée de Smith", 0x2002B32, 0x0C), Bit("Épée blanche", 0x2002B32, 0x30), Bit("Épée blanche améliorée", 0x2002B32, 0xC0), Bit("Épée blanche parfaite", 0x2002B33, 0x03), Bit("Épée de quatre", 0x2002B33, 0x30),
            Bit("Petit bouclier", 0x2002B35, 0x0C), Bit("Bouclier miroir", 0x2002B35, 0x30), Bit("Bottes de Pégase", 0x2002B37, 0x0C),
            Bit("Anneau de grimpe", 0x2002B43, 0x03), Bit("Bracelets de force", 0x2002B43, 0x0C), Bit("Palmes", 0x2002B43, 0x30),
        ]),
        ("Objets", Icon::Bag, &[
            Bit("Bombes", 0x2002B33, 0xC0), Bit("Bombes à distance", 0x2002B34, 0x03), Bit("Arc", 0x2002B34, 0x0C), Bit("Arc de lumière", 0x2002B34, 0x30),
            Bit("Boomerang", 0x2002B34, 0xC0), Bit("Boomerang magique", 0x2002B35, 0x03), Bit("Lanterne", 0x2002B35, 0xC0), Bit("Pot magique", 0x2002B36, 0x0C),
            Bit("Canne de Pacci", 0x2002B36, 0x30), Bit("Gants de taupe", 0x2002B36, 0xC0), Bit("Cape de Roc", 0x2002B37, 0x03), Bit("Ocarina du Vent", 0x2002B37, 0xC0),
        ]),
        ("Quête", Icon::Star, &[Ones("Flacons", 0x2002B39, 0x55, 4)]),
    ] },
    Gear { system: &["n64"], title: &["legendofzeldaocarinaoftime", "legendofzeldaocarinaoftimemasterquest"], shelves: &[
        ("Équipement", Icon::Shield, &[
            Bit("Épée Kokiri", OCARINA + 0x9D, 1), Bit("Épée de Légende", OCARINA + 0x9D, 2), Bit("Épée de Biggoron", OCARINA + 0x9D, 4),
            Bit("Bouclier Mojo", OCARINA + 0x9D, 0x10), Bit("Bouclier Hylien", OCARINA + 0x9D, 0x20), Bit("Bouclier Miroir", OCARINA + 0x9D, 0x40),
            Bit("Tunique Goron", OCARINA + 0x9C, 2), Bit("Tunique Zora", OCARINA + 0x9C, 4), Bit("Bottes de plomb", OCARINA + 0x9C, 0x20), Bit("Bottes de vol", OCARINA + 0x9C, 0x40),
            Bits(&["Bracelet Goron", "Gantelets d'argent", "Gantelets d'or"], OCARINA + 0xA3, 6, 3), Bits(&["Écaille d'argent", "Écaille d'or"], OCARINA + 0xA2, 1, 7),
        ]),
        ("Objets", Icon::Bag, &[Slot(&["Bâtons Mojo"], OCARINA + 0x74, 0), Slot(&["Noix Mojo"], OCARINA + 0x75, 1), Slot(&["Bombes"], OCARINA + 0x76, 2), Slot(&["Arc"], OCARINA + 0x77, 3), Slot(&["Lance-pierre"], OCARINA + 0x7A, 6), Slot(&["Ocarina des fées", "Ocarina du Temps"], OCARINA + 0x7B, 7), Slot(&["Grappin", "Super grappin"], OCARINA + 0x7D, 0xA), Slot(&["Missiles Teigneux"], OCARINA + 0x7C, 9), Slot(&["Boomerang"], OCARINA + 0x80, 14), Slot(&["Monocle de Vérité"], OCARINA + 0x81, 15), Slot(&["Haricots magiques"], OCARINA + 0x82, 16), Slot(&["Masse des Titans"], OCARINA + 0x83, 17)]),
        ("Magie", Icon::Star, &[Slot(&["Flèches de feu"], OCARINA + 0x78, 4), Slot(&["Flèches de glace"], OCARINA + 0x7E, 12), Slot(&["Flèches de lumière"], OCARINA + 0x84, 18), Slot(&["Feu de Din"], OCARINA + 0x79, 5), Slot(&["Vent de Farore"], OCARINA + 0x7F, 13), Slot(&["Amour de Nayru"], OCARINA + 0x85, 19)]),
        ("Mélodies", Icon::Book, &[Bit("Berceuse de Zelda", OCARINA + 0xA6, 0x10), Bit("Chant d'Epona", OCARINA + 0xA6, 0x20), Bit("Chant de Saria", OCARINA + 0xA6, 0x40), Bit("Chant du Soleil", OCARINA + 0xA6, 0x80), Bit("Chant du Temps", OCARINA + 0xA5, 0x1), Bit("Chant des Tempêtes", OCARINA + 0xA5, 0x2), Bit("Menuet des bois", OCARINA + 0xA7, 0x40), Bit("Boléro du feu", OCARINA + 0xA7, 0x80), Bit("Sérénade de l'eau", OCARINA + 0xA6, 0x1), Bit("Requiem des esprits", OCARINA + 0xA6, 0x2), Bit("Nocturne de l'ombre", OCARINA + 0xA6, 0x4), Bit("Prélude de la lumière", OCARINA + 0xA6, 0x8)]),
        ("Quête", Icon::Star, &[
            Bit("Émeraude Kokiri", OCARINA + 0xA5, 4), Bit("Rubis Goron", OCARINA + 0xA5, 8), Bit("Saphir Zora", OCARINA + 0xA5, 0x10),
            Bit("Médaillon de la forêt", OCARINA + 0xA7, 1), Bit("Médaillon du feu", OCARINA + 0xA7, 2), Bit("Médaillon de l'eau", OCARINA + 0xA7, 4),
            Bit("Médaillon de l'esprit", OCARINA + 0xA7, 8), Bit("Médaillon de l'ombre", OCARINA + 0xA7, 0x10), Bit("Médaillon de la lumière", OCARINA + 0xA7, 0x20),
            Bit("Pierre de souffrance", OCARINA + 0xA5, 0x20), Bit("Carte Gerudo", OCARINA + 0xA5, 0x40), Count("Skulltulas d'or", OCARINA + 0xD1, 100),
        ]),
    ] },
    Gear { system: &["n64"], title: &["papermario"], shelves: &[
        ("Équipement", Icon::Shield, &[Slot(&["Marteau", "Super marteau", "Ultra marteau"], PAPER + 1, 0), Slot(&["Bottes", "Super bottes", "Ultra bottes"], PAPER, 0)]),
        ("Compagnons", Icon::Heart, &[
            Bit("Goombario", PAPER + 0x1C, 0xFF), Bit("Kooper", PAPER + 0x24, 0xFF), Bit("Bombette", PAPER + 0x2C, 0xFF), Bit("Parakarry", PAPER + 0x34, 0xFF),
            Bit("Bow", PAPER + 0x5C, 0xFF), Bit("Watt", PAPER + 0x44, 0xFF), Bit("Sushie", PAPER + 0x4C, 0xFF), Bit("Lakilester", PAPER + 0x54, 0xFF),
        ]),
        ("Quête", Icon::Star, &[Count("Esprits des étoiles", PAPER + 0x28E, 7)]),
    ] },
    Gear { system: &["n64"], title: &["legendofzeldamajorasmask"], shelves: &[
        ("Objets", Icon::Bag, &[Held("Ocarina du Temps", MAJORA + 0x70), Held("Arc", MAJORA + 0x71), Held("Flèches de feu", MAJORA + 0x72), Held("Flèches de glace", MAJORA + 0x73), Held("Flèches de lumière", MAJORA + 0x74), Held("Bombes", MAJORA + 0x76), Held("Missiles Teigneux", MAJORA + 0x77), Held("Bâtons Mojo", MAJORA + 0x78), Held("Noix Mojo", MAJORA + 0x79), Held("Haricots magiques", MAJORA + 0x7A), Held("Baril de poudre", MAJORA + 0x7C), Held("Boîte à images", MAJORA + 0x7D), Held("Monocle de Vérité", MAJORA + 0x7E), Held("Grappin", MAJORA + 0x7F), Held("Épée de la Grande Fée", MAJORA + 0x80)]),
        ("Masques", Icon::Star, &[Held("Masque du Facteur", MAJORA + 0x88), Held("Masque de Nuit", MAJORA + 0x89), Held("Masque d'Explosion", MAJORA + 0x8A), Held("Masque de Pierre", MAJORA + 0x8B), Held("Masque de la Grande Fée", MAJORA + 0x8C), Held("Masque Mojo", MAJORA + 0x8D), Held("Masque du Renard", MAJORA + 0x8E), Held("Masque de Parade", MAJORA + 0x8F), Held("Masque de Lapin", MAJORA + 0x90), Held("Masque de Don Gero", MAJORA + 0x91), Held("Masque des Senteurs", MAJORA + 0x92), Held("Masque Goron", MAJORA + 0x93), Held("Masque de Romani", MAJORA + 0x94), Held("Masque du Chef de Troupe", MAJORA + 0x95), Held("Masque de Kafei", MAJORA + 0x96), Held("Masque des Amoureux", MAJORA + 0x97), Held("Masque de Vérité", MAJORA + 0x98), Held("Masque Zora", MAJORA + 0x99), Held("Masque de Kamaro", MAJORA + 0x9A), Held("Masque Gibdo", MAJORA + 0x9B), Held("Masque de Garo", MAJORA + 0x9C), Held("Masque du Capitaine", MAJORA + 0x9D), Held("Masque du Géant", MAJORA + 0x9E), Held("Masque de la Divinité", MAJORA + 0x9F)]),
        ("Quête", Icon::Star, &[Ones("Vestiges des monstres", MAJORA + 0xBF, 0xF, 4)]),
    ] },
];

/// Remplit les rayons d'un jeu ; rien tant que rien n'est trouvé.
pub fn fill(shelves: &'static [(&'static str, Icon, &'static [Own])], read: impl Fn(u32) -> u8) -> Vec<Shelf> {
    shelves.iter().map(|(title, icon, list)| Shelf { title, icon: *icon, things: list.iter().map(|o| match *o {
        Bit(name, at, mask) => Thing::found(name, read(at) & mask != 0),
        // Un flacon change de contenu, il ne s'améliore pas.
        Level(names, at) if std::ptr::eq(names, FLASK) => {
            let v = read(at) as usize;
            Thing::found(names.get(v.wrapping_sub(1)).unwrap_or(&names[0]), (1..=names.len()).contains(&v))
        }
        Level(names, at) => Thing::level(names, read(at) as usize),
        Slot(names, at, first) => {
            let i = read(at).wrapping_sub(first) as usize;
            Thing::level(names, if i < names.len() { i + 1 } else { 0 })
        }
        Held(name, at) => Thing::found(name, read(at) != 0xFF),
        Bits(names, at, by, mask) => Thing::level(names, (read(at) >> by & mask) as usize),
        Ones(name, at, mask, total) => tally(name, (read(at) & mask).count_ones(), total),
        Count(name, at, total) => tally(name, read(at) as u32, total),
    }).collect() }).collect()
}
pub fn tally(name: &str, n: u32, total: u32) -> Thing {
    Thing { note: format!("{n} / {total}"), ..Thing::found(name, n > 0 && n <= total) }
}
