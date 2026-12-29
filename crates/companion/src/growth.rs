//! Ce que les jeux Pokémon calculent sans le montrer : expérience, sexe, chances de capture.

use crate::Stat;

/// Expérience totale pour atteindre un niveau, selon la courbe de l'espèce.
pub fn exp_at(curve: u8, level: u32) -> u32 {
    let n = level as i64;
    let c = n * n * n;
    if level < 2 {
        return 0;
    }
    (match curve {
        1 => match n { ..=50 => c * (100 - n) / 50, 51..=68 => c * (150 - n) / 100, 69..=98 => c * ((1911 - 10 * n) / 3) / 500, _ => c * (160 - n) / 100 },
        2 => match n { ..=15 => c * ((n + 1) / 3 + 24) / 50, 16..=36 => c * (n + 14) / 50, _ => c * (n / 2 + 32) / 50 },
        3 => 6 * c / 5 - 15 * n * n + 100 * n - 140,
        4 => 4 * c / 5,
        5 => 5 * c / 4,
        _ => c,
    }).max(0) as u32
}

/// Expérience gagnée depuis ce niveau, et celle qu'il demande en tout.
pub fn progress(curve: u8, level: u8, exp: u32) -> Option<(u32, u32)> {
    if level == 0 || level >= 100 {
        return None;
    }
    let (from, to) = (exp_at(curve, level as u32), exp_at(curve, level as u32 + 1));
    (to > from && exp >= from && exp <= to).then(|| (exp - from, to - from))
}

pub const NATURES: [&str; 25] = [
    "Hardi", "Solo", "Brave", "Rigide", "Mauvais", "Assuré", "Docile", "Relax", "Malin", "Lâche", "Timide", "Pressé", "Sérieux", "Jovial", "Naïf",
    "Modeste", "Doux", "Discret", "Pudique", "Foufou", "Calme", "Gentil", "Malpoli", "Prudent", "Bizarre",
];
/// Statistiques qu'une nature monte et baisse : attaque, défense, vitesse, puis spéciales.
pub fn leaning(nature: u8, stat: usize) -> i8 {
    let (up, down) = ((nature / 5) as usize + 1, (nature % 5) as usize + 1);
    if up == down { 0 } else if stat == up { 1 } else if stat == down { -1 } else { 0 }
}

/// Potentiel de naissance, en pour cent du maximum.
/// Statistique calculée comme le jeu : troisième génération, puis les deux premières.
pub fn third(s: &Stat, level: u8, hp: bool, one: bool) -> u16 {
    let l = level as u32;
    let core = (2 * s.base as u32 + s.iv as u32 + s.ev as u32 / 4) * l / 100;
    if hp { return if one { 1 } else { (core + l + 10) as u16 } }
    ((core + 5) * (10 + s.lean as i32) as u32 / 10) as u16
}
pub fn early(s: &Stat, level: u8, hp: bool) -> u16 {
    let l = level as u32;
    // Racine carrée arrondie au-dessus, plafonnée comme dans le jeu.
    let root = (0..=255u32).find(|r| r * r >= s.ev as u32).unwrap_or(255);
    let core = ((s.base as u32 + s.iv as u32) * 2 + root / 4) * l / 100;
    (core + if hp { l + 10 } else { 5 }) as u16
}

/// Niveau atteint avec cette expérience.
pub fn level(curve: u8, exp: u32) -> u8 {
    (2..=100).take_while(|l| exp_at(curve, *l) <= exp).last().unwrap_or(1) as u8
}

/// Valeurs de naissance, en pour cent du mieux possible.
pub fn potential(stats: &[Stat]) -> u32 {
    let (iv, max) = stats.iter().fold((0, 0), |s, x| (s.0 + x.iv as u32, s.1 + x.iv_max as u32));
    if max == 0 { 0 } else { iv * 100 / max }
}

/// Chances d'attraper avec une Poké Ball simple, en pour cent.
pub fn catch(second: bool, third: bool, rate: u8, hp: u16, max: u16, status: Option<&str>) -> u8 {
    let (r, h, m) = (rate as f32, hp.max(1) as f32, max.max(1) as f32);
    let (deep, light) = (matches!(status, Some("Sommeil" | "Gel")), matches!(status, Some("Poison" | "Brûlure" | "Paralysie")));
    let p = if third {
        (3.0 * m - 2.0 * h) * r / (3.0 * m) * if deep { 2.0 } else if light { 1.5 } else { 1.0 } / 255.0
    } else if second {
        // Un défaut du jeu : seuls le sommeil et le gel aident vraiment.
        ((3.0 * m - 2.0 * h) * r / (3.0 * m) + if deep { 10.0 } else { 0.0 } + 1.0) / 256.0
    } else {
        let s = if deep { 25.0 } else if light { 12.0 } else { 0.0 };
        let f = ((m * 255.0 / 12.0) / (h / 4.0).max(1.0)).min(255.0);
        s / 256.0 + (r + 1.0).min(256.0 - s) / 256.0 * (f + 1.0) / 256.0
    };
    (p * 100.0).round().clamp(1.0, 100.0) as u8
}

/// Ce que fait une attaque de la première génération : le jeu n'en dit rien.
pub fn first_effect(effect: u8) -> &'static str {
    match effect {
        0x00 => "Inflige des dégâts, sans autre effet.",
        0x01 => "Endort la cible.",
        0x02 => "20 % de chances d'empoisonner.",
        0x03 => "Rend la moitié des dégâts infligés.",
        0x04 => "10 % de chances de brûler.",
        0x05 => "10 % de chances de geler.",
        0x06 => "10 % de chances de paralyser.",
        0x07 => "Le lanceur tombe K.O. ; la défense adverse compte moitié moins.",
        0x08 => "Rend la moitié des dégâts, sur une cible endormie seulement.",
        0x09 => "Relance la dernière attaque de l'adversaire.",
        0x0A => "Monte l'attaque d'un cran.",
        0x0B => "Monte la défense d'un cran.",
        0x0C => "Monte la vitesse d'un cran.",
        0x0D => "Monte le spécial d'un cran.",
        0x0F => "Monte l'esquive d'un cran.",
        0x10 => "Rapporte de l'argent après le combat.",
        0x11 => "Touche toujours.",
        0x12 => "Baisse l'attaque adverse d'un cran.",
        0x13 => "Baisse la défense adverse d'un cran.",
        0x14 => "Baisse la vitesse adverse d'un cran.",
        0x15 => "Baisse le spécial adverse d'un cran.",
        0x16 => "Baisse la précision adverse d'un cran.",
        0x17 => "Baisse l'esquive adverse d'un cran.",
        0x18 => "Prend le type de la cible.",
        0x19 => "Efface tous les changements de statistiques.",
        0x1A => "Encaisse deux ou trois tours, puis rend le double des dégâts.",
        0x1B => "Frappe deux ou trois tours, puis rend confus.",
        0x1C => "Met fin au combat contre un Pokémon sauvage.",
        0x1D => "Frappe de deux à cinq fois.",
        0x1F => "10 % de chances d'apeurer.",
        0x20 => "Endort la cible.",
        0x21 => "40 % de chances d'empoisonner.",
        0x22 => "30 % de chances de brûler.",
        0x24 => "30 % de chances de paralyser.",
        0x25 => "30 % de chances d'apeurer.",
        0x26 => "Met K.O. d'un coup, si le lanceur est plus rapide.",
        0x27 => "Se prépare un tour, frappe au suivant.",
        0x28 => "Retire la moitié des PV restants.",
        0x29 => "Inflige toujours les mêmes dégâts.",
        0x2A => "Emprisonne de deux à cinq tours : la cible ne peut rien faire.",
        0x2B => "S'envole ou s'enterre un tour, frappe au suivant.",
        0x2C => "Frappe deux fois.",
        0x2D => "En cas d'échec, blesse le lanceur.",
        0x2E => "Empêche l'adversaire de baisser vos statistiques.",
        0x2F => "Devrait donner plus de coups critiques ; un défaut du jeu en donne moins.",
        0x30 => "Le lanceur perd un quart des dégâts infligés.",
        0x31 => "Rend la cible confuse.",
        0x32 => "Monte l'attaque de deux crans.",
        0x33 => "Monte la défense de deux crans.",
        0x34 => "Monte la vitesse de deux crans.",
        0x35 => "Monte le spécial de deux crans.",
        0x38 => "Rend la moitié des PV, ou tout en dormant deux tours.",
        0x39 => "Copie l'adversaire : type, statistiques et attaques.",
        0x3A => "Baisse l'attaque adverse de deux crans.",
        0x3B => "Baisse la défense adverse de deux crans.",
        0x40 => "Divise par deux les dégâts spéciaux reçus.",
        0x41 => "Divise par deux les dégâts physiques reçus.",
        0x42 => "Empoisonne la cible.",
        0x43 => "Paralyse la cible.",
        0x44 => "33 % de chances de baisser l'attaque.",
        0x45 => "33 % de chances de baisser la défense.",
        0x46 => "33 % de chances de baisser la vitesse.",
        0x47 => "33 % de chances de baisser le spécial.",
        0x4C => "10 % de chances de rendre confus.",
        0x4D => "Frappe deux fois ; 20 % de chances d'empoisonner.",
        0x4F => "Crée un clone avec un quart de vos PV, qui encaisse à votre place.",
        0x50 => "Très puissante, mais oblige à se reposer au tour suivant.",
        0x51 => "L'attaque monte à chaque coup reçu ; ne s'arrête plus.",
        0x52 => "Copie une attaque de l'adversaire.",
        0x53 => "Lance une attaque au hasard.",
        0x54 => "Retire à la cible quelques PV à chaque tour, et vous les rend.",
        0x55 => "Ne fait rien du tout.",
        0x56 => "Bloque une attaque de la cible quelques tours.",
        _ => "",
    }
}

#[test]
fn levels_need_the_known_experience() {
    assert_eq!([0, 1, 2, 3, 4, 5].map(|c| exp_at(c, 100)), [1_000_000, 600_000, 1_640_000, 1_059_860, 800_000, 1_250_000]);
    assert_eq!((exp_at(3, 5), exp_at(3, 2)), (135, 9));
    assert_eq!(progress(3, 5, 150), Some((15, 44)));
    // Rigide : attaque plus haute, attaque spéciale plus basse.
    assert_eq!((leaning(3, 1), leaning(3, 4), leaning(3, 2), leaning(0, 1)), (1, -1, 0, 0));
    assert!(catch(true, true, 255, 1, 20, Some("Sommeil")) == 100 && catch(true, true, 3, 100, 100, None) == 1);
}
