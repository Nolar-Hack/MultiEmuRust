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
        (k, _) if k.contains(".vol_") => return format!("{x} %"),
        ("emu.run_ahead", 0) => return "Normal".into(),
        ("video.warmth", 0) => return "Neutre".into(),
        ("audio.balance" | "video.move_x" | "video.move_y", 0) => return "Au milieu".into(),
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

/// Ce qu'il faut savoir de plus que son nom. Vide quand le nom dit tout.
pub fn help(d: &SettingDef) -> String {
    let mut t = match d.kind {
        Kind::Bind(_) if d.key.contains(".turbo_") => "Garder ce bouton appuyé fait des appuis très rapides.",
        Kind::Bind(_) => "Choisissez la ligne, puis appuyez sur le bouton voulu.",
        _ => d.help,
    }.to_string();
    if d.restart {
        if !t.is_empty() { t.push(' ') }
        t += "Prend effet au prochain lancement du jeu.";
    }
    t
}

/// Les mots techniques qu'on pourrait chercher, pour les habitués d'autres émulateurs.
pub fn also(key: &str) -> &'static str {
    match key {
        "shader.enabled" | "shader.preset" | "shader.area" => "shader filtre crt lcd scanline",
        "video.scale" => "mise à l'échelle échelle entière integer scale zoom",
        "ps1.scale" | "n64.scale" | "psp.scale" => "finesse netteté définition upscaling pixels x2 x3 x4",
        "home.view" => "tuiles liste jaquettes grille disposition",
        "home.sort" => "trier tri classer classement",
        "home.single" => "doublons région version europe usa japon",
        "psp.surface" => "filtre textures flou bilinéaire",
        "psp.confirm" => "croix rond valider",
        "video.aspect" => "forme proportions ratio aspect 4/3 16/9",
        "video.filter" => "netteté filtrage filtre lissage bilinéaire",
        "video.vsync" => "synchronisation verticale vsync tearing",
        k if k.ends_with(".sprite_limit") => "sprites limite clignotement flicker",
        k if k.ends_with(".ghosting") => "rémanence ghosting",
        k if k.contains(".vol_") => "volume voix canal puce",
        k if k.contains(".show_") => "calque couche sprites plan fond layer",
        "gb.palette" | "nes.palette" => "palette",
        k if k.ends_with(".region") => "région pal ntsc hz",
        "snes.overclock" | "gba.fast_rom" => "overclock super fx sa-1 vitesse",
        "video.saturation" => "saturation",
        "audio.balance" => "balance",
        "video.gamma" => "gamma",
        "video.warmth" => "température lumière bleue nuit",
        "video.fps" => "fps ips compteur",
        "audio.mute" => "muet",
        "audio.mono" => "mono stéréo",
        "audio.latency" => "latence tampon buffer",
        "emu.run_ahead" => "réactivité run ahead latence retard",
        "emu.power" => "eco balanced performance batterie ventilateur consommation",
        "emu.fast_toggle" => "bascule turbo",
        "emu.fast_speed" => "accélérer turbo",
        "emu.rewind" | "emu.rewind_step" | "emu.rewind_mb" => "rembobinage rembobiner reculer rewind",
        "emu.auto_state" | "emu.backup" | "emu.moments" | "emu.slot_auto" => "état sauvegarde automatique save state",
        "emu.clip" => "film enregistrer vidéo replay capture partager",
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

/// Ce que fait un choix, quand son nom ne suffit pas.
pub fn choice(key: &str, id: &str) -> &'static str {
    match (key, id) {
        ("ps1.scale" | "n64.scale" | "psp.scale", "auto") => "La plus nette qui ne ralentit pas le jeu.",
        ("ps1.scale" | "n64.scale" | "psp.scale", "1") => "Comme sur la vraie console. Le plus léger.",
        ("ps1.scale" | "n64.scale" | "psp.scale", "4") => "Le plus net, mais le plus lourd.",
        ("video.scale", "fit") => "On voit toute l'image.",
        ("video.scale", "integer") => "Tous les pixels ont la même taille. L'image est un peu plus petite.",
        ("video.scale", "fill") => "Pas de bandes noires, mais le haut et le bas du jeu sont coupés.",
        ("video.scale", "stretch") => "Pas de bandes noires, mais tout paraît plus large.",
        ("video.aspect", "console") => "Le même format que sur la vraie console.",
        ("video.aspect", "pixel") => "Sans l'étirement que faisaient les télévisions.",
        ("video.aspect", "4:3") => "Presque carré.",
        ("video.aspect", "16:9") => "Remplit mieux un écran large, mais les personnages paraissent plus larges.",
        ("video.filter", "sharp") => "Pixels nets et réguliers.",
        ("video.filter", "nearest") => "Pixels bruts, parfois de tailles un peu différentes.",
        ("video.filter", "linear") => "Pixels adoucis, image un peu floue.",
        ("shader.area", "auto") => "MultiEmuRust choisit selon l'effet.",
        ("shader.area", "screen") => "Pour les effets qui dessinent aussi une télévision autour.",
        ("bezel.mode", "auto") => "Votre image s'il y en a une pour ce jeu, sinon la console dessinée.",
        ("bezel.mode", "file") => "Un fichier que vous choisissez.",
        ("bezel.version", "auto") => "Modèle japonais pour les jeux japonais.",
        ("second.where", "auto") => "Sur l'écran du bas de la console.",
        ("second.where", "side") => "Sur le même écran que le jeu.",
        ("second.where", "off") => "Pas de compagnon.",
        ("map.style", "glow") => "Bords lumineux.",
        ("map.style", "paper") => "Comme une vieille carte au trésor.",
        ("map.style", "plain") => "Sans effet.",
        ("map.loot", "all") => "Attention, cela dévoile les secrets du jeu.",
        ("ui.color", "auto") => "Celle du thème, ou celle de la console.",
        ("ui.theme", "black") => "Consomme moins sur un écran OLED.",
        ("touch.controls", "auto") => "Affichés seulement s'il n'y a ni boutons ni manette.",
        ("gb.model", "cgb") => "Met aussi des couleurs aux anciens jeux.",
        ("md.tap", "team") => "Pour la plupart des jeux.",
        ("md.tap", "four") => "Pour les jeux Electronic Arts.",
        ("snes.smooth", "gauss") => "Un peu étouffé.",
        ("snes.smooth", "linear") => "Plus d'aigus.",
        ("snes.smooth", "off") => "Le plus clair, mais il peut grésiller.",
        ("gba.sound", "console") => "Grésille un peu, comme la vraie.",
        ("md.filter", "model1") => "Le plus étouffé.",
        ("md.filter", "off") => "Le plus clair.",
        ("n64.power", "strong") => "Moins de ralentissements, mais certains jeux peuvent avoir des bugs.",
        ("n64.power", "light") => "Si un jeu ne tourne pas assez vite sur votre appareil.",
        ("n64.plug", "auto") => "Carte mémoire si le jeu en a besoin pour sauvegarder, sinon vibrations.",
        ("n64.cross", "auto") => "Remplace le stick tant que vous n'y touchez pas.",
        ("psp.surface", "origin") => "Chaque jeu choisit, comme sur la vraie console.",
        ("psp.surface", "blocky") => "Décors en 3D plus nets, mais plus pixelisés.",
        ("psp.cross", "stick") => "Pour les jeux qui ne se jouent qu'au stick.",
        ("psp.confirm", "circle") => "Comme sur les PSP japonaises. Certains jeux gardent leur choix.",
        ("ps1.pad", "digital") => "Pour les premiers jeux, s'ils ne réagissent pas à l'autre.",
        ("ps1.sticks", "auto") => "Le jeu les active lui-même.",
        ("md.map" | "snes.map", "1") => "Souvent le sol et les murs.",
        ("md.map" | "snes.map", "2") => "Souvent le ciel et les montagnes.",
        ("snes.map", "3") => "Souvent les textes et les compteurs.",
        (_, "auto") => "Conseillé.",
        _ => "",
    }
}

/// Nom et explication d'un groupe de réglages propre à une console : il voisine
/// avec les réglages communs, il ne doit pas porter le même nom.
pub fn group(g: &'static str) -> (&'static str, &'static str) {
    match g {
        "Couleurs" => ("Couleurs de la console", ""),
        "Couleurs des sprites" => ("Couleurs des personnages", ""),
        "Affichage" => ("Clignotement et bords", ""),
        "Calques" => ("Cacher des éléments", "Par exemple cacher le score pour une belle capture d'écran."),
        "Son" => ("Son de la console", ""),
        "Volumes" => ("Volume des instruments", "Baisser ou couper un instrument de la musique."),
        "Commandes" => ("Accessoires", "Pistolet, souris, manettes en plus…"),
        "Console" => ("La console", ""),
        "Finesse" => ("Netteté de l'image", ""),
        "Carte automatique" => ("Carte du compagnon", ""),
        g => (g, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_read_at_a_glance() {
        let cores = crate::game::systems().flat_map(|s| s.info.settings);
        for d in crate::options::OPTIONS.iter().chain(cores) {
            // Une ligne se lit d'un coup d'œil : rien pour remplir, rien de trop long.
            assert!(d.help.chars().count() <= 85, "{} : explication trop longue", d.key);
            assert!(name(d).chars().count() <= 42, "{} : nom trop long", d.key);
            assert_ne!(d.help, d.label, "{}", d.key);
            if let Kind::Choice(l) = d.kind { for c in l { assert!(choice(d.key, c.0).chars().count() <= 75, "{} {} : trop long", d.key, c.0) } }
            // Les mots d'ingénieur restent dans la recherche, pas à l'écran.
            let text = format!("{} {}", d.label, help(d)).to_lowercase();
            for w in ["sprite", "calque", "rémanence", "palette", "carré 1", "onde", "pcm", "psg", "convertisseur", "couche", "échantillon"] {
                assert!(!text.split(|c: char| !c.is_alphanumeric() && c != ' ').any(|part| format!(" {part} ").contains(&format!(" {w} "))), "« {w} » dans {}", d.key);
            }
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
        assert_eq!(name(d("audio.volume")), "Volume");
    }
}
