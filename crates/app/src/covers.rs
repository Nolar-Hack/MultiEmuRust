//! Jaquettes, prises sur le serveur public de libretro quand le joueur le
//! demande. Seuls les noms des images voulues partent sur le réseau.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// Côté le plus long d'une image gardée.
const SIZE: u32 = 420;

#[derive(Default)]
pub struct Work { total: AtomicUsize, done: AtomicUsize, got: AtomicUsize, stop: AtomicBool, over: AtomicBool, error: Mutex<Option<String>> }

#[derive(Default)]
pub struct Covers {
    dir: PathBuf,
    have: HashSet<(String, String)>,
    work: Option<Arc<Work>>,
    fresh: Arc<Mutex<Vec<(String, String)>>>,
}

fn remote(system: &str) -> Option<&'static str> {
    Some(match system {
        "gb" => "Nintendo - Game Boy", "gbc" => "Nintendo - Game Boy Color", "gba" => "Nintendo - Game Boy Advance",
        "nes" => "Nintendo - Nintendo Entertainment System", "fds" => "Nintendo - Family Computer Disk System",
        "snes" => "Nintendo - Super Nintendo Entertainment System", "md" => "Sega - Mega Drive - Genesis",
        "sms" => "Sega - Master System - Mark III", "gg" => "Sega - Game Gear", "psx" => "Sony - PlayStation", "n64" => "Nintendo - Nintendo 64",
        "psp" => "Sony - PlayStation Portable", _ => return None,
    })
}

/// Titre réduit à l'essentiel, sans région ni article.
pub fn essence(name: &str) -> String {
    let (mut depth, mut t) = (0, String::new());
    for c in name.to_lowercase().chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ if depth > 0 => {}
            // Le serveur remplace par « _ » les signes interdits dans un nom de fichier.
            '&' => t += " and ",
            'é' | 'è' => t.push('e'),
            'ō' => t.push('o'),
            'ū' => t.push('u'),
            '\'' | '’' | '.' => {}
            c if c.is_alphanumeric() => t.push(c),
            _ => t.push(' '),
        }
    }
    t.split_whitespace().filter(|w| !matches!(*w, "the" | "a" | "and")).map(|w| match w { "ii" => "2", "iii" => "3", "iv" => "4", "vi" => "6", "vii" => "7", "viii" => "8", w => w }).collect::<Vec<_>>().join("")
}

/// Le même titre dans la liste du serveur, de préférence dans la bonne région, le meilleur d'abord.
pub fn pick<'a>(name: &str, index: &'a BTreeMap<String, Vec<String>>) -> Vec<&'a str> {
    // « GG Shinobi, The ~ Shinobi » : deux titres pour un jeu.
    let Some(list) = [name].into_iter().chain(name.split(" ~ ")).find_map(|n| index.get(&essence(n))) else { return vec![] };
    let cost = |n: &str| {
        let t = n.to_lowercase();
        let odd = ["beta", "proto", "demo", "sample", "pirate", "unl", "virtual console", "aftermarket", "["].iter().any(|w| t.contains(w)) as usize * 100;
        odd + ["(usa", "(world", "(europe", "(japan"].iter().position(|r| t.contains(r)).unwrap_or(5) * 10 + t.matches('(').count()
    };
    let mut out: Vec<_> = list.iter().map(String::as_str).collect();
    out.sort_by_key(|n| if *n == name { 0 } else { 1 + cost(n) });
    out
}

/// Certaines images ne sont qu'un renvoi : le nom d'une autre, en clair.
fn image(base: &str, name: &str) -> Result<Vec<u8>, String> {
    let d = fetch(&format!("{base}{}.png", encode(name)))?;
    match std::str::from_utf8(&d).ok().filter(|_| d.len() < 300).and_then(|t| t.trim().strip_suffix(".png")) {
        Some(other) if !other.contains('/') => fetch(&format!("{base}{}.png", encode(other))),
        _ => Ok(d),
    }
}

/// Titres d'une page d'index, tels qu'écrits dans ses liens.
pub fn index(page: &str) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for link in page.split("href=\"").skip(1).filter_map(|t| t.split('"').next()?.strip_suffix(".png")) {
        let name = decode(link);
        let key = essence(&name);
        if !key.is_empty() {
            out.entry(key).or_default().push(name);
        }
    }
    out
}

fn decode(t: &str) -> String {
    let (b, mut out, mut i) = (t.as_bytes(), vec![], 0);
    while i < b.len() {
        match (b[i], t.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => { out.push(v); i += 3 }
            (c, _) => { out.push(c); i += 1 }
        }
    }
    String::from_utf8_lossy(&out).replace("&amp;", "&")
}
fn encode(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(target_os = "android")]
pub(crate) use crate::android::fetch;
#[cfg(not(target_os = "android"))]
pub(crate) fn fetch(url: &str) -> Result<Vec<u8>, String> {
    // curl est fourni avec Windows 10 et partout ailleurs.
    let mut c = std::process::Command::new("curl");
    c.args(["-sSfL", "--max-time", "60", "--proto", "=https", "-A", "MultiEmuRust", url]).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    let o = c.output().map_err(|e| format!("curl : {e}"))?;
    if o.status.success() { Ok(o.stdout) } else { Err(String::from_utf8_lossy(&o.stderr).trim().into()) }
}

fn save(data: &[u8], to: &Path) -> Result<(), String> {
    let i = image::load_from_memory(data).map_err(|e| e.to_string())?;
    let i = if i.width().max(i.height()) > SIZE { i.resize(SIZE, SIZE, image::imageops::FilterType::Triangle) } else { i };
    let mut out = vec![];
    i.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86)).map_err(|e| e.to_string())?;
    crate::config::write_atomic(to, &out).map_err(|e| e.to_string())
}

impl Covers {
    pub fn load(root: &Path) -> Self {
        let dir = root.join("jaquettes");
        let mut have = HashSet::new();
        for d in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let system = d.file_name().to_string_lossy().into_owned();
            for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                if let Some(n) = f.file_name().to_string_lossy().strip_suffix(".jpg") {
                    have.insert((system.clone(), n.to_string()));
                }
            }
        }
        Self { dir, have, ..Default::default() }
    }

    /// Fichier de la jaquette d'un jeu, s'il est là.
    pub fn file(&self, system: &str, name: &str) -> Option<PathBuf> {
        self.have.contains(&(system.to_string(), name.to_string())).then(|| self.dir.join(system).join(format!("{name}.jpg")))
    }

    /// Pas une seule image : autant le proposer.
    pub fn none(&self) -> bool { self.have.is_empty() }

    pub fn missing(&self, l: &crate::library::Library) -> Vec<(String, String)> {
        let mut out: Vec<_> = l.shelves.iter().flat_map(|s| s.games.iter().map(|g| (s.system.to_string(), g.name.clone()))).filter(|k| !self.have.contains(k)).collect();
        out.sort();
        out.dedup();
        out
    }

    /// Faits et total, tant que ça travaille.
    pub fn progress(&self) -> Option<(usize, usize)> {
        self.work.as_ref().map(|w| (w.done.load(Relaxed), w.total.load(Relaxed)))
    }
    pub fn stop(&mut self) {
        if let Some(w) = &self.work {
            w.stop.store(true, Relaxed);
        }
    }

    pub fn start(&mut self, want: Vec<(String, String)>) {
        if self.work.is_some() || want.is_empty() {
            return;
        }
        let w = Arc::new(Work { total: want.len().into(), ..Default::default() });
        self.work = Some(w.clone());
        let (dir, fresh) = (self.dir.clone(), self.fresh.clone());
        std::thread::spawn(move || {
            let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
            want.into_iter().for_each(|(s, n)| by.entry(s).or_default().push(n));
            for (system, names) in by {
                let Some(place) = remote(&system).filter(|_| !w.stop.load(Relaxed)) else { continue };
                let base = format!("https://thumbnails.libretro.com/{}/Named_Boxarts/", encode(place));
                let list = match fetch(&base) {
                    Ok(p) => index(&String::from_utf8_lossy(&p)),
                    Err(e) => { *w.error.lock().unwrap() = Some(e); w.done.fetch_add(names.len(), Relaxed); continue }
                };
                let next = AtomicUsize::new(0);
                // Peu à la fois : c'est un serveur offert à tous.
                std::thread::scope(|s| for _ in 0..4 {
                    s.spawn(|| while let Some(n) = names.get(next.fetch_add(1, Relaxed)) {
                        if w.stop.load(Relaxed) { return }
                        for found in pick(n, &list).into_iter().take(3) {
                            match image(&base, found).and_then(|d| save(&d, &dir.join(&system).join(format!("{n}.jpg")))) {
                                Ok(()) => { w.got.fetch_add(1, Relaxed); fresh.lock().unwrap().push((system.clone(), n.clone())); break }
                                Err(e) => crate::log(&format!("jaquette {n} : {e}")),
                            }
                        }
                        w.done.fetch_add(1, Relaxed);
                    });
                });
            }
            w.over.store(true, Relaxed);
        });
    }

    /// À appeler à chaque image : rend le bilan quand c'est fini.
    pub fn poll(&mut self) -> Option<Result<String, String>> {
        self.have.extend(self.fresh.lock().unwrap().drain(..));
        let w = self.work.as_ref().filter(|w| w.over.load(Relaxed))?;
        let (got, total, e) = (w.got.load(Relaxed), w.total.load(Relaxed), w.error.lock().unwrap().take());
        self.work = None;
        Some(match e {
            Some(e) if got == 0 => Err(format!("Jaquettes : {e}")),
            _ => Ok(format!("{got} jaquettes trouvées sur {total}")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_same_title_written_otherwise() {
        let page = r#"<a href="Legend%20of%20Zelda%2C%20The%20-%20Link%27s%20Awakening%20%28France%29.png">x</a><a href="Legend%20of%20Zelda%2C%20The%20-%20Link%27s%20Awakening%20%28USA%2C%20Europe%29.png">x</a>
            <a href="Mega%20Man%202%20%28USA%29.png">x</a><a href="Sonic%20_%20Knuckles%20%28World%29.png">x</a>"#;
        let i = index(page);
        let pick = |n: &str, i| pick(n, i).first().copied();
        assert_eq!(pick("The Legend of Zelda - Link's Awakening", &i), Some("Legend of Zelda, The - Link's Awakening (USA, Europe)"));
        assert_eq!(pick("Legend of Zelda, The - Link's Awakening (France)", &i), Some("Legend of Zelda, The - Link's Awakening (France)"));
        assert_eq!((pick("Mega Man II", &i), pick("Mega Man", &i)), (Some("Mega Man 2 (USA)"), None));
        assert_eq!(pick("Sonic & Knuckles", &i), Some("Sonic _ Knuckles (World)"));
        assert_eq!(decode(&encode("Zoé & Co (é).gb")), "Zoé & Co (é).gb");
    }
}
