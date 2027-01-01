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

pub static BEZEL: Section = s(icon::FRAME, "Bordure", "", &["Bordure", "Bordure dessinée", "Bordure en fichier", "Lumière de la bordure", "Autour de l'image"]);
pub static FOLDERS: Section = s(icon::FOLDER, "Dossiers", "", &["Dossiers"]);

/// Rubrique d'un nom gardé dans les rangements du joueur.
pub fn tab(id: &str) -> Page {
    match id {
        "mes" => Page::Mine, "image" => Page::Image, "son" => Page::Sound, "commandes" => Page::Controls, "partie" => Page::Party,
        "compagnon" => Page::Second, _ => Page::Core,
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

/// Un onglet : l'utile d'abord, puis quelques pages dont le nom dit ce qu'on y trouve.
#[derive(Default)]
pub struct Sheet {
    /// Réglages montrés d'emblée, par leur nom.
    pub front: &'static [&'static str],
    pub links: &'static [Section],
}

pub fn sheet(p: Page) -> Sheet {
    static IMAGE: [Section; 2] = [
        s(icon::SUN, "Couleurs", "Luminosité, contraste, couleurs plus vives ou plus chaudes.", &["Couleurs"]),
        s(icon::SCREEN, "Zoom, position et bords", "Zoomer, déplacer ou tourner l'image, couper un bord abîmé.", &["Position", "Bords coupés"]),
    ];
    static CONTROLS: [Section; 4] = [
        s(icon::PAD, "Boutons du jeu", "", &["Joueur 1, manette"]),
        s(icon::BOLT, "Raccourcis", "Un bouton pour le menu, l'avance rapide, la sauvegarde…", &["Raccourcis, manette"]),
        s(icon::SLIDERS, "Stick, vibrations et écran tactile", "", &["Manette", "Vibrations", "Écran tactile"]),
        s(icon::KEYS, "Clavier et souris", "", &["Joueur 1, clavier", "Joueur 2, clavier", "Raccourcis, clavier", "Souris"]),
    ];
    static PARTY: [Section; 3] = [
        s(icon::STATES, "Sauvegardes automatiques", "", &["Reprise", "Moments", "Emplacements", "Secours"]),
        s(icon::BOLT, "Vitesse", "Avance rapide, ralenti.", &["Vitesse"]),
        s(icon::CLOCK, "Retour en arrière", "Rejouer les dernières secondes après une erreur.", &["Retour en arrière"]),
    ];
    static COMPANION: [Section; 4] = [
        s(icon::LIST, "Onglets à montrer", "Un onglet inutile dans un jeu se cache déjà tout seul.", &["Onglets"]),
        s(icon::MAP, "Carte", "", &["Carte"]),
        s(icon::SWORD, "Combats", "", &["Combats"]),
        s(icon::SLIDERS, "Écran, texte et suggestions", "", &["Écran", "Allure", "Aides"]),
    ];
    static LOOK: [Section; 1] = [s(icon::PAD, "Pendant le jeu", "Messages, compteur d'images, plein écran.", &["Pendant le jeu"])];
    static FRONT: [Section; 1] = [s(icon::PAD, "Liste des jeux", "Affichage, ordre, doublons.", &["Mes jeux"])];
    match p {
        Page::Image => Sheet { front: &["video.scale", "video.aspect", "video.filter"], links: &IMAGE },
        Page::Sound => Sheet { front: &["audio.volume", "audio.mute", "audio.mono", "audio.balance", "audio.lowpass", "audio.latency", "audio.fast_mute"], ..Default::default() },
        Page::Controls => Sheet { links: &CONTROLS, ..Default::default() },
        Page::Party => Sheet { front: &["emu.auto_state", "emu.clip", "emu.power"], links: &PARTY },
        Page::Second => Sheet { front: &["second.where", "second.mode"], links: &COMPANION },
        Page::Look => Sheet { front: &["ui.lang", "ui.theme", "ui.color", "ui.scale", "ui.motion"], links: &LOOK },
        Page::Front => Sheet { front: &["home.start", "home.view", "home.cards", "home.glow", "home.clock", "home.update"], links: &FRONT },
        _ => Sheet::default(),
    }
}
/// Résolution des consoles en 3D : montrée dans « Image » aussi.
pub const FINE: [&str; 3] = ["ps1.scale", "n64.scale", "psp.scale"];
pub fn fine() -> impl Iterator<Item = &'static SettingDef> {
    FINE.iter().filter_map(|k| crate::game::systems().flat_map(|s| s.info.settings).find(|d| d.key == *k))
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
    if FINE.contains(&d.key) {
        return "Image".into();
    }
    if core {
        return format!("Console › {}", super::words::group(d.group).0);
    }
    if d.group == "Shader" {
        return "Image › Effet d'écran".into();
    }
    if BEZEL.groups.contains(&d.group) {
        return "Image › Bordure".into();
    }
    if FOLDERS.groups.contains(&d.group) {
        return "Outils › Dossiers".into();
    }
    for (p, _, name) in super::menu::PAGES {
        let t = sheet(p);
        if t.front.contains(&d.key) {
            return name.into();
        }
        if let Some(s) = t.links.iter().find(|s| s.groups.contains(&d.group)) {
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
        "input.rumble" => a.system.is_some_and(|s| matches!(s.id, "gb" | "gbc" | "gba" | "psx" | "n64")),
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
    // Depuis « Tous les jeux », il faut dire de quelle console.
    if a.system.is_none() && let Some(i) = FINE.iter().position(|k| *k == d.key) {
        return format!("Résolution {}", ["PlayStation", "Nintendo 64", "PSP"][i]);
    }
    let own = match (a.system.map_or("", |s| s.id), button(d.key)) {
        ("sms" | "gg", Some(Button::B)) => "Bouton 1",
        ("sms" | "gg", Some(Button::A)) => "Bouton 2",
        ("sms", Some(Button::Start)) => "Pause",
        ("md", Some(Button::Select)) => "Mode",
        ("n64", Some(b @ (Button::L2 | Button::R2 | Button::R3 | Button::X | Button::Y))) => crate::keys::label(b, "n64"),
        ("psx", Some(b @ (Button::A | Button::B | Button::X | Button::Y | Button::L | Button::R))) => crate::keys::label(b, "psx"),
        ("psp", Some(b @ (Button::A | Button::B | Button::X | Button::Y))) => crate::keys::label(b, "psp"),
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
        "home.size" | "home.names" => is("home.view", &["covers"]),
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
    if d.key == "emu.power" { return !crate::options::PROFILES.load(std::sync::atomic::Ordering::Relaxed) }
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
    // On cherche dans la langue affichée, et dans l'autre aussi.
    for t in [d.label, d.group, &super::words::help(d)] { text.push(' '); text.push_str(&crate::lang::tr(t)); }
    if let Kind::Choice(list) = d.kind {
        list.iter().for_each(|c| { text.push(' '); text.push_str(&crate::lang::tr(c.1)); });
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
        // Et un nom mal écrit laisserait un trou.
        for (p, _, name) in super::super::menu::PAGES {
            let t = sheet(p);
            for k in t.front { assert!(crate::options::OPTIONS.iter().any(|d| d.key == *k), "{k}") }
            for g in t.links.iter().flat_map(|s| s.groups) { assert!(crate::options::OPTIONS.iter().any(|d| d.group == *g), "{g}") }
            // Un onglet se lit d'un coup d'œil.
            assert!(t.front.len() + t.links.len() <= 7, "{name}");
        }
    }

    /// X et Y ne regardent que la Super Nintendo et la Mega Drive.
    #[test]
    fn a_console_only_sees_its_own() {
        let aim = |id: &str| Aim { system: crate::game::systems().find(|s| s.info.id == id).map(|s| s.info), creatures: false };
        for (id, x, l, c, select) in [("", false, false, false, true), ("snes", true, true, false, true), ("md", true, false, true, true), ("gba", false, true, false, true), ("nes", false, false, false, true), ("sms", false, false, false, false), ("psx", true, true, false, true), ("n64", true, true, false, false)] {
            let a = aim(id);
            assert_eq!(["pad.x", "pad.l", "key.c", "key2.select"].map(|k| fits(k, a)), [x, l, c, select], "{id}");
            assert_eq!(fits("pad.turbo_x", a), x);
            assert!(fits("audio.volume", a) && fits("hot.menu", a) && !fits("tab.dex", a));
        }
        let b = crate::options::OPTIONS.iter().find(|d| d.key == "pad.b").unwrap();
        assert_eq!((title(b, aim("sms")), title(b, aim("snes"))), ("Bouton 1".into(), "B".into()));
        assert_eq!((title(b, aim("psx")), fits("pad.l2", aim("psx")), fits("pad.l2", aim("snes"))), ("Croix".into(), true, false));
    }

    #[test]
    fn search_ignores_accents() {
        let d = crate::options::OPTIONS.iter().find(|d| d.key == "video.scale").unwrap();
        assert!(matches(d, "Image", "ECHELLE image"));
        assert!(!matches(d, "Image", "echelle vibration"));
    }
}
