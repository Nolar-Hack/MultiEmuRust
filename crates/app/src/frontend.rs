//! Fichiers de consoles pour Cocoon et Daijishō : un par console, avec une
//! entrée par façon de jouer, et une de plus par profil enregistré.

/// Fichier, console, nom affiché, identifiant du dossier de jeux, extensions, sur télévision.
const PLATFORMS: &[(&str, &str, &str, bool)] = &[
    ("gb", "Game Boy", "gb|gbc|zip", false),
    ("gbc", "Game Boy Color", "gb|gbc|zip", false),
    ("gba", "Game Boy Advance", "gba|agb|zip", false),
    ("gamegear", "Game Gear", "gg|zip", false),
    ("nes", "Nintendo Entertainment System", "nes|fc|zip", true),
    ("fds", "Famicom Disk System", "fds|zip", true),
    ("snes", "Super Nintendo", "sfc|smc|swc|fig|zip", true),
    ("genesis", "Sega Mega Drive", "md|gen|smd|bin|zip", true),
    ("mastersystem", "Master System", "sms|ms|zip", true),
    ("psx", "PlayStation", "chd|cue", true),
    ("n64", "Nintendo 64", "z64|n64|v64|zip", true),
    ("psp", "PlayStation Portable", "iso|cso", false),
];

fn text(t: &str) -> String {
    let mut out = String::from("\"");
    for c in t.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            c if c < ' ' => {}
            c => out.push(c),
        }
    }
    out + "\""
}

/// Nom de fichier et contenu, pour chaque console.
pub fn files(profiles: &[String]) -> Vec<(String, String)> {
    PLATFORMS.iter().map(|(id, name, ext, tv)| {
        let regex = text(&format!("^(.*)\\.(?:{ext})$"));
        // Suffixe de l'identifiant, nom, description, options.
        let mut ways: Vec<(String, String, String, String)> = vec![
            ("".into(), "MultiEmuRust".into(), "Garde les réglages choisis dans MultiEmuRust, par console, dossier ou jeu".into(), "".into()),
            if *tv { (".tele".into(), "MultiEmuRust (télévision)".into(), "MultiEmuRust : tube cathodique et meuble en bois".into(), "-e style tele\n".into()) }
            else { (".lcd".into(), "MultiEmuRust (console de poche)".into(), "MultiEmuRust : grille d'écran et coque de la console".into(), "-e style poche\n".into()) },
            (".pixels".into(), "MultiEmuRust (pixels parfaits)".into(), "MultiEmuRust : des pixels tous de la même taille".into(), "-e style pixels\n".into()),
            (".neuf".into(), "MultiEmuRust (depuis le début)".into(), "MultiEmuRust : sans reprendre la partie en cours".into(), "-e state none\n".into()),
            (".echange".into(), "MultiEmuRust (écrans échangés)".into(), "MultiEmuRust : le jeu en bas, le compagnon en haut".into(), "-e swap true\n".into()),
        ];
        ways.push((".regler".into(), "MultiEmuRust (régler ce jeu)".into(), "Ouvre les réglages de ce jeu dans MultiEmuRust, sans le lancer".into(), "-e configure game\n".into()));
        for p in profiles {
            // L'identifiant ne garde que des lettres simples ; un nombre évite les doublons.
            let key: u32 = p.bytes().fold(5381, |h: u32, b| h.wrapping_mul(33) ^ b as u32);
            ways.push((format!(".profil{key:08x}"), format!("MultiEmuRust ({p})"), format!("MultiEmuRust : {p}"), format!("-e profile {}\n", p.replace(' ', "%20"))));
        }
        let players: Vec<String> = ways.iter().map(|(suffix, name, about, options)| {
            let start = format!("-n org.multirust.app/.MainActivity\n-a android.intent.action.VIEW\n-d {{file.uri}}\n{options}--activity-clear-task\n--activity-clear-top");
            format!("    {{\n      \"name\": {},\n      \"uniqueId\": {},\n      \"description\": {},\n      \"acceptedFilenameRegex\": {regex},\n      \"amStartArguments\": {},\n      \"killPackageProcesses\": false,\n      \"killPackageProcessesWarning\": false,\n      \"extra\": \"\"\n    }}",
                text(&crate::lang::tr(name)), text(&format!("{id}.org.multirust.app{suffix}")), text(&crate::lang::tr(about)), text(&start))
        }).collect();
        (format!("{id}.json"), format!("{{\n  \"databaseVersion\": 14,\n  \"revisionNumber\": 1,\n  \"platform\": {{\n    \"name\": {},\n    \"uniqueId\": \"{id}\",\n    \"shortname\": \"{id}\",\n    \"description\": null,\n    \"acceptedFilenameRegex\": {regex},\n    \"scraperSourceList\": [],\n    \"boxArtAspectRatioId\": 0,\n    \"useCustomBoxArtAspectRatio\": false,\n    \"customBoxArtAspectRatio\": null,\n    \"screenAspectRatioId\": 0,\n    \"useCustomScreenAspectRatio\": false,\n    \"customScreenAspectRatio\": null,\n    \"retroAchievementsAlias\": null,\n    \"extra\": \"\"\n  }},\n  \"playerList\": [\n{}\n  ]\n}}", text(name), players.join(",\n")))
    }).collect()
}

/// Écrit tous les fichiers dans `dir`. Rend leur nombre.
pub fn write(dir: &std::path::Path, profiles: &[String]) -> Result<usize, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let all = files(profiles);
    for (name, data) in &all {
        crate::config::write_atomic(&dir.join(name), data.as_bytes()).map_err(|e| format!("{name} : {e}"))?;
    }
    Ok(all.len())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_profile_becomes_an_entry_everywhere() {
        let f = super::files(&["Mon \"Salon\"".into()]);
        assert_eq!(f.len(), 12);
        for (_, t) in f {
            assert!(t.contains(r#""name": "MultiEmuRust (Mon \"Salon\")""#) && t.contains(r"-e profile Mon%20\"));
            assert_eq!(t.matches('{').count(), t.matches('}').count());
        }
    }
}
