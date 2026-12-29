//! Rangement des réglages : quelle rubrique, quelle sous-rubrique, et quels
//! réglages n'ont pas d'effet pour l'instant.

use super::icon;
use super::menu::Page;
use emu_core::{Kind, SettingDef, Settings};

/// Ligne d'une rubrique qui ouvre une liste de réglages.
pub struct Section {
    pub icon: &'static str,
    pub name: &'static str,
    /// À quoi elle sert, en une phrase.
    pub help: &'static str,
    /// Groupes de réglages montrés, dans l'ordre.
    pub groups: &'static [&'static str],
}

const fn s(icon: &'static str, name: &'static str, help: &'static str, groups: &'static [&'static str]) -> Section {
    Section { icon, name, help, groups }
}

pub static BEZEL: Section = s(icon::FRAME, "Bordure", "Le cadre autour du jeu : coque de la console, télévision, ou votre propre image.", &["Bordure", "Bordure dessinée", "Bordure en fichier", "Autour de l'image"]);
pub static FOLDERS: Section = s(icon::FOLDER, "Dossiers", "Où MultiRust range les sauvegardes, les captures et les bios.", &["Dossiers"]);

/// Ce qu'une rubrique montre tout de suite, puis ce qu'elle range derrière une ligne.
pub fn sections(p: Page) -> (&'static [&'static str], &'static [Section]) {
    static IMAGE: [Section; 2] = [
        s(icon::SUN, "Lumière et couleurs", "Luminosité, contraste et teinte de l'image, comme sur une télévision.", &["Couleurs"]),
        s(icon::FOCUS, "Position et bords", "Déplacer, agrandir, tourner l'image, ou cacher ses bords.", &["Position", "Bords coupés"]),
    ];
    static CONTROLS: [Section; 5] = [
        s(icon::PAD, "Boutons de la manette", "Quel bouton de votre manette joue quel bouton de la console.", &["Joueur 1, manette"]),
        s(icon::BOLT, "Raccourcis de la manette", "Menu, avance rapide, retour en arrière… sans quitter le jeu.", &["Raccourcis, manette"]),
        s(icon::KEYS, "Clavier du joueur 1", "Les touches du premier joueur, si vous jouez au clavier.", &["Joueur 1, clavier"]),
        s(icon::KEYS, "Clavier du joueur 2", "Les touches du second joueur sur le même clavier.", &["Joueur 2, clavier"]),
        s(icon::BOLT, "Raccourcis du clavier", "Menu, avance rapide, sauvegarde… au clavier.", &["Raccourcis, clavier"]),
    ];
    static COMPANION: [Section; 5] = [
        s(icon::LIST, "Onglets", "Lesquels montrer. Un onglet sans rien à dire dans un jeu se cache déjà tout seul.", &["Onglets"]),
        s(icon::BOLT, "Ce qu'il fait tout seul", "Suivre un combat, proposer une action, deviner les vies et l'énergie.", &["Tout seul"]),
        s(icon::INFO, "Aides pendant le jeu", "Conseils et boutons à portée de main.", &["Aides"]),
        s(icon::MAP, "Carte", "Son allure, et ce qu'elle montre.", &["Carte"]),
        s(icon::BRUSH, "Allure", "Taille du texte, lumière, heure et ambiance.", &["Allure"]),
    ];
    match p {
        Page::Image => (&["Image"], &IMAGE),
        Page::Sound => (&["Son", "Rendu du son"], &[]),
        Page::Controls => (&["Manette", "Vibrations", "Écran tactile"], &CONTROLS),
        Page::Second => (&["Écran"], &COMPANION),
        Page::Core => (&["Vitesse", "Retour en arrière"], &[]),
        Page::States => (&["Reprise", "Emplacements", "Moments", "Secours"], &[]),
        Page::General => (&["Apparence", "Pendant le jeu"], &[]),
        _ => (&[], &[]),
    }
}

/// Icône d'un groupe de réglages propre à une console.
pub fn core_icon(group: &str) -> &'static str {
    match group {
        "Couleurs" | "Couleurs des sprites" => icon::SUN,
        "Affichage" => icon::SCREEN,
        "Calques" => icon::STATES,
        "Son" => icon::SOUND,
        "Volumes" => icon::SLIDERS,
        "Commandes" => icon::PAD,
        "Carte automatique" => icon::MAP,
        _ => icon::CHIP,
    }
}

/// Groupes d'une console, toujours dans le même ordre d'une console à l'autre.
pub fn core_groups(defs: &[SettingDef]) -> Vec<&'static str> {
    const ORDER: [&str; 9] = ["Console", "Commandes", "Couleurs", "Couleurs des sprites", "Affichage", "Calques", "Son", "Volumes", "Carte automatique"];
    let mut seen: Vec<&'static str> = vec![];
    defs.iter().for_each(|d| if !seen.contains(&d.group) { seen.push(d.group) });
    seen.sort_by_key(|g| ORDER.iter().position(|o| o == g).unwrap_or(ORDER.len()));
    seen
}

/// La seule rubrique où ce groupe d'une console se trouve.
pub fn home(group: &str) -> &'static str {
    match group {
        "Couleurs" | "Couleurs des sprites" | "Affichage" | "Calques" => "Image",
        "Son" | "Volumes" => "Son",
        "Commandes" => "Commandes",
        "Carte automatique" => "Compagnon",
        _ => "Console",
    }
}

/// Chemin d'un réglage dans le menu, pour la recherche.
pub fn place(d: &SettingDef, core: bool) -> String {
    if core {
        return format!("{} › {}", home(d.group), super::words::group(d.group).0);
    }
    if d.group == "Shader" {
        return "Image › Shader".into();
    }
    if BEZEL.groups.contains(&d.group) {
        return "Image › Bordure".into();
    }
    if FOLDERS.groups.contains(&d.group) {
        return "Général › Dossiers".into();
    }
    for (p, _, name) in super::menu::PAGES {
        let (front, inside) = sections(p);
        if front.contains(&d.group) {
            return if d.group == name { name.into() } else { format!("{name} › {}", d.group) };
        }
        if let Some(s) = inside.iter().find(|s| s.groups.contains(&d.group)) {
            return format!("{name} › {}", s.name);
        }
    }
    d.group.into()
}

/// Faux quand un autre réglage le rend sans effet : le menu ne le montre pas.
pub fn useful(key: &str, s: &Settings) -> bool {
    let has = |k: &str| s.0.contains_key(k);
    let is = |k: &str, list: &[&str]| !has(k) || list.contains(&s.text(k));
    let on = |k: &str| !has(k) || s.bool(k);
    match key {
        "bezel.style" | "bezel.size" | "bezel.led" => is("bezel.mode", &["auto", "builtin"]),
        "bezel.color" => is("bezel.mode", &["auto", "builtin"]) && is("bezel.style", &["color"]),
        "bezel.file" => is("bezel.mode", &["file"]),
        "bezel.fit" => is("bezel.mode", &["auto", "file"]),
        "bezel.opacity" | "bezel.brightness" => !is("bezel.mode", &["none"]),
        "emu.moments_place" | "emu.moments_life" | "emu.moments_every" | "emu.moments_keep" => on("emu.moments"),
        "second.first" => !is("second.where", &["off"]),
        "video.surround_light" => is("video.surround", &["blur"]),
        "video.background" => is("video.surround", &["color"]),
        "video.filter" => !on("shader.enabled") || !has("shader.preset") || s.text("shader.preset").is_empty(),
        "shader.area" => on("shader.enabled") && !s.text("shader.preset").is_empty(),
        "audio.balance" => !s.bool("audio.mono"),
        "emu.rewind_step" | "emu.rewind_mb" => on("emu.rewind"),
        "second.width" => is("second.where", &["side"]),
        "second.mode" => is("second.where", &["auto"]),
        "second.light" => is("second.where", &["auto", "window"]),
        "second.scale" => !is("second.where", &["off"]),
        "touch.size" | "touch.opacity" => !is("touch.controls", &["off"]),
        "gb.color0" | "gb.color1" | "gb.color2" | "gb.color3" => is("gb.palette", &["custom"]),
        k if k.starts_with("gb.obj") => on("gb.sprite_colors"),
        "gb.tilt_force" => !is("gb.tilt", &["off"]),
        "nes.saturation" | "nes.hue" => is("nes.palette", &["composite"]),
        "nes.aim_x" | "nes.aim_y" => is("nes.control", &["auto", "zapper"]),
        "nes.crosshair" => is("nes.control", &["auto", "zapper"]),
        "sms.aim_x" | "sms.aim_y" | "sms.crosshair" => is("sms.control", &["auto", "phaser"]),
        "sms.vol_fm" | "sms.vol_fm_drums" => is("sms.fm", &["auto", "on"]),
        "snes.turbo" | "snes.crosshair" => is("snes.port2", &["auto", "scope"]),
        _ => true,
    }
}

/// Réglage sans objet sur cet appareil.
pub fn absent(d: &SettingDef) -> bool {
    // Android ne donne pas de vrai chemin vers un dossier choisi.
    cfg!(target_os = "android") && (matches!(d.kind, Kind::Path(["/"])) || matches!(d.key, "video.fullscreen" | "input.hide_cursor"))
}

/// Minuscules sans accents : « echelle » trouve « Échelle ».
pub fn plain(t: &str) -> String {
    t.to_lowercase().chars().map(|c| match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        '’' => '\'',
        c => c,
    }).collect()
}

/// Vrai si chaque mot cherché se trouve dans le nom, l'aide, le chemin ou les choix.
pub fn matches(d: &SettingDef, place: &str, query: &str) -> bool {
    let mut text = format!("{} {} {} {place}", d.label, super::words::help(d), super::words::also(d.key));
    if let Kind::Choice(list) = d.kind {
        list.iter().for_each(|c| { text.push(' '); text.push_str(c.1); });
    }
    let text = plain(&text);
    plain(query).split_whitespace().all(|w| text.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un réglage oublié ici n'apparaîtrait nulle part.
    #[test]
    fn every_setting_has_a_place() {
        for d in crate::options::OPTIONS {
            let p = place(d, false);
            assert!(p != d.group || super::super::menu::PAGES.iter().any(|x| x.2 == p), "{} n'est rangé nulle part", d.key);
        }
    }

    #[test]
    fn search_ignores_accents() {
        let d = crate::options::OPTIONS.iter().find(|d| d.key == "video.scale").unwrap();
        assert!(matches(d, "Image", "ECHELLE image"));
        assert!(!matches(d, "Image", "echelle vibration"));
    }
}
