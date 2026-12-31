//! Les jeux rangés en dossiers, comme sur le disque : un dossier, une étagère.
//! Un frontend qui lance un jeu du même dossier retrouve donc les mêmes réglages.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

pub struct Entry {
    pub name: String,
    /// Chemin du fichier, ou adresse `content://` sous Android.
    pub source: String,
    /// Pour un jeu en plusieurs disques : leur numéro et leur source, dans l'ordre.
    pub discs: Vec<(u32, String)>,
}

pub struct Shelf {
    /// Vrai chemin du dossier : c'est lui qui porte les réglages.
    pub dir: String,
    pub name: String,
    pub system: &'static str,
    pub games: Vec<Entry>,
}

const ORDER: &str = "ordre-consoles.txt";

/// Un fichier trouvé : dossier, nom, source.
pub type Found = (String, String, String);

#[derive(Default)]
pub struct Library {
    /// Dossiers choisis par le joueur.
    pub roots: Vec<String>,
    pub shelves: Vec<Shelf>,
    /// Dossiers pleins d'archives dont le nom ne dit pas la console.
    pub unknown: Vec<String>,
    /// Console choisie par le joueur pour un dossier.
    told: BTreeMap<String, &'static str>,
    found: BTreeMap<String, Vec<Found>>,
    loved: BTreeSet<String>,
    /// Dossiers dans l'ordre voulu par le joueur ; vide : celui des consoles.
    order: Vec<String>,
    /// Change avec la liste ou les favoris : ce qu'on en a tiré est alors à refaire.
    pub version: u64,
    /// Un des jeux présents est un favori.
    fond: bool,
    place: PathBuf,
    jobs: Vec<Receiver<(String, Vec<Found>)>>,
    /// Recherches en cours dans Java.
    pub waiting: usize,
}

const LATER: [&str; 6] = ["nintendo64dd", "playstation2", "playstation3", "playstation4", "playstation5", "playstationvita"];

/// Console d'après le nom d'un dossier, quelle que soit la façon de l'écrire.
pub fn system_of(folder: &str) -> Option<&'static str> {
    let n: String = folder.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    // Les consoles qui ont suivi la PlayStation portent aussi son nom, et le lecteur de disques de la Nintendo 64 le sien.
    if n.contains("bios") || LATER.iter().any(|w| n.contains(w)) {
        return None;
    }
    // Du plus précis au plus vague : « Super Famicom » n'est pas « Famicom ».
    const WORDS: [(&str, &str); 26] = [
        ("supernintendo", "snes"), ("superfamicom", "snes"), ("supernes", "snes"), ("snes", "snes"), ("sfc", "snes"),
        ("famicomdisk", "fds"), ("familycomputerdisk", "fds"), ("nintendoentertainment", "nes"), ("famicom", "nes"),
        ("gameboyadvance", "gba"), ("gameboycolor", "gbc"), ("gameboycolour", "gbc"), ("gameboy", "gb"),
        ("megadrive", "md"), ("genesis", "md"), ("mastersystem", "sms"), ("markiii", "sms"), ("gamegear", "gg"), ("gba", "gba"), ("gbc", "gbc"),
        ("playstationportable", "psp"), ("psp", "psp"), ("playstation", "psx"), ("psx", "psx"), ("nintendo64", "n64"), ("n64", "n64"),
    ];
    if let Some(w) = WORDS.iter().find(|w| n.contains(w.0)) {
        return Some(w.1);
    }
    // Les sigles trop courts doivent être le nom entier.
    folder.to_lowercase().split(|c: char| !c.is_alphanumeric()).find_map(|w| match w {
        "nes" | "fc" => Some("nes"), "gb" => Some("gb"), "gg" => Some("gg"), "md" | "smd" => Some("md"), "sms" => Some("sms"), "fds" => Some("fds"), "ps1" | "psone" => Some("psx"), _ => None,
    })
}

/// Une console qu'on reconnaît, mais que MultiEmuRust n'émule pas.
fn foreign(folder: &str) -> bool {
    let n: String = folder.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    ["nintendods", "nds", "3ds", "gamecube", "wii", "switch", "ps2", "ps3", "vita", "saturn", "dreamcast", "megacd", "segacd", "32x", "neogeo", "pcengine", "turbografx",
        "atari", "amiga", "mame", "arcade", "fbneo", "wonderswan", "virtualboy", "lynx", "jaguar", "msx", "commodore", "scummvm", "3do", "xbox", "amstrad", "spectrum", "colecovision", "vectrex", "intellivision"].iter().chain(&LATER).any(|w| n.contains(w))
}

/// « Nintendo - Super Nintendo Entertainment System - Hacks » devient « Super Nintendo · Hacks ».
fn label(folder: &str, system: &str) -> String {
    let base = crate::game::systems().find(|s| s.info.id == system).map_or(system, |s| s.info.name);
    let (mut base, mut rest) = (base.to_string(), vec![]);
    for part in folder.split(" - ") {
        let n = part.trim().to_lowercase();
        match n.as_str() {
            "nintendo" | "sega" | "sony" | "mark iii" | "genesis" => {}
            "famicom" => base = "Famicom".into(),
            "super famicom" => base = "Super Famicom".into(),
            _ if system_of(part).is_some() => {}
            _ => rest.push(part.trim()),
        }
    }
    if !folder.contains(" - ") && system_of(folder).is_none() {
        return folder.into();
    }
    if rest.is_empty() { base } else { format!("{base} · {}", rest.join(" · ")) }
}

/// Le nom d'un dossier tel qu'on le montre sur son étagère.
pub fn short(folder: &str) -> String {
    system_of(folder).map_or(folder.into(), |s| label(folder, s))
}

pub fn tail(dir: &str) -> &str {
    dir.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(dir)
}

fn stem(file: &str) -> (&str, String) {
    file.rsplit_once('.').map_or((file, String::new()), |(a, b)| (a, b.to_lowercase()))
}

/// Extensions à chercher, archives comprises.
pub fn extensions() -> Vec<&'static str> {
    let mut e: Vec<_> = crate::game::systems().flat_map(|s| s.info.extensions).copied().collect();
    e.push("zip");
    e
}

/// Nom lisible d'un dossier choisi, même donné par une adresse Android.
pub fn root_name(root: &str) -> String {
    if !root.starts_with("content:") {
        return root.into();
    }
    let t = root.rsplit("/tree/").next().unwrap_or(root).split("/document/").next().unwrap_or("");
    let t = t.replace("%3A", ":").replace("%2F", "/").replace("%20", " ");
    t.strip_prefix("primary:").map_or(t.clone(), String::from)
}

impl Library {
    pub fn load(root: &Path) -> Self {
        let mut l = Self { place: root.into(), ..Default::default() };
        for line in std::fs::read_to_string(root.join("bibliotheque.txt")).unwrap_or_default().lines() {
            let p: Vec<&str> = line.split('\t').collect();
            match p[..] {
                ["dossier", r] => l.roots.push(r.into()),
                ["console", d, s] => if let Some(s) = crate::game::systems().find(|x| x.info.id == s) { l.told.insert(d.into(), s.info.id); },
                ["jeu", d, f, s] => if let Some(r) = l.roots.last() { l.found.entry(r.clone()).or_default().push((d.into(), f.into(), s.into())) },
                _ => {}
            }
        }
        l.loved = std::fs::read_to_string(root.join("jeux-favoris.txt")).unwrap_or_default().lines().map(String::from).collect();
        l.order = std::fs::read_to_string(root.join(ORDER)).unwrap_or_default().lines().map(String::from).collect();
        l.build();
        l
    }

    fn save(&self) -> Result<(), String> {
        let mut t: String = self.told.iter().map(|(d, s)| format!("console\t{d}\t{s}\n")).collect();
        for r in &self.roots {
            t += &format!("dossier\t{r}\n");
            for (d, f, s) in self.found.get(r).into_iter().flatten() {
                t += &format!("jeu\t{d}\t{f}\t{s}\n");
            }
        }
        crate::config::write_atomic(&self.place.join("bibliotheque.txt"), t.as_bytes()).map_err(|e| format!("bibliothèque : {e}"))
    }

    fn build(&mut self) {
        self.sort();
        self.changed();
    }
    fn changed(&mut self) {
        self.version += 1;
        self.fond = !self.loved.is_empty() && self.all().any(|a| self.loves(a));
    }
    /// Un jeu favori est présent.
    pub fn fond(&self) -> bool {
        self.fond
    }

    fn sort(&mut self) {
        let mut by: BTreeMap<&str, Vec<&Found>> = BTreeMap::new();
        for f in self.roots.iter().filter_map(|r| self.found.get(r)).flatten() {
            by.entry(&f.0).or_default().push(f);
        }
        (self.shelves, self.unknown) = (vec![], vec![]);
        for (dir, files) in by {
            // Un rayon de bios n'est pas une console.
            if dir.split(['/', '\\']).any(|p| p.to_lowercase().starts_with("bios")) {
                continue;
            }
            // Le nom du dossier, sinon celui qui le contient : « Game Boy/A-M ».
            let own = tail(dir);
            let above = tail(dir.trim_end_matches(['/', '\\']).strip_suffix(own).unwrap_or(""));
            let said = self.told.get(dir).copied().or_else(|| system_of(own)).or_else(|| system_of(above));
            let mut kinds: BTreeMap<&'static str, Vec<Entry>> = BTreeMap::new();
            let mut lost = false;
            for (_, file, source) in files {
                let (name, ext) = stem(file);
                let own = crate::game::system_for(&ext).map(|s| s.info.id);
                let system = match ext.as_str() {
                    "zip" => said,
                    // Trop de fichiers portent ces extensions pour s'y fier seules.
                    "bin" | "md" => own.filter(|_| said == Some("md") && !name.eq_ignore_ascii_case("readme")),
                    _ => own,
                };
                match system {
                    Some(s) => {
                        let (name, disc) = crate::game::split_disc(name);
                        kinds.entry(s).or_default().push(Entry { name, source: source.clone(), discs: disc.map(|n| (n, source.clone())).into_iter().collect() })
                    }
                    None => lost |= ext == "zip",
                }
            }
            if lost && kinds.is_empty() && !foreign(own) && !foreign(above) { self.unknown.push(dir.into()) }
            // Quelques jeux d'une console voisine restent avec les autres.
            let main = said.filter(|s| kinds.contains_key(s)).or_else(|| kinds.iter().max_by_key(|k| k.1.len()).map(|k| *k.0));
            let Some(main) = main else { continue };
            let mut games: Vec<Entry> = kinds.into_values().flatten().collect();
            games.sort_by_cached_key(|g| sort_key(&g.name));
            // Tous les disques d'un jeu n'en font qu'un, qui commence au premier.
            games.dedup_by(|a, b| a.name == b.name && { b.discs.append(&mut a.discs); true });
            for g in games.iter_mut().filter(|g| !g.discs.is_empty()) {
                g.discs.sort();
                g.discs.dedup_by_key(|d| d.0);
                g.source = g.discs[0].1.clone();
            }
            let name = if system_of(own).is_some() { label(own, main) } else { format!("{} · {own}", label(above, main)) };
            self.shelves.push(Shelf { dir: dir.into(), name: if system_of(own).is_none() && system_of(above).is_none() { own.into() } else { name }, system: main, games });
        }
        let rank = |s: &str| crate::game::systems().position(|x| x.info.id == s);
        // Une console ajoutée depuis se met au bout.
        let place = |d: &str| self.order.iter().position(|o| o == d).unwrap_or(usize::MAX);
        self.shelves.sort_by_cached_key(|s| (place(&s.dir), rank(s.system), s.name.clone()));
    }

    /// Le joueur a rangé ses consoles.
    pub fn arranged(&self) -> bool {
        !self.order.is_empty()
    }

    /// Déplace une étagère.
    pub fn shift(&mut self, from: usize, to: usize) -> Result<(), String> {
        if from == to || from.max(to) >= self.shelves.len() {
            return Ok(());
        }
        let s = self.shelves.remove(from);
        self.shelves.insert(to, s);
        // Un dossier absent aujourd'hui garde sa place dans la liste, derrière les autres.
        let here: Vec<String> = self.shelves.iter().map(|s| s.dir.clone()).collect();
        let gone: Vec<String> = self.order.drain(..).filter(|d| !here.contains(d)).collect();
        self.order = here.into_iter().chain(gone).collect();
        self.changed();
        self.keep_order()
    }

    /// Revient à l'ordre des consoles.
    pub fn unsort(&mut self) -> Result<(), String> {
        self.order.clear();
        self.build();
        self.keep_order()
    }

    fn keep_order(&self) -> Result<(), String> {
        let t: String = self.order.iter().map(|d| format!("{d}\n")).collect();
        crate::config::write_atomic(&self.place.join(ORDER), t.as_bytes()).map_err(|e| format!("ordre des consoles : {e}"))
    }

    /// Relit tous les dossiers, sans bloquer.
    pub fn scan(&mut self) {
        for r in self.roots.clone() {
            self.scan_one(r);
        }
    }

    pub fn add(&mut self, root: String) {
        if !self.roots.contains(&root) {
            self.roots.push(root.clone());
        }
        self.scan_one(root);
    }

    /// Dit la console d'un dossier dont le nom ne suffit pas.
    pub fn tell(&mut self, dir: String, system: &'static str) -> Result<(), String> {
        self.told.insert(dir, system);
        self.build();
        self.save()
    }

    pub fn remove(&mut self, i: usize) -> Result<(), String> {
        if i < self.roots.len() {
            let r = self.roots.remove(i);
            self.found.remove(&r);
            self.build();
        }
        self.save()
    }

    fn scan_one(&mut self, root: String) {
        #[cfg(target_os = "android")]
        if root.starts_with("content:") {
            self.waiting += 1;
            return crate::android::ask("scan", &format!("{root}\u{1f}{}", extensions().join(",")));
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let (mut out, ext) = (vec![], extensions());
            walk(Path::new(&root), 0, &ext, &mut out);
            let _ = tx.send((root, out));
        });
        self.jobs.push(rx);
    }

    pub fn busy(&self) -> bool {
        self.waiting > 0 || !self.jobs.is_empty()
    }

    /// Prend ce que les recherches ont trouvé.
    pub fn poll(&mut self) -> Option<Result<usize, String>> {
        let mut done = vec![];
        self.jobs.retain(|j| match j.try_recv() {
            Ok(r) => { done.push(r); false }
            Err(e) => e == std::sync::mpsc::TryRecvError::Empty,
        });
        let mut last = None;
        for (r, f) in done {
            last = Some(self.take(r, f));
        }
        last
    }

    /// Rend le nombre de jeux de la bibliothèque.
    pub fn take(&mut self, root: String, found: Vec<Found>) -> Result<usize, String> {
        // Une carte retirée ne doit pas vider la liste.
        if found.is_empty() && self.found.get(&root).is_some_and(|f| !f.is_empty()) {
            return Err(format!("Dossier introuvable pour l'instant : {}", root_name(&root)));
        }
        // Rien de neuf : les listes et les places restent.
        if self.found.get(&root) == Some(&found) { return Ok(self.count()) }
        // Un dossier de bios n'est pas une étagère, mais ses fichiers servent.
        for (_, name, source) in found.iter().filter(|f| crate::game::firmware_named(&f.1)) {
            let dir = self.place.join("bios");
            if !dir.join(name).exists() {
                #[cfg(target_os = "android")]
                if source.starts_with("content:") {
                    crate::android::ask("bios", source);
                    continue;
                }
                crate::game::install_firmware(Path::new(source), &dir);
            }
        }
        if self.roots.contains(&root) {
            self.found.insert(root, found);
            self.build();
            self.save()?;
        }
        Ok(self.count())
    }

    pub fn count(&self) -> usize {
        self.shelves.iter().map(|s| s.games.len()).sum()
    }

    /// L'étagère d'un jeu déjà joué. Le même titre existe parfois sur deux consoles : son dossier tranche.
    pub fn from(&self, path: &Path, name: &str) -> Option<(&Shelf, &Entry)> {
        let dir = crate::config::folder_of(path);
        let here = |s: &&Shelf| dir.as_deref().is_some_and(|d| Path::new(&s.dir) == d);
        self.shelves.iter().find(here).and_then(|s| Some((s, s.games.iter().find(|g| g.name == name)?))).or_else(|| self.named(name))
    }

    /// Un jeu dont on n'a que le nom.
    pub fn named(&self, name: &str) -> Option<(&Shelf, &Entry)> {
        self.shelves.iter().find_map(|s| Some((s, s.games.iter().find(|g| g.name == name)?)))
    }

    /// Dernier jeu joué de chaque étagère, d'après les temps de jeu.
    pub fn lasts(&self, times: &Path) -> Vec<Option<usize>> {
        self.shelves.iter().map(|s| {
            let mut played: Vec<_> = std::fs::read_dir(times.join(s.system)).into_iter().flatten().flatten()
                .filter(|f| f.path().extension().is_some_and(|e| e == "txt"))
                .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path().file_stem()?.to_string_lossy().into_owned()))).collect();
            played.sort_by(|a, b| b.0.cmp(&a.0));
            played.iter().find_map(|(_, n)| s.games.iter().position(|g| g.name == *n))
        }).collect()
    }

    /// Quand chaque jeu d'une console a servi pour la dernière fois, et combien de secondes en tout.
    pub fn clocks(&self, system: &str) -> BTreeMap<String, (std::time::SystemTime, u64)> {
        std::fs::read_dir(self.place.join("temps").join(system)).into_iter().flatten().flatten().filter_map(|f| {
            let p = f.path();
            if p.extension()? != "txt" { return None }
            Some((p.file_stem()?.to_string_lossy().into_owned(), (f.metadata().ok()?.modified().ok()?, std::fs::read_to_string(&p).ok()?.trim().parse().unwrap_or(0))))
        }).collect()
    }

    /// Où trouver un jeu déjà joué : Android efface parfois la copie, l'original reste.
    pub fn source(&self, path: &Path) -> Option<String> {
        if let Some(s) = crate::game::origin(path) {
            return Some(s);
        }
        if path.is_file() {
            return Some(path.to_string_lossy().into());
        }
        self.named(&crate::game::title_of(path)).map(|(_, g)| g.source.clone())
    }

    /// Les disques du jeu dont voici l'un d'eux, et le nom du jeu.
    pub fn discs(&self, source: &str) -> Option<&Entry> {
        self.shelves.iter().flat_map(|s| &s.games).find(|g| g.discs.iter().any(|d| d.1 == source))
    }
    /// Le disque où la dernière partie s'est arrêtée, à la place de celui demandé.
    pub fn disc_left(&self, source: String, times: &Path) -> String {
        let Some(g) = self.discs(&source) else { return source };
        let left = std::fs::read_to_string(times.join("psx").join(format!("{}.disque", g.name))).ok().and_then(|t| t.trim().parse::<u32>().ok());
        g.discs.iter().find(|d| Some(d.0) == left).map_or(source, |d| d.1.clone())
    }

    fn key(&self, (s, g): (usize, usize)) -> String {
        format!("{}\t{}", self.shelves[s].dir, self.shelves[s].games[g].name)
    }
    pub fn loves(&self, at: (usize, usize)) -> bool {
        self.loved.contains(&self.key(at))
    }
    pub fn love(&mut self, at: (usize, usize)) -> Result<(), String> {
        let k = self.key(at);
        if !self.loved.remove(&k) {
            self.loved.insert(k);
        }
        self.changed();
        let t: String = self.loved.iter().map(|l| format!("{l}\n")).collect();
        crate::config::write_atomic(&self.place.join("jeux-favoris.txt"), t.as_bytes()).map_err(|e| format!("favoris : {e}"))
    }

    pub fn all(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.shelves.iter().enumerate().flat_map(|(i, s)| (0..s.games.len()).map(move |g| (i, g)))
    }
    pub fn favorites(&self) -> Vec<(usize, usize)> {
        let mut l: Vec<_> = if self.loved.is_empty() { vec![] } else { self.all().filter(|a| self.loves(*a)).collect() };
        l.sort_by_cached_key(|a| sort_key(&self.shelves[a.0].games[a.1].name));
        l
    }
    /// Tous les mots doivent y être, sans se soucier des accents ni de la ponctuation.
    pub fn search(&self, text: &str) -> Vec<(usize, usize)> {
        let words: Vec<String> = text.split_whitespace().map(plain).filter(|w| !w.is_empty()).collect();
        self.all().filter(|(s, g)| { let n = plain(&self.shelves[*s].games[*g].name); words.iter().all(|w| n.contains(w)) }).collect()
    }
}

fn plain(t: &str) -> String {
    t.to_lowercase().chars().filter_map(|c| match c {
        'é' | 'è' | 'ê' | 'ë' => Some('e'), 'à' | 'â' | 'ä' | 'á' | 'ã' => Some('a'), 'ô' | 'ö' | 'ō' | 'ó' => Some('o'), 'û' | 'ü' | 'ù' | 'ū' | 'ú' => Some('u'), 'î' | 'ï' | 'í' => Some('i'), 'ç' => Some('c'), 'ñ' => Some('n'),
        c if c.is_alphanumeric() => Some(c), _ => None,
    }).collect()
}

/// Ordre des titres : « The » ne compte pas, et 2 vient avant 10.
fn sort_key(name: &str) -> String {
    let n = name.to_lowercase();
    let n = n.strip_prefix("the ").unwrap_or(&n);
    let (mut out, mut digits) = (String::new(), String::new());
    for c in n.chars().chain([' ']) {
        if c.is_ascii_digit() { digits.push(c); continue }
        if !digits.is_empty() { out += &format!("{digits:0>6}"); digits.clear() }
        if c.is_ascii() { out.push(c) } else { out += &plain(c.encode_utf8(&mut [0; 4])) }
    }
    out
}

/// À quel point une version convient à la langue choisie : la plus haute se garde.
pub fn merit(name: &str) -> i32 {
    merit_for(name, crate::lang::english())
}
fn merit_for(name: &str, english: bool) -> i32 {
    let tags = name.split('(').skip(1).map(|t| t.split(')').next().unwrap_or("").to_lowercase());
    tags.map(|t| {
        let has = |w: &str| t.split(',').any(|x| x.trim() == w);
        if english && has("usa") { 50 } else if english && has("world") { 48 } else if english && (has("europe") || has("australia") || has("en")) { 40 }
            else if english && has("france") { 10 } else if has("france") { 50 } else if has("fr") { 30 } else if has("europe") { 20 } else if has("world") { 18 } else if has("usa") || has("australia") { 15 } else if has("japan") { 5 }
            else if ["beta", "proto", "demo", "sample", "pirate", "unl"].iter().any(|w| t.starts_with(w)) { -60 } else if t.starts_with("rev") { 1 } else { 0 }
    }).sum()
}

/// Première lettre pour sauter dans la liste ; `#` pour les chiffres.
pub fn letter(name: &str) -> char {
    let n = name.strip_prefix("The ").unwrap_or(name);
    // « Équipe » se range à E.
    plain(n.get(..n.chars().next().map_or(0, char::len_utf8)).unwrap_or("")).chars().next().map(|c| c.to_ascii_uppercase()).filter(|c| c.is_ascii_uppercase()).unwrap_or('#')
}

fn walk(dir: &Path, depth: usize, ext: &[&str], out: &mut Vec<Found>) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for e in list.flatten() {
        let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
        if name.starts_with('.') || name.contains('\t') {
            continue;
        }
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if depth < 5 { walk(&p, depth + 1, ext, out) }
        } else if ext.contains(&stem(&name).1.as_str()) {
            out.push((dir.to_string_lossy().into(), name, p.to_string_lossy().into()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_tell_the_console() {
        for (n, s, l) in [
            ("Nintendo - Super Nintendo Entertainment System - Hacks", Some("snes"), "Super Nintendo · Hacks"),
            ("Nintendo - Famicom - Classics", Some("nes"), "Famicom · Classics"), ("Nintendo - Super Famicom", Some("snes"), "Super Famicom"),
            ("Nintendo - Famicom Disk System", Some("fds"), ""), ("Sega - Master System - Mark III", Some("sms"), "Master System"),
            ("Sega - Mega Drive - Genesis - Sports", Some("md"), "Mega Drive · Sports"), ("gb", Some("gb"), "Game Boy"), ("gbc", Some("gbc"), "Game Boy Color"),
            ("Sony - PlayStation", Some("psx"), "PlayStation"), ("ps1", Some("psx"), "PlayStation"), ("Sony - PlayStation 2", None, ""), ("Sony - PlayStation Portable", Some("psp"), "PSP"), ("psp", Some("psp"), "PSP"), ("Sony - PlayStation Vita", None, ""),
            ("Nintendo - Nintendo 64", Some("n64"), "Nintendo 64"), ("N64", Some("n64"), "Nintendo 64"), ("Nintendo - Nintendo 64DD", None, ""), ("Sega - Mega-CD", None, ""), ("BIOS - Game Boy", None, ""), ("SNK - Neo Geo Pocket Color", None, ""), ("Nintendo - GameCube", None, ""),
        ] {
            assert_eq!(system_of(n), s, "{n}");
            if let Some(s) = s.filter(|_| !l.is_empty()) { assert_eq!(label(n, s), l) }
        }
    }

    #[test]
    fn shelves_keep_the_order_the_player_gave() {
        let dir = std::env::temp_dir().join(format!("multiemurust-ordre-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut l = Library { place: dir.clone(), roots: vec!["r".into()], ..Default::default() };
        let game = |d: &str| (format!("/x/{d}"), "a.zip".to_string(), format!("/x/{d}/a.zip"));
        let names = |l: &Library| l.shelves.iter().map(|s| s.system).collect::<Vec<_>>();
        l.take("r".into(), ["Game Boy", "Game Boy Advance", "Super Nintendo"].map(game).into()).unwrap();
        assert_eq!((names(&l), l.arranged()), (vec!["gb", "snes", "gba"], false));
        l.shift(2, 0).unwrap();
        l.shift(0, 9).unwrap();
        assert_eq!((names(&l), names(&Library::load(&dir))), (vec!["gba", "gb", "snes"], vec!["gba", "gb", "snes"]));
        // Une console de plus va au bout ; une console partie retrouve l'ordre en revenant.
        l.take("r".into(), ["Game Boy", "Game Boy Advance", "Super Nintendo", "Game Boy Color"].map(game).into()).unwrap();
        assert_eq!(names(&l), ["gba", "gb", "snes", "gbc"]);
        l.take("r".into(), ["Game Boy", "Super Nintendo"].map(game).into()).unwrap();
        l.shift(1, 0).unwrap();
        assert_eq!(names(&l), ["snes", "gb"]);
        l.take("r".into(), ["Game Boy", "Game Boy Advance", "Super Nintendo"].map(game).into()).unwrap();
        assert_eq!(names(&l), ["snes", "gb", "gba"]);
        l.unsort().unwrap();
        assert_eq!((names(&l), Library::load(&dir).arranged()), (vec!["gb", "snes", "gba"], false));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_french_version_wins() {
        let best = |l: &[&str]| l.iter().max_by_key(|n| merit_for(n, false)).unwrap().to_string();
        assert_eq!(best(&["Zelda (USA)", "Zelda (France)", "Zelda (Europe)"]), "Zelda (France)");
        assert_eq!(best(&["Mario (Japan)", "Mario (Europe) (En,Fr,De)", "Mario (USA)"]), "Mario (Europe) (En,Fr,De)");
        assert_eq!(best(&["Kirby (USA)", "Kirby (Europe) (Beta)", "Kirby (Japan)"]), "Kirby (USA)");
        assert!(merit_for("Zelda (USA)", true) > merit_for("Zelda (Europe)", true) && merit_for("Zelda (Europe)", true) > merit_for("Zelda (France)", true));
    }

    #[test]
    fn a_folder_becomes_a_shelf() {
        let dir = std::env::temp_dir().join(format!("multiemurust-bib-{}", std::process::id()));
        let mut l = Library { place: dir.clone(), roots: vec!["r".into()], ..Default::default() };
        let f = |d: &str, n: &str| (d.to_string(), n.to_string(), format!("{d}/{n}"));
        l.take("r".into(), vec![f("/x/Game Boy", "Tetris 10.zip"), f("/x/Game Boy", "Tetris 2.gb"), f("/x/PSX", "jeu.bin"), f("/x/PSX", "Aventure (Disc 2).chd"), f("/x/PSX", "Aventure (Disc 1).chd"), f("/x/PSX", "Autre.cue"), f("/x/BIOS - RetroArch/system", "a.sms"), f("/x/divers", "a.zip"), f("/x/Mega Drive", "README.md"), f("/x/Mega Drive", "The Ooze.md")]).unwrap();
        assert_eq!(l.shelves.iter().map(|s| (s.name.as_str(), s.games.len())).collect::<Vec<_>>(), [("Game Boy", 2), ("Mega Drive", 1), ("PlayStation", 2)]);
        let g = &l.shelves[2].games[1];
        assert_eq!((g.name.as_str(), g.source.as_str(), g.discs.len()), ("Aventure", "/x/PSX/Aventure (Disc 1).chd", 2));
        std::fs::create_dir_all(dir.join("temps/psx")).unwrap();
        std::fs::write(dir.join("temps/psx/Aventure.disque"), "2").unwrap();
        assert_eq!(l.disc_left(g.source.clone(), &dir.join("temps")), "/x/PSX/Aventure (Disc 2).chd");
        assert!(foreign("Nintendo - Nintendo 64DD") && !foreign("Nintendo - Nintendo 64") && foreign("Sony - PlayStation 2") && !foreign("Sony - PlayStation") && !foreign("divers"));
        assert_eq!((l.shelves[0].games[0].name.as_str(), l.unknown.len()), ("Tetris 2", 1));
        l.tell("/x/divers".into(), "nes").unwrap();
        assert_eq!((l.shelves.iter().find(|s| s.name == "divers").map(|s| s.system), l.unknown.len(), Library::load(&dir).unknown.len()), (Some("nes"), 0, 0));
        l.told.clear();
        l.build();
        l.save().unwrap();
        l.love((0, 1)).unwrap();
        let l = Library::load(&dir);
        std::fs::create_dir_all(dir.join("temps/gb")).unwrap();
        std::fs::write(dir.join("temps/gb/Tetris 10.txt"), "60").unwrap();
        std::fs::write(dir.join("temps/gb/Ailleurs.txt"), "60").unwrap();
        assert_eq!(l.lasts(&dir.join("temps")), [Some(1), None, None]);
        assert_eq!(l.source(Path::new("/cache/Tetris 2.zip")).as_deref(), Some("/x/Game Boy/Tetris 2.gb"));
        assert_eq!(l.source(Path::new("/cache/Absent.zip")), None);
        assert!(sort_key("Équipe") < sort_key("Fable") && letter("Équipe") == 'E' && letter("3D") == '#');
        assert_eq!((l.favorites(), l.search("TETRIS 1"), l.search("rien").len()), (vec![(0, 1)], vec![(0, 1)], 0));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
