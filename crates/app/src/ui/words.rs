//! Les mots des réglages : nom sans son unité, valeur telle qu'on la lit, et
//! une explication pour chacun. Les deux écrans les prennent ici.

use super::menu::readable;
use emu_core::{Kind, SettingDef, Settings};

/// « Volume (%) » : le nom d'un côté, l'unité de l'autre, à écrire avec la valeur.
pub fn name(d: &SettingDef) -> &'static str {
    split(d.label).0
}
fn split(label: &'static str) -> (&'static str, &'static str) {
    match label.strip_suffix(')').and_then(|l| l.rsplit_once(" (")) {
        Some((n, u @ ("%" | "×" | "ms" | "Mo" | "minutes" | "images" | "par seconde"))) => (n, u),
        _ => (label, ""),
    }
}

/// Un nombre avec son unité, ou le mot qui dit mieux ce qu'il fait.
pub fn number(d: &SettingDef, x: i64) -> String {
    match (d.key, x) {
        ("emu.backup", 0) => return "Jamais".into(),
        ("emu.run_ahead", 0) => return "Normale".into(),
        ("audio.balance" | "video.move_x" | "video.warmth" | "video.move_y", 0) => return "Au milieu".into(),
        ("audio.balance", _) => return if x < 0 { format!("Gauche {}", -x) } else { format!("Droite {x}") },
        ("video.move_x", _) => return if x < 0 { format!("Gauche {} %", -x) } else { format!("Droite {x} %") },
        ("video.move_y", _) => return if x < 0 { format!("Haut {} %", -x) } else { format!("Bas {x} %") },
        ("video.warmth", _) => return if x < 0 { format!("Froid {}", -x) } else { format!("Chaud {x}") },
        _ => {}
    }
    match split(d.label).1 {
        "" => x.to_string(),
        "×" => format!("×{x}"),
        "minutes" => format!("{x} min"),
        "images" => format!("{x} image{}", if x > 1 { "s" } else { "" }),
        "par seconde" => format!("{x} par s"),
        u => format!("{x} {u}"),
    }
}

/// Une valeur comme elle est écrite dans le menu.
pub fn spell(d: &SettingDef, s: &Settings) -> String {
    match d.kind {
        Kind::Bool(_) => if s.bool(d.key) { "Oui" } else { "Non" }.into(),
        Kind::Int { .. } => number(d, s.int(d.key)),
        Kind::Float { .. } => format!("{:.2}", s.float(d.key)),
        Kind::Choice(l) => l.iter().find(|c| c.0 == s.text(d.key)).map_or("", |c| c.1).into(),
        Kind::Bind(_) => readable(s.text(d.key)),
        Kind::Color(_) => s.text(d.key).into(),
        Kind::Path(_) => match s.text(d.key).rsplit(['/', '\\']).next() { Some("") | None => "Aucun".into(), Some(n) => n.into() },
    }
}

/// À quoi sert ce réglage. Jamais vide.
pub fn help(d: &SettingDef) -> String {
    let k = d.key;
    let after = k.split_once('.').map_or(k, |x| x.1);
    let own = match d.kind {
        Kind::Bind(_) if k.starts_with("hot.") => "Raccourci pendant le jeu. Choisissez cette ligne, puis appuyez sur le bouton voulu.",
        Kind::Bind(_) if after.starts_with("turbo_") => "Tant qu'on le tient, ce bouton appuie tout seul, très vite. Choisissez cette ligne, puis appuyez sur le bouton voulu.",
        Kind::Bind(_) => "Choisissez cette ligne, puis appuyez sur le bouton ou la touche qui jouera ce rôle.",
        _ if !d.help.is_empty() => d.help,
        _ if after == "vol_noise" => "Les bruits du jeu : explosions, vent, percussions.",
        _ if after.starts_with("vol_") => "Volume d'une seule voix de la puce sonore. À 0, elle se tait : utile pour écouter une musique sans ses bruitages.",
        _ if after == "show_sprites" => "Les personnages et les objets qui bougent. À laisser activé pour jouer ; le couper montre le décor seul.",
        _ if after.starts_with("show_") || after == "blending" || after == "mosaic" => "Une couche de l'image. À laisser activé pour jouer ; la couper montre ce qu'il y a derrière.",
        _ if after == "saturation" => "Force des couleurs. À 0, l'image est en noir et blanc.",
        _ if after == "palette" => "Les couleurs données à l'image des jeux de cette console.",
        _ if after == "tilt_force" || after == "lean_force" => "Plus haut, il suffit de pencher un peu.",
        _ if after == "crosshair" => "Montre où l'on vise.",
        _ if after == "multi" => "Pour jouer à trois ou quatre, dans les jeux qui le permettent.",
        _ if after == "aim_y" => "En pixels, si les tirs tombent trop haut ou trop bas.",
        _ if after == "pad2" => "Le modèle de manette branché pour le joueur 2.",
        _ if after.starts_with("crop_") => "Cache des bords où la console affichait parfois des saletés.",
        _ if after == "turbo" => "Le tir continue tant qu'on appuie.",
        _ if after == "filter" => "La puce adoucissait les aigus, plus ou moins selon la console.",
        _ if after == "smooth" => "Comment la console adoucissait ses sons.",
        _ => "",
    };
    let mut t = own.to_string();
    if d.restart {
        t += if t.is_empty() { "Prend effet au prochain lancement du jeu." } else { " Prend effet au prochain lancement du jeu." };
    }
    t
}

/// Les mots techniques qu'on pourrait chercher, pour les habitués d'autres émulateurs.
pub fn also(key: &str) -> &'static str {
    match key {
        "video.scale" => "mise à l'échelle échelle entière integer scale zoom",
        "video.aspect" => "proportions ratio aspect 4/3 16/9",
        "video.filter" => "filtrage filtre lissage bilinéaire",
        "video.vsync" => "synchronisation verticale vsync tearing",
        "video.gamma" => "gamma",
        "video.warmth" => "température lumière bleue nuit",
        "video.fps" => "fps ips compteur",
        "audio.mute" => "muet",
        "audio.mono" => "mono stéréo",
        "audio.latency" => "latence tampon buffer",
        "emu.run_ahead" => "réactivité run ahead latence retard",
        "emu.fast_toggle" => "bascule turbo",
        "emu.fast_speed" => "accélérer turbo",
        "emu.rewind" | "emu.rewind_step" | "emu.rewind_mb" => "rembobinage rembobiner reculer rewind",
        "emu.auto_state" | "emu.backup" | "emu.moments" | "emu.slot_auto" => "état sauvegarde automatique save state",
        "bezel.mode" | "bezel.file" => "bezel cadre overlay",
        "bezel.opacity" => "opacité transparence",
        "input.deadzone" => "zone morte deadzone",
        "input.stick_dpad" => "joystick analogique",
        "second.where" | "second.mode" => "second écran échanger deux écrans",
        "second.battle" | "second.hints" | "tab.dex" | "tab.battle" => "pokémon pokédex",
        "gba.map" | "md.map" | "snes.map" => "plan fond calque arrière-plan",
        "map.loot" => "objets cachés coffres pokémon trésors",
        "touch.controls" => "tactile manette virtuelle commandes à l'écran",
        _ => "",
    }
}

/// Ce que fait chaque choix, quand son nom ne suffit pas.
pub fn choice(key: &str, id: &str) -> &'static str {
    match (key, id) {
        ("video.scale", "fit") => "L'image est aussi grande que possible, sans rien couper ni déformer.",
        ("video.scale", "integer") => "Chaque pixel d'origine a exactement la même taille. L'image est très nette, mais un peu plus petite.",
        ("video.scale", "fill") => "L'image touche les quatre bords. Ce qui dépasse est coupé.",
        ("video.scale", "stretch") => "L'image prend tout l'écran, au prix d'une déformation.",
        ("video.aspect", "console") => "Comme sur la télévision ou l'écran de l'époque.",
        ("video.aspect", "pixel") => "Des pixels parfaitement carrés, même si la console les étirait.",
        ("video.aspect", "4:3") => "La forme des vieilles télévisions.",
        ("video.aspect", "16:9") => "La forme des écrans larges : les jeux paraissent étirés.",
        ("video.filter", "sharp") => "Des bords nets et des pixels tous de la même largeur.",
        ("video.filter", "nearest") => "Les pixels tels quels ; certains peuvent être plus larges que d'autres.",
        ("video.filter", "linear") => "Une image adoucie, un peu floue.",
        ("video.surround", "blur") => "L'image du jeu, agrandie et floue, éclaire les bords.",
        ("video.surround", "color") => "Une seule couleur autour de l'image.",
        ("shader.area", "auto") => "Reconnaît les shaders qui dessinent eux-mêmes une bordure.",
        ("shader.area", "image") => "Le shader ne touche que le jeu.",
        ("shader.area", "screen") => "Pour les shaders qui dessinent une télévision entière.",
        ("shader.area", "4:3") => "Le shader reçoit un cadre de vieille télévision.",
        ("bezel.mode", "auto") => "Votre image si le dossier « bezels » en contient une pour ce jeu ou sa console, sinon une bordure dessinée.",
        ("bezel.mode", "builtin") => "Une bordure dessinée par MultiRust, à régler plus bas.",
        ("bezel.mode", "file") => "Une image que vous choisissez.",
        ("bezel.mode", "none") => "Rien autour du jeu.",
        ("bezel.style", "console") => "Aux couleurs de la console d'origine.",
        ("bezel.fit", "height") => "La bordure remplit l'écran de haut en bas.",
        ("bezel.fit", "width") => "La bordure remplit l'écran de gauche à droite.",
        ("bezel.fit", "stretch") => "La bordure remplit tout l'écran, au prix d'une déformation.",
        ("second.where", "auto") => "Sur le second écran de la console portable, s'il y en a un.",
        ("second.where", "side") => "Sur le même écran, à côté du jeu.",
        ("second.where", "window") => "Dans une fenêtre à part.",
        ("second.where", "off") => "Le jeu seul, sans compagnon.",
        ("second.mode", "companion") => "Le jeu en haut, le compagnon en bas.",
        ("second.mode", "swap") => "Le jeu en bas, le compagnon en haut.",
        ("map.style", "glow") => "Des bords qui se dissolvent, un halo, et les découvertes qui s'allument.",
        ("map.style", "paper") => "La même chose, à l'encre sur du papier ancien.",
        ("map.style", "plain") => "La carte seule, sans effet.",
        ("map.loot", "all") => "Tout ce qui se ramasse, même les objets cachés. Montre donc des surprises.",
        ("map.loot", "seen") => "Seulement ce qu'on voit dans le jeu.",
        ("map.loot", "none") => "La carte sans aucun repère d'objet.",
        ("map.zoom", "fit") => "Toute la carte d'un coup.",
        ("ui.color", "auto") => "Chaque console a sa couleur.",
        ("ui.theme", "black") => "Économise la batterie sur un écran OLED.",
        ("touch.controls", "auto") => "Seulement tant qu'on joue au doigt.",
        ("touch.controls", "on") => "Même avec une manette.",
        ("gb.model", "dmg") => "La première, en quatre teintes.",
        ("gb.model", "cgb") => "Colorise aussi les jeux de la première Game Boy.",
        ("gb.model" | "gba.save" | "gba.rtc" | "nes.region" | "snes.region" | "md.region" | "sms.region" | "md.pad1" | "md.tap" | "nes.control" | "snes.port1" | "snes.port2" | "gba.map" | "md.map" | "snes.map" | "nes.disk", "auto") => "MultiRust choisit selon le jeu. Convient presque toujours.",
        ("md.map" | "snes.map", "1") => "Le plus souvent, le sol et les murs.",
        ("md.map" | "snes.map", "2") => "Le plus souvent, ce qu'on voit au loin : ciel, montagnes.",
        ("snes.map", "3") => "Le plus souvent, les textes et les compteurs.",
        ("gba.map", "1" | "2" | "3" | "4") => "Chaque jeu les range à sa façon : essayez-les l'un après l'autre.",
        ("snes.smooth", "gauss") => "Le son de la vraie console, un peu étouffé.",
        ("snes.smooth", "linear") => "Des aigus plus présents.",
        ("snes.smooth", "off") => "Le plus clair, mais il peut grésiller.",
        ("gba.sound", "console") => "Avec le grésillement de la vraie console.",
        ("gba.sound", "smooth") => "Un son plus propre que sur la vraie console.",
        ("md.filter", "model1") => "Le son le plus rond.",
        ("md.filter", "model2") => "Un peu plus clair.",
        ("md.filter", "off") => "Tous les aigus.",
        _ => "",
    }
}

/// Nom et explication d'un groupe de réglages propre à une console : il voisine
/// avec les réglages communs, il ne doit pas porter le même nom.
pub fn group(g: &'static str) -> (&'static str, &'static str) {
    match g {
        "Couleurs" => ("Couleurs de la console", "La palette et le rendu de l'écran d'origine."),
        "Couleurs des sprites" => ("Couleurs des personnages", "Une palette à part pour ce qui bouge, dans les jeux Game Boy."),
        "Affichage" => ("Défauts d'époque", "Clignotements et bords de l'image d'origine : à garder ou à corriger."),
        "Calques" => ("Couches de l'image", "Montre ou cache le décor et les personnages. Tout est activé pour jouer."),
        "Son" => ("Son de la console", "Le rendu de la puce sonore d'origine."),
        "Volumes" => ("Volume de chaque voix", "Baisse ou coupe une voix de la musique."),
        "Commandes" => ("Accessoires et capteurs", "Manettes, pistolets, souris et capteurs que la console acceptait."),
        "Console" => ("Matériel", ""),
        "Carte automatique" => ("Décor de la carte", "À changer si la carte dessine le ciel ou des textes au lieu du niveau."),
        g => (g, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_is_explained() {
        let cores = crate::game::systems().flat_map(|s| s.info.settings);
        for d in crate::options::OPTIONS.iter().chain(cores) {
            assert!(!help(d).is_empty(), "{} n'est pas expliqué", d.key);
            assert!(!name(d).ends_with(" (%)"), "{}", d.key);
        }
    }

    #[test]
    fn numbers_carry_their_unit() {
        let d = |k: &str| crate::options::OPTIONS.iter().find(|d| d.key == k).unwrap();
        assert_eq!(number(d("audio.volume"), 80), "80 %");
        assert_eq!(number(d("emu.fast_speed"), 4), "×4");
        assert_eq!(number(d("emu.backup"), 0), "Jamais");
        assert_eq!(number(d("audio.balance"), -20), "Gauche 20");
        assert_eq!(name(d("audio.volume")), "Volume général");
    }
}
