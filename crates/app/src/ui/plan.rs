//! Rangement des réglages : quelle rubrique, quelle sous-rubrique, et quels
//! réglages n'ont pas d'effet pour l'instant.

use super::icon;
use super::menu::Page;
use emu_core::{Button, Kind, SettingDef, Settings, SystemInfo};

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

pub static BEZEL: Section = s(icon::FRAME, "Bordure", "Le cadre autour du jeu : coque de la console, télévision, ou votre propre image.", &["Bordure", "Bordure dessinée", "Bordure en fichier", "Lumière de la bordure", "Autour de l'image"]);
pub static FOLDERS: Section = s(icon::FOLDER, "Dossiers", "Où MultiEmuRust range les sauvegardes, les captures et les bios.", &["Dossiers"]);

/// Rubrique d'un nom gardé dans les rangements du joueur.
pub fn tab(id: &str) -> Page {
    match id {
        "mes" => Page::Mine, "image" => Page::Image, "son" => Page::Sound, "commandes" => Page::Controls, "vitesse" => Page::Speed,
        "sauvegardes" => Page::States, "compagnon" => Page::Second, _ => Page::Core,
    }
}
/// Bloc de l'accueil : icône, nom, à quoi il sert.
pub fn block(id: &str) -> (&'static str, &'static str, &'static str) {
    match id {
        "reprendre" => (icon::PLAY, "Dernière partie", "La grande carte, pour reprendre d'un appui."),
        "recents" => (icon::CLOCK, "Joués récemment", "Les parties d'avant, de la plus récente à la plus ancienne."),
        "favoris" => (icon::STAR, "Mes favoris", "Les jeux marqués d'une étoile. La rangée se cache tant qu'il n'y en a pas."),
        _ => (icon::PAD, "Mes consoles", "Une carte par console. On les déplace depuis l'accueil, avec X ou un appui long."),
    }
}
/// Un réglage retrouvé par son nom, où qu'il soit, et s'il appartient à une console.
pub fn find(key: &str) -> Option<(&'static SettingDef, bool)> {
    let own = || crate::game::systems().flat_map(|s| s.info.settings).find(|d| d.key == key).map(|d| (d, true));
    crate::options::OPTIONS.iter().find(|d| d.key == key).map(|d| (d, false)).or_else(own)
}

/// Ce qu'une rubrique montre tout de suite, puis ce qu'elle range derrière une ligne.
pub fn sections(p: Page) -> (&'static [&'static str], &'static [Section]) {
    static IMAGE: [Section; 2] = [
        s(icon::SUN, "Lumière et couleurs", "Pour une image plus claire, plus vive ou plus chaude, comme sur une télévision.", &["Couleurs"]),
        s(icon::FOCUS, "Position et bords", "Déplacer, agrandir, tourner l'image, ou cacher ses bords.", &["Position", "Bords coupés"]),
    ];
    static CONTROLS: [Section; 6] = [
        s(icon::PAD, "Boutons", "Quel bouton de votre manette joue quel bouton de la console.", &["Joueur 1, manette"]),
        s(icon::BOLT, "Raccourcis", "Menu, avance rapide, retour en arrière… sans quitter le jeu.", &["Raccourcis, manette"]),
        s(icon::FOCUS, "Stick et turbo", "Se diriger au stick, et la vitesse des boutons qui appuient tout seuls.", &["Manette"]),
        s(icon::SOUND, "Vibrations", "Quand la manette vibre, et avec quelle force.", &["Vibrations"]),
        s(icon::TABLET, "Écran tactile", "La manette dessinée sur le jeu.", &["Écran tactile"]),
        s(icon::KEYS, "Clavier et souris", "Les touches des deux joueurs et les raccourcis, si vous jouez au clavier.", &["Joueur 1, clavier", "Joueur 2, clavier", "Raccourcis, clavier", "Souris"]),
    ];
    static COMPANION: [Section; 5] = [
        s(icon::LIST, "Onglets", "Lesquels montrer. Un onglet sans rien à dire dans un jeu se cache déjà tout seul.", &["Onglets"]),
        s(icon::MAP, "Carte", "Son style, et ce qu'on y voit : personnages, objets, chiffres de la partie.", &["Carte"]),
        s(icon::SWORD, "Combats", "Ouvrir l'onglet Combat au bon moment, et donner des conseils.", &["Combats"]),
        s(icon::INFO, "Aides", "Proposer la bonne action, et trouver les vies ou l'énergie.", &["Aides"]),
        s(icon::BRUSH, "Présentation", "Taille du texte, luminosité, heure et couleurs du fond.", &["Allure"]),
    ];
    static GENERAL: [Section; 3] = [
        s(icon::BRUSH, "Apparence", "Couleur, thème et taille du texte de tous les menus.", &["Apparence"]),
        s(icon::HOME, "Accueil et liste des jeux", "Ce qui s'ouvre au lancement, et comment vos jeux sont présentés.", &["Accueil", "Mes jeux"]),
        s(icon::PLAY, "Pendant le jeu", "Messages, pause automatique, compteur d'images.", &["Pendant le jeu"]),
    ];
    match p {
        Page::Image => (&["Image"], &IMAGE),
        Page::Sound => (&["Son", "Rendu du son"], &[]),
        Page::Controls => (&[], &CONTROLS),
        Page::Second => (&["Écran"], &COMPANION),
        Page::Speed => (&["Vitesse", "Retour en arrière"], &[]),
        Page::States => (&["Reprise", "Emplacements", "Moments", "Secours"], &[]),
        Page::General => (&[], &GENERAL),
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

/// Chemin d'un réglage dans le menu, pour la recherche.
pub fn place(d: &SettingDef, core: bool) -> String {
    if core && d.group == LAYER {
        return "Compagnon › Ce jeu".into();
    }
    if core {
        return format!("Console › {}", super::words::group(d.group).0);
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

/// Le décor que dessine la carte : il se corrige jeu par jeu, dans le compagnon.
pub const LAYER: &str = "Carte automatique";

/// Ce qu'on sait de la console et du jeu qu'on règle.
#[derive(Clone, Copy, Default)]
pub struct Aim {
    pub system: Option<&'static SystemInfo>,
    /// Le jeu, ou un jeu de cette console, a une équipe et des combats qu'on sait lire.
    pub creatures: bool,
}

/// Vrai si ce réglage a un sens ici. Ce qui n'appartient qu'à certaines consoles
/// n'apparaît qu'une fois l'une d'elles choisie.
pub fn fits(key: &str, a: Aim) -> bool {
    if let Some(b) = button(key) {
        return a.system.map_or(matches!(b, Button::Up | Button::Down | Button::Left | Button::Right | Button::A | Button::B | Button::Start | Button::Select), |s| s.buttons.contains(&b));
    }
    match key {
        // Les autres coques ne montrent pas de manette.
        "bezel.pad" => a.system.is_none_or(|s| !matches!(s.id, "fds" | "sms" | "md")),
        "bezel.version" => a.system.is_some_and(|s| matches!(s.id, "nes" | "snes")),
        "input.rumble" => a.system.is_some_and(|s| matches!(s.id, "gb" | "gbc" | "gba")),
        "second.battle" | "second.hints" | "tab.team" | "tab.battle" | "tab.dex" => a.creatures,
        _ => true,
    }
}

/// Bouton de console que joue ce réglage.
pub fn button(key: &str) -> Option<Button> {
    let (family, b) = key.split_once('.')?;
    if !matches!(family, "pad" | "key" | "key2") {
        return None;
    }
    let b = b.strip_prefix("turbo_").unwrap_or(b);
    Button::ALL.into_iter().find(|x| format!("{x:?}").eq_ignore_ascii_case(b))
}

/// Nom du réglage, avec les mots de la console choisie.
pub fn title(d: &SettingDef, a: Aim) -> String {
    let name = super::words::name(d);
    let own = match (a.system.map_or("", |s| s.id), button(d.key)) {
        ("sms" | "gg", Some(Button::B)) => "Bouton 1",
        ("sms" | "gg", Some(Button::A)) => "Bouton 2",
        ("sms", Some(Button::Start)) => "Pause",
        ("md", Some(Button::Select)) => "Mode",
        _ => return name.into(),
    };
    if d.key.contains("turbo_") { format!("{own} turbo") } else { own.into() }
}

/// Faux quand un autre réglage le rend sans effet : le menu ne le montre pas.
pub fn useful(key: &str, s: &Settings) -> bool {
    let has = |k: &str| s.0.contains_key(k);
    let is = |k: &str, list: &[&str]| !has(k) || list.contains(&s.text(k));
    let on = |k: &str| !has(k) || s.bool(k);
    match key {
        "bezel.style" | "bezel.size" | "bezel.led" | "bezel.reflect" => is("bezel.mode", &["auto", "builtin"]),
        "bezel.shell" | "bezel.version" | "bezel.pad" => is("bezel.mode", &["auto", "builtin"]) && is("bezel.style", &["console"]),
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

    /// X et Y ne regardent que la Super Nintendo et la Mega Drive.
    #[test]
    fn a_console_only_sees_its_own() {
        let aim = |id: &str| Aim { system: crate::game::systems().find(|s| s.info.id == id).map(|s| s.info), creatures: false };
        for (id, x, l, c, select) in [("", false, false, false, true), ("snes", true, true, false, true), ("md", true, false, true, true), ("gba", false, true, false, true), ("nes", false, false, false, true), ("sms", false, false, false, false)] {
            let a = aim(id);
            assert_eq!(["pad.x", "pad.l", "key.c", "key2.select"].map(|k| fits(k, a)), [x, l, c, select], "{id}");
            assert_eq!(fits("pad.turbo_x", a), x);
            assert!(fits("audio.volume", a) && fits("hot.menu", a) && !fits("tab.dex", a));
        }
        let b = crate::options::OPTIONS.iter().find(|d| d.key == "pad.b").unwrap();
        assert_eq!((title(b, aim("sms")), title(b, aim("snes"))), ("Bouton 1".into(), "B".into()));
    }

    #[test]
    fn search_ignores_accents() {
        let d = crate::options::OPTIONS.iter().find(|d| d.key == "video.scale").unwrap();
        assert!(matches(d, "Image", "ECHELLE image"));
        assert!(!matches(d, "Image", "echelle vibration"));
    }
}
