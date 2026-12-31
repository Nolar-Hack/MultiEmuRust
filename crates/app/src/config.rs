//! Configuration à quatre niveaux : globale, par console, par dossier de jeux, par jeu. Chaque fichier
//! ne contient que ce qui diffère du niveau supérieur.

use emu_core::{Button, SettingDef, Settings, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Réglages d'un shader précis ; leurs noms dépendent du préréglage choisi.
pub const SHADER_PARAM: &str = "shader.param.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope { Global, System, Folder, Game }

impl Scope {
    pub const ALL: [Scope; 4] = [Scope::Global, Scope::System, Scope::Folder, Scope::Game];
}

#[derive(Clone)]
pub struct Dirs {
    pub root: PathBuf,
}

impl Dirs {
    pub fn find(forced: Option<PathBuf>) -> Self {
        let portable = std::env::current_exe().ok().and_then(|e| {
            let d = e.parent()?.to_path_buf();
            d.join("portable.txt").exists().then_some(d)
        });
        let root = forced.or(portable).unwrap_or_else(|| {
            let var = |k| std::env::var_os(k).map(PathBuf::from);
            let (base, name, old) = if cfg!(windows) {
                (var("APPDATA"), "MultiEmuRust", "MultiRust")
            } else {
                (var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config"))), "multiemurust", "multirust")
            };
            let base = base.unwrap_or_default();
            // L'application s'appelait autrement : les parties déjà commencées restent où elles sont.
            if !base.join(name).exists() && base.join(old).is_dir() { base.join(old) } else { base.join(name) }
        });
        Self { root }
    }
    pub fn sub(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

/// Dossier d'où vient un jeu. Android recopie parfois le jeu chez nous : un petit
/// fichier `.dossier` posé à côté dit alors d'où il venait, ou rien si on l'ignore.
pub fn folder_of(rom: &Path) -> Option<PathBuf> {
    let mut note = rom.as_os_str().to_owned();
    note.push(".dossier");
    let d = match std::fs::read_to_string(note) {
        Ok(t) => PathBuf::from(t.trim()),
        Err(_) => std::path::absolute(rom).ok()?.parent()?.to_path_buf(),
    };
    if d.as_os_str().is_empty() {
        return None;
    }
    Some(real(d))
}

/// Sous Android, `/sdcard` et `/storage/emulated/0` sont le même endroit.
pub fn real(d: PathBuf) -> PathBuf {
    if cfg!(unix) { std::fs::canonicalize(&d).unwrap_or(d) } else { d }
}

/// Nombre de réglages à part pour un jeu, et pour sa console ou le dossier de ses jeux.
pub fn own(root: &Path, system: &str, game: &str, folder: Option<&Path>) -> [Option<usize>; 2] {
    let keys = |p: PathBuf| Layer::load(p, &mut vec![]).map_or(vec![], |l| l.values.into_keys().collect());
    if system.is_empty() {
        return [None; 2];
    }
    let mut console: std::collections::BTreeSet<String> = keys(root.join("systems").join(format!("{system}.toml"))).into_iter().collect();
    console.extend(folder.into_iter().flat_map(|d| keys(root.join("folders").join(folder_file(d)))));
    [Some(keys(root.join("games").join(system).join(format!("{game}.toml"))).len()), Some(console.len())]
}

/// Fichier de réglages d'un dossier : son nom, puis une empreinte de son chemin complet.
fn folder_file(d: &Path) -> String {
    let full = d.to_string_lossy();
    let full = if cfg!(windows) { full.to_lowercase().replace('/', "\\") } else { full.into_owned() };
    let mark = full.trim_end_matches(['/', '\\']).bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3));
    format!("{}-{mark:016x}.toml", folder_name(d))
}
fn folder_name(d: &Path) -> String {
    d.file_name().map_or("racine".into(), |n| n.to_string_lossy().into_owned())
}

/// Écrit d'abord à côté puis renomme : une coupure n'abîme jamais l'ancien fichier.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    // Sur le disque avant de renommer, sinon une coupure peut laisser un fichier vide.
    let mut f = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, data)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

#[derive(Default)]
struct Layer {
    path: PathBuf,
    values: BTreeMap<String, Value>,
    /// Modifié depuis le dernier enregistrement.
    changed: bool,
}

impl Layer {
    /// Un fichier illisible ne doit pas empêcher de jouer : on le met de côté et on prévient.
    fn load(path: PathBuf, warnings: &mut Vec<String>) -> Result<Self, String> {
        let mut values = BTreeMap::new();
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                match text.trim_start_matches('\u{feff}').parse::<toml::Table>() {
                    Ok(table) => flatten("", &table, &mut values),
                    Err(e) => {
                        let mut aside = path.as_os_str().to_owned();
                        aside.push(".abime");
                        let kept = std::fs::copy(&path, &aside).is_ok();
                        let line = e.to_string().lines().next().unwrap_or_default().to_string();
                        warnings.push(format!("Réglages ignorés, fichier abîmé : {} ({line}){}", path.display(),
                            if kept { ". Une copie est gardée à côté." } else { "" }));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            // Texte qui n'est pas de l'UTF-8.
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                warnings.push(format!("Réglages ignorés, fichier abîmé : {}", path.display()));
            }
            Err(e) => return Err(format!("{} : {e}", path.display())),
        }
        Ok(Self { path, values, changed: false })
    }

    fn save(&mut self) -> Result<(), String> {
        let mut root = toml::Table::new();
        for (k, v) in &self.values {
            let v = match v {
                Value::Bool(b) => toml::Value::Boolean(*b),
                Value::Int(i) => toml::Value::Integer(*i),
                Value::Float(f) => toml::Value::Float(*f),
                Value::Text(t) => toml::Value::String(t.clone()),
            };
            let (section, name) = k.split_once('.').unwrap_or(("divers", k));
            if let toml::Value::Table(t) = root.entry(section).or_insert_with(|| toml::Table::new().into()) {
                t.insert(name.into(), v);
            }
        }
        write_atomic(&self.path, root.to_string().as_bytes()).map_err(|e| format!("{} : {e}", self.path.display()))?;
        self.changed = false;
        Ok(())
    }
}

fn flatten(prefix: &str, t: &toml::Table, out: &mut BTreeMap<String, Value>) {
    for (k, v) in t {
        let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
        let v = match v {
            toml::Value::Table(t) => {
                flatten(&key, t, out);
                continue;
            }
            toml::Value::Boolean(b) => Value::Bool(*b),
            toml::Value::Integer(i) => Value::Int(*i),
            toml::Value::Float(f) => Value::Float(*f),
            toml::Value::String(s) => Value::Text(s.clone()),
            _ => continue,
        };
        out.insert(key, v);
    }
}

/// Un niveau qui change quelque chose : son fichier, son nom, combien de réglages.
#[derive(Clone)]
pub struct Owned { pub scope: Scope, pub path: PathBuf, pub name: String, pub system: String, pub keys: Vec<String> }

pub struct Config {
    dirs_root: PathBuf,
    layers: [Layer; 4],
    /// Nom du dossier du jeu en cours.
    folder: String,
    /// La console n'a qu'un dossier de jeux : pour le joueur, c'est la même chose.
    /// Leurs deux fichiers se lisent et se changent comme un seul niveau.
    pub one: bool,
    /// Shader habituel de la console en cours.
    usual: Option<&'static str>,
    /// Profil choisi au lancement ou dans le menu : passe avant les autres niveaux.
    profile: Option<(String, Layer)>,
    /// Valeurs passées en ligne de commande : prioritaires, jamais enregistrées.
    pub forced: BTreeMap<String, Value>,
    pub defs: Vec<&'static SettingDef>,
    /// Boutons de la console en cours.
    buttons: &'static [Button],
    /// Fichiers effacés par la dernière remise à zéro, pour pouvoir y revenir.
    wiped: Vec<(PathBuf, String)>,
    /// À montrer à l'utilisateur.
    pub warnings: Vec<String>,
}

/// Les réglages communs, ceux de la console, et la résolution des autres : elle se règle aussi depuis « Tous les jeux ».
fn every(core: &'static [SettingDef]) -> Vec<&'static SettingDef> {
    let fine = crate::ui::plan::fine().filter(|d| !core.iter().any(|c| c.key == d.key));
    crate::options::OPTIONS.iter().chain(core).chain(fine).collect()
}

impl Config {
    pub fn load(dirs: &Dirs) -> Result<Self, String> {
        let mut warnings = vec![];
        Ok(Self {
            dirs_root: dirs.root.clone(),
            layers: [Layer::load(dirs.root.join("config.toml"), &mut warnings)?, Layer::default(), Layer::default(), Layer::default()],
            folder: String::new(),
            one: false,
            usual: None,
            profile: None,
            forced: BTreeMap::new(),
            defs: every(&[]),
            buttons: &[],
            warnings,
            wiped: vec![],
        })
    }

    pub fn open_game(&mut self, system: &str, game: &str, folder: Option<&Path>, core: &'static [SettingDef]) -> Result<(), String> {
        // Un disque plein n'empêche ni de jouer, ni de lire les bons réglages.
        if let Err(e) = self.flush() {
            self.warnings.push(format!("Réglages non enregistrés, {e}"));
        }
        let w = &mut self.warnings;
        self.layers[1] = Layer::load(self.dirs_root.join("systems").join(format!("{system}.toml")), w)?;
        self.layers[2] = match folder {
            Some(d) => Layer::load(self.dirs_root.join("folders").join(folder_file(d)), w)?,
            None => Layer::default(),
        };
        self.folder = folder.map(folder_name).unwrap_or_default();
        self.usual = crate::ui::presets::usual(system).filter(|p| self.dirs_root.join("shaders").join(p).exists());
        self.layers[3] = if game.is_empty() { Layer::default() } else { Layer::load(self.dirs_root.join("games").join(system).join(format!("{game}.toml")), w)? };
        self.defs = every(core);
        self.buttons = crate::game::systems().find(|s| s.info.id == system).map_or(&[], |s| s.info.buttons);
        Ok(())
    }

    /// Plus de jeu ni de dossier : seuls restent les réglages de tous les jeux.
    pub fn leave(&mut self) -> Result<(), String> {
        let r = self.flush();
        self.layers[1..].iter_mut().for_each(|l| *l = Layer::default());
        self.folder.clear();
        self.usual = None;
        self.buttons = &[];
        self.defs = every(&[]);
        r
    }

    pub fn def(&self, key: &str) -> Option<&'static SettingDef> {
        self.defs.iter().copied().find(|d| d.key == key)
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn has_scope(&self, s: Scope) -> bool {
        !self.layers[s as usize].path.as_os_str().is_empty()
    }

    /// Le niveau « console » du menu : le dossier de ses jeux, si on le connaît.
    pub fn console(&self) -> Scope {
        if self.has_scope(Scope::Folder) { Scope::Folder } else { Scope::System }
    }
    /// Niveaux ouverts, du plus général au plus précis. Une console et son seul dossier n'en font qu'un.
    pub fn levels(&self) -> Vec<Scope> {
        Scope::ALL.into_iter().filter(|s| self.has_scope(*s) && !(*s == Scope::System && self.one && self.has_scope(Scope::Folder))).collect()
    }
    /// Celui qu'un niveau suit quand il ne dit rien.
    pub fn above(&self, s: Scope) -> Option<Scope> {
        self.levels().into_iter().rfind(|x| (*x as usize) < s as usize)
    }
    /// Fichier d'un niveau ouvert.
    pub fn path(&self, s: Scope) -> &Path {
        &self.layers[s as usize].path
    }
    /// Les niveaux que recouvre celui-ci.
    fn inside(&self, s: Scope) -> &[Layer] {
        &self.layers[if s == Scope::Folder && self.one { 1 } else { s as usize }..=s as usize]
    }
    /// Fichiers à effacer pour qu'un niveau ne change plus rien.
    #[cfg(test)]
    pub fn files(&self, s: Scope) -> Vec<PathBuf> {
        self.inside(s).iter().filter(|l| !l.values.is_empty()).map(|l| l.path.clone()).collect()
    }
    /// Donne à un niveau les réglages d'autres fichiers, à la place des siens. Ce qui
    /// n'existe que sur une console reste tel quel.
    pub fn adopt(&mut self, scope: Scope, from: &[PathBuf]) -> Result<(), String> {
        let shared = |k: &str| k.starts_with(SHADER_PARAM) || crate::options::OPTIONS.iter().any(|d| d.key == k);
        let mut new = BTreeMap::new();
        for p in from {
            let l = Layer::load(p.clone(), &mut self.warnings)?;
            if l.values.contains_key("shader.preset") { new.retain(|k: &String, _| !k.starts_with(SHADER_PARAM)) }
            new.extend(l.values.into_iter().filter(|(k, _)| shared(k)));
        }
        let old: Vec<String> = self.inside(scope).iter().flat_map(|l| l.values.keys()).filter(|k| shared(k)).cloned().collect();
        old.iter().try_for_each(|k| self.set(scope, k, None))?;
        // Choisir un shader oublie ses réglages : il passe donc avant eux.
        new.remove_entry("shader.preset").into_iter().chain(new).try_for_each(|(k, v)| self.set(scope, &k, Some(v)))
    }

    /// Valeurs vues depuis un niveau : les niveaux plus précis sont ignorés.
    pub fn view(&self, scope: Scope) -> Settings {
        let mut out = Settings(self.defs.iter().map(|d| (d.key.to_string(), d.default())).collect());
        if let Some(p) = self.usual.filter(|_| scope != Scope::Global) {
            out.0.insert("shader.preset".into(), Value::Text(p.into()));
        }
        for l in &self.layers[..=scope as usize] {
            self.merge(&mut out, &l.values);
        }
        if scope != Scope::Global { self.share(&mut out) }
        out
    }

    /// Sur une console à quatre gâchettes, elles servent au jeu : les raccourcis
    /// posés sur les mêmes boutons se font alors en tenant Select.
    fn share(&self, s: &mut Settings) {
        let used: Vec<String> = [Button::L2, Button::R2, Button::L3, Button::R3].iter().filter(|b| self.buttons.contains(b))
            .map(|b| s.text(&format!("pad.{}", crate::options::button_name(*b))).to_string()).filter(|t| !t.is_empty()).collect();
        for (k, v) in &mut s.0 {
            if let Value::Text(t) = v && k.starts_with("hot.") && k.ends_with("_pad") && used.contains(t) {
                *t = format!("pad:Select+{t}");
            }
        }
    }

    pub fn effective(&self) -> Settings {
        let mut out = self.view(Scope::Game);
        if let Some((_, l)) = &self.profile {
            self.merge(&mut out, &l.values);
        }
        self.merge(&mut out, &self.forced);
        self.share(&mut out);
        // Sans choix, un jeu PSP parle la langue des menus.
        if out.text("psp.lang") == "auto" {
            let lang = Value::Text(out.text("ui.lang").into());
            out.0.insert("psp.lang".into(), lang);
        }
        out
    }

    fn merge(&self, out: &mut Settings, values: &BTreeMap<String, Value>) {
        // Changer de shader à un niveau annule les réglages du shader précédent.
        if values.contains_key("shader.preset") {
            out.0.retain(|k, _| !k.starts_with(SHADER_PARAM));
        }
        for (k, v) in values {
            if let Some(v) = self.def(k).and_then(|d| d.sanitize(v)) {
                out.0.insert(k.clone(), v);
            } else if k.starts_with(SHADER_PARAM) {
                out.0.insert(k.clone(), v.clone());
            }
        }
    }

    /// Un réglage remis comme il serait sans ce niveau ne change rien : il ne compte pas.
    /// Sauf le shader : « aucun » remplace celui que chaque console aurait d'elle-même,
    /// et le même shader choisi ici oublie les réglages faits plus haut.
    fn differs(&self, scope: Scope, key: &str, v: &Value) -> bool {
        let first = if scope == Scope::Folder && self.one { 1 } else { scope as usize };
        let above = &self.layers[..first];
        if key == "shader.preset" && (scope == Scope::Global || above.iter().any(|l| l.values.keys().any(|k| k.starts_with(SHADER_PARAM)))) {
            return true;
        }
        let Some(d) = self.def(key) else { return true };
        let usual = self.usual.filter(|_| key == "shader.preset").map(|p| Value::Text(p.into()));
        let base = above.iter().rev().find_map(|l| l.values.get(key).and_then(|v| d.sanitize(v))).or(usual).unwrap_or_else(|| d.default());
        d.sanitize(v).is_none_or(|v| v != base)
    }

    pub fn is_set(&self, scope: Scope, key: &str) -> bool {
        self.inside(scope).iter().any(|l| l.values.get(key).is_some_and(|v| self.differs(scope, key, v)))
    }

    fn profile_path(&self, name: &str) -> Result<PathBuf, String> {
        // Le nom peut venir d'un frontend : il ne doit pas sortir du dossier.
        let bad = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
        if name.trim().is_empty() || name.starts_with('.') || name.contains(bad) {
            return Err(format!("nom de profil refusé : {name}"));
        }
        Ok(self.dirs_root.join("profiles").join(format!("{name}.toml")))
    }

    pub fn profiles(&self) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(self.dirs_root.join("profiles")).into_iter().flatten().flatten()
            .map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned())).collect();
        v.sort();
        v
    }
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_ref().map(|p| p.0.as_str())
    }
    pub fn use_profile(&mut self, name: Option<&str>) -> Result<(), String> {
        self.profile = None;
        if let Some(n) = name {
            // Un frontend ne permet pas toujours les espaces ni les majuscules.
            let plain = |t: &str| t.to_lowercase().replace(['_', '-'], " ");
            let same = (!self.profile_path(n)?.exists()).then(|| self.profiles().into_iter().find(|p| plain(p) == plain(n))).flatten();
            let n = same.as_deref().unwrap_or(n);
            let path = self.profile_path(n)?;
            if !path.exists() {
                return Err(format!("profil introuvable : {n}"));
            }
            self.profile = Some((n.into(), Layer::load(path, &mut self.warnings)?));
        }
        Ok(())
    }

    /// Enregistre tout ce qui diffère des valeurs d'origine ou des autres niveaux,
    /// puis utilise ce profil : il redonne exactement les réglages en cours.
    pub fn save_profile(&mut self, name: &str) -> Result<(), String> {
        let below = self.view(Scope::Game);
        let values = self.effective().0.into_iter()
            .filter(|(k, v)| self.def(k).is_none_or(|d| d.default() != *v) || below.0.get(k) != Some(v)).collect();
        let mut l = Layer { path: self.profile_path(name)?, values, changed: true };
        l.save()?;
        self.profile = Some((name.into(), l));
        Ok(())
    }

    pub fn erase_profile(&mut self, name: &str) -> Result<(), String> {
        std::fs::remove_file(self.profile_path(name)?).map_err(|e| format!("profil {name} : {e}"))?;
        if self.profile() == Some(name) {
            self.profile = None;
        }
        Ok(())
    }

    /// Un choix fait dans le menu l'emporte, pour cette partie, sur le lancement.
    pub fn release(&mut self, key: &str) {
        self.forced.remove(key);
        if let Some((_, l)) = &mut self.profile {
            l.values.remove(key);
        }
    }

    /// `None` retire le réglage de ce niveau : il reprend la valeur du niveau supérieur.
    pub fn set(&mut self, scope: Scope, key: &str, value: Option<Value>) -> Result<(), String> {
        // Le jeu ou la console vient d'être quitté : ce niveau n'a plus de fichier.
        if !self.has_scope(scope) {
            return Ok(());
        }
        let mut scope = scope;
        if scope == Scope::Folder && self.one {
            // Un seul des deux fichiers garde le choix : celui de la console.
            let l = &mut self.layers[2];
            if key == "shader.preset" { l.values.retain(|k, _| !k.starts_with(SHADER_PARAM)) }
            l.changed |= l.values.remove(key).is_some();
            scope = Scope::System;
        }
        let l = &mut self.layers[scope as usize];
        if key == "shader.preset" {
            l.values.retain(|k, _| !k.starts_with(SHADER_PARAM));
        }
        l.changed = true;
        l.values.remove(key);
        // Revenu comme avant : ce niveau n'a plus rien à dire, il suit de nouveau les autres.
        if let Some(v) = value && self.differs(scope, key, &v) {
            self.layers[scope as usize].values.insert(key.into(), v);
        }
        Ok(())
    }

    /// Nombre de réglages gardés à ce niveau.
    pub fn count(&self, scope: Scope) -> usize {
        self.inside(scope).iter().flat_map(|l| &l.values).filter(|(k, v)| self.differs(scope, k, v)).map(|x| x.0).collect::<std::collections::BTreeSet<_>>().len()
    }

    /// Fichier des réglages d'un dossier de jeux.
    pub fn folder_path(&self, dir: &Path) -> PathBuf {
        self.dirs_root.join("folders").join(folder_file(dir))
    }

    /// Comme `differs`, pour le fichier d'une console qui n'est pas ouverte.
    fn beside(&self, key: &str, v: &Value) -> bool {
        let def = self.def(key).or_else(|| crate::game::systems().flat_map(|s| s.info.settings).find(|d| d.key == key));
        key == "shader.preset" || def.is_none_or(|d| self.layers[0].values.get(key).cloned().unwrap_or_else(|| d.default()) != *v)
    }

    /// Tous les niveaux qui changent quelque chose, du plus général au plus précis.
    pub fn owned(&self) -> Vec<Owned> {
        let files = |d: PathBuf| {
            let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
            v.sort();
            v
        };
        let mut all = vec![(Scope::Global, self.dirs_root.join("config.toml"), String::new())];
        all.extend(files(self.dirs_root.join("systems")).into_iter().map(|p| (Scope::System, p, String::new())));
        all.extend(files(self.dirs_root.join("folders")).into_iter().map(|p| (Scope::Folder, p, String::new())));
        for d in files(self.dirs_root.join("games")) {
            let sys = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
            all.extend(files(d).into_iter().map(|p| (Scope::Game, p, sys.clone())));
        }
        // Un niveau tout juste modifié n'est pas encore sur le disque.
        for (s, l) in Scope::ALL.into_iter().zip(&self.layers) {
            if !l.values.is_empty() && !all.iter().any(|a| a.1 == l.path) {
                let sys = l.path.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy().into_owned();
                all.push((s, l.path.clone(), if s == Scope::Game { sys } else { String::new() }));
            }
        }
        all.sort_by_key(|a| a.0 as usize);
        all.into_iter().filter(|a| a.1.extension().is_some_and(|e| e == "toml")).filter_map(|(scope, path, system)| {
            let keys: Vec<String> = match self.layers.iter().find(|l| l.path == path) {
                Some(l) => l.values.iter().filter(|(k, v)| self.differs(scope, k, v)).map(|x| x.0.clone()).collect(),
                None => Layer::load(path.clone(), &mut vec![]).map_or(vec![], |l| l.values.into_iter().filter(|(k, v)| scope != Scope::System || self.beside(k, v)).map(|x| x.0).collect()),
            };
            let stem = path.file_stem()?.to_string_lossy().into_owned();
            let name = if scope == Scope::Folder { stem.rsplit_once('-').map_or(stem.clone(), |x| x.0.into()) } else { stem.clone() };
            (!keys.is_empty()).then(|| Owned { scope, system: if scope == Scope::System { stem } else { system }, name, path, keys })
        }).collect()
    }

    /// Remet ces niveaux comme à l'origine. `restore` les retrouve.
    pub fn wipe(&mut self, paths: &[PathBuf]) -> Result<(), String> {
        self.flush()?;
        self.wiped.clear();
        for p in paths {
            let text = std::fs::read_to_string(p).map_err(|e| format!("{} : {e}", p.display()))?;
            std::fs::remove_file(p).map_err(|e| format!("{} : {e}", p.display()))?;
            self.wiped.push((p.clone(), text));
            for l in self.layers.iter_mut().filter(|l| l.path == *p) {
                (l.values, l.changed) = (BTreeMap::new(), false);
            }
        }
        Ok(())
    }
    pub fn wiped(&self) -> usize {
        self.wiped.len()
    }
    pub fn restore(&mut self) -> Result<(), String> {
        self.flush()?;
        while let Some((p, text)) = self.wiped.last() {
            write_atomic(p, text.as_bytes()).map_err(|e| format!("{} : {e}", p.display()))?;
            for l in self.layers.iter_mut().filter(|l| l.path == *p) {
                *l = Layer::load(p.clone(), &mut self.warnings)?;
            }
            self.wiped.pop();
        }
        Ok(())
    }

    /// Enregistre ce qui a changé. Pas à chaque `set` : un curseur en envoie des dizaines par seconde.
    pub fn flush(&mut self) -> Result<(), String> {
        // Un fichier qui refuse ne doit pas empêcher les autres d'être enregistrés.
        self.layers.iter_mut().filter(|l| l.changed).map(|l| l.save()).fold(Ok(()), |all, r| all.and(r))
    }

    /// `clé=valeur` venu de la ligne de commande.
    pub fn force(&mut self, text: &str) -> Result<(), String> {
        let (k, v) = text.split_once('=').ok_or(format!("attendu clé=valeur : {text}"))?;
        let parsed = v.parse::<bool>().map(Value::Bool)
            .or_else(|_| v.parse::<i64>().map(Value::Int))
            .or_else(|_| v.parse::<f64>().map(Value::Float))
            .unwrap_or_else(|_| Value::Text(v.into()));
        // Un texte peut ressembler à un nombre : la définition tranche.
        let text = Value::Text(v.into());
        let v = match self.def(k) {
            Some(d) => d.sanitize(&parsed).or_else(|| d.sanitize(&text)).ok_or(format!("valeur refusée pour {k} : {v}"))?,
            None if k.starts_with(SHADER_PARAM) => parsed,
            None => return Err(format!("réglage inconnu : {k}")),
        };
        self.forced.insert(k.into(), v);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les gâchettes servent au jeu : accélérer demande alors de tenir Select.
    #[test]
    fn shortcuts_leave_the_triggers_to_the_game() {
        let root = std::env::temp_dir().join(format!("multiemurust-gachettes-{}", std::process::id()));
        let mut c = Config::load(&Dirs { root: root.clone() }).unwrap();
        assert_eq!(c.effective().text("hot.fast_pad"), "pad:RightTrigger2");
        c.open_game("psx", "x", None, &[]).unwrap();
        assert_eq!((c.effective().text("hot.fast_pad"), c.effective().text("pad.r2")), ("pad:Select+pad:RightTrigger2", "pad:RightTrigger2"));
        c.open_game("snes", "x", None, &[]).unwrap();
        assert_eq!(c.effective().text("hot.fast_pad"), "pad:RightTrigger2");
    }

    #[test]
    fn each_console_has_its_own_shader_until_one_is_chosen() {
        let root = std::env::temp_dir().join(format!("multiemurust-usual-{}", std::process::id()));
        for f in ["crt/crt-guest-advanced-fast.slangp", "handheld/lcd1x.slangp"] {
            write_atomic(&root.join("shaders").join(f), b"").unwrap();
        }
        let mut c = Config::load(&Dirs { root: root.clone() }).unwrap();
        let now = |c: &Config| c.effective().text("shader.preset").to_string();
        c.open_game("snes", "a", None, &[]).unwrap();
        assert_eq!(now(&c), "crt/crt-guest-advanced-fast.slangp");
        c.open_game("gba", "a", None, &[]).unwrap();
        assert_eq!(now(&c), "handheld/lcd1x.slangp");
        // Fichier absent : aucun shader, et pas d'erreur.
        c.open_game("gg", "a", None, &[]).unwrap();
        assert_eq!(now(&c), "");
        c.open_game("gba", "a", None, &[]).unwrap();
        c.set(Scope::Global, "shader.preset", Some(Value::Text("x.slangp".into()))).unwrap();
        assert_eq!(now(&c), "x.slangp");
        c.leave().unwrap();
        c.set(Scope::Global, "shader.preset", None).unwrap();
        assert_eq!(now(&c), "");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_setting_without_a_file_never_blocks_the_others() {
        let root = std::env::temp_dir().join(format!("multiemurust-quitte-{}", std::process::id()));
        let mut c = Config::load(&Dirs { root: root.clone() }).unwrap();
        c.open_game("gba", "", None, &[]).unwrap();
        c.leave().unwrap();
        // L'écran du bas peut encore envoyer un réglage de la console quittée.
        c.set(Scope::System, "emu.rewind", Some(Value::Bool(false))).unwrap();
        c.set(Scope::Global, "emu.rewind", Some(Value::Bool(true))).unwrap();
        c.flush().unwrap();
        c.open_game("nes", "", None, &[]).unwrap();
        assert!(c.has_scope(Scope::System) && c.count(Scope::System) == 0 && c.warnings.is_empty());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_setting_put_back_is_no_longer_counted() {
        let root = std::env::temp_dir().join(format!("multiemurust-remis-{}", std::process::id()));
        let mut c = Config::load(&Dirs { root: root.clone() }).unwrap();
        c.open_game("gb", "Jeu", Some(Path::new("/x/Game-Boy")), &[]).unwrap();
        c.set(Scope::Global, "audio.volume", Some(Value::Int(80))).unwrap();
        for s in [Scope::System, Scope::Folder, Scope::Game] {
            c.set(s, "audio.volume", Some(Value::Int(30))).unwrap();
            assert_eq!((c.count(s), c.view(s).int("audio.volume")), (1, 30));
            c.set(s, "audio.volume", Some(Value::Int(80))).unwrap();
            assert_eq!((c.count(s), c.is_set(s, "audio.volume"), c.view(s).int("audio.volume")), (0, false, 80));
        }
        // La valeur d'origine reste un vrai choix quand le réglage commun en a une autre.
        c.set(Scope::Game, "audio.volume", Some(Value::Int(100))).unwrap();
        assert_eq!((c.count(Scope::Game), c.effective().int("audio.volume")), (1, 100));
        // Rien de gardé : la suite des réglages communs s'applique.
        c.set(Scope::Game, "audio.volume", None).unwrap();
        c.set(Scope::Global, "audio.volume", Some(Value::Int(60))).unwrap();
        assert_eq!(c.effective().int("audio.volume"), 60);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_reset_touches_one_level_and_can_be_undone() {
        let root = std::env::temp_dir().join(format!("multiemurust-raz-{}", std::process::id()));
        let mut c = Config::load(&Dirs { root: root.clone() }).unwrap();
        c.open_game("gb", "Jeu", Some(Path::new("/x/Game-Boy")), &[]).unwrap();
        for (i, s) in Scope::ALL.into_iter().enumerate() {
            c.set(s, "audio.volume", Some(Value::Int(10 + i as i64))).unwrap();
        }
        let all = c.owned();
        assert_eq!(all.iter().map(|o| (o.scope, o.name.as_str(), o.keys.len())).collect::<Vec<_>>(),
            [(Scope::Global, "config", 1), (Scope::System, "gb", 1), (Scope::Folder, "Game-Boy", 1), (Scope::Game, "Jeu", 1)]);
        c.set(Scope::Global, "video.fps", Some(Value::Bool(false))).unwrap();
        assert_eq!((c.count(Scope::Global), c.is_set(Scope::Global, "video.fps")), (1, false));
        c.wipe(&[all[3].path.clone(), all[2].path.clone()]).unwrap();
        assert_eq!((c.effective().int("audio.volume"), c.owned().len(), c.wiped()), (11, 2, 2));
        c.restore().unwrap();
        assert_eq!((c.effective().int("audio.volume"), c.owned().len(), c.wiped()), (13, 4, 0));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn layers_override_and_reload() {
        let root = std::env::temp_dir().join(format!("multiemurust-test-{}", std::process::id()));
        let dirs = Dirs { root: root.clone() };
        let core = systems::all().next().unwrap().info.settings;
        let open = || {
            let mut c = Config::load(&dirs).unwrap();
            c.open_game("gb", "Jeu", None, core).unwrap();
            c
        };
        let mut c = open();
        c.set(Scope::Global, "shader.preset", Some(Value::Text("a.slangp".into()))).unwrap();
        c.set(Scope::Global, "shader.param.X", Some(Value::Float(2.0))).unwrap();
        c.set(Scope::System, "audio.volume", Some(Value::Int(50))).unwrap();
        c.set(Scope::Game, "audio.volume", Some(Value::Int(9999))).unwrap();
        c.flush().unwrap();
        let mut c = open();
        let e = c.effective();
        assert_eq!((e.int("audio.volume"), e.float("shader.param.X")), (200, 2.0));
        assert_eq!(c.view(Scope::System).int("audio.volume"), 50);
        c.set(Scope::Game, "audio.volume", None).unwrap();
        c.set(Scope::Game, "shader.preset", Some(Value::Text("b.slangp".into()))).unwrap();
        c.flush().unwrap();
        let e = open().effective();
        assert_eq!((e.int("audio.volume"), e.0.contains_key("shader.param.X")), (50, false));
        assert!(c.force("gb.palette=rien").is_err() && c.force("gb.palette=grey").is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Une console et son seul dossier de jeux ne font qu'un pour le joueur.
    #[test]
    fn a_console_and_its_only_folder_are_one_level() {
        let root = std::env::temp_dir().join(format!("multiemurust-seul-{}", std::process::id()));
        let dirs = Dirs { root: root.clone() };
        let core = systems::all().next().unwrap().info.settings;
        let mut c = Config::load(&dirs).unwrap();
        c.open_game("gb", "", Some(Path::new("/jeux/gb")), core).unwrap();
        c.set(Scope::System, "audio.volume", Some(Value::Int(20))).unwrap();
        c.set(Scope::System, "video.gamma", Some(Value::Int(75))).unwrap();
        c.set(Scope::Folder, "audio.volume", Some(Value::Int(30))).unwrap();
        c.set(Scope::Folder, "video.contrast", Some(Value::Int(149))).unwrap();
        c.one = true;
        assert_eq!(c.console(), Scope::Folder);
        assert!(["audio.volume", "video.gamma", "video.contrast"].iter().all(|k| c.is_set(Scope::Folder, k)));
        assert_eq!((c.count(Scope::Folder), c.view(Scope::Folder).int("audio.volume")), (3, 30));
        // Changer, puis retirer : l'ancien choix de l'autre fichier ne revient pas.
        c.set(Scope::Folder, "audio.volume", Some(Value::Int(50))).unwrap();
        assert_eq!((c.count(Scope::Folder), c.view(Scope::Folder).int("audio.volume")), (3, 50));
        c.set(Scope::Folder, "audio.volume", None).unwrap();
        assert_eq!((c.count(Scope::Folder), c.view(Scope::Folder).int("audio.volume")), (2, 100));
        c.flush().unwrap();
        // Une autre console prend les mêmes, sauf ce qui n'existe que sur la première.
        c.set(Scope::Folder, "gb.palette", Some(Value::Text("custom".into()))).unwrap();
        c.flush().unwrap();
        let from = c.files(Scope::Folder);
        let mut d = Config::load(&dirs).unwrap();
        let nes = systems::all().find(|s| s.info.id == "nes").unwrap().info;
        d.open_game("nes", "", Some(Path::new("/jeux/nes")), nes.settings).unwrap();
        d.one = true;
        d.set(Scope::Folder, "audio.mono", Some(Value::Bool(true))).unwrap();
        d.adopt(Scope::Folder, &from).unwrap();
        assert!(d.count(Scope::Folder) == 2 && !d.view(Scope::Folder).bool("audio.mono"));
        assert_eq!((d.view(Scope::Folder).int("video.gamma"), d.view(Scope::Folder).int("video.contrast")), (75, 149));
        c.wipe(&from).unwrap();
        assert_eq!(c.count(Scope::Folder), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folder_sits_between_system_and_game() {
        let root = std::env::temp_dir().join(format!("multiemurust-dossier-{}", std::process::id()));
        let dirs = Dirs { root: root.clone() };
        let core = systems::all().next().unwrap().info.settings;
        let open = |game: &str, d: Option<&str>| {
            let mut c = Config::load(&dirs).unwrap();
            c.open_game("gb", game, d.map(Path::new), core).unwrap();
            c
        };
        let volume = |c: &Config| c.effective().int("audio.volume");
        let mut c = open("A", Some("/jeux/Hacks"));
        assert_eq!(c.folder(), "Hacks");
        c.set(Scope::System, "audio.volume", Some(Value::Int(20))).unwrap();
        c.set(Scope::Folder, "audio.volume", Some(Value::Int(30))).unwrap();
        c.flush().unwrap();
        // Un autre jeu du dossier en profite ; un dossier de même nom ailleurs, non.
        assert_eq!(volume(&open("B", Some("/jeux/Hacks/"))), 30);
        assert_eq!(volume(&open("B", Some("/autre/Hacks"))), 20);
        let mut c = open("B", None);
        assert!(volume(&c) == 20 && !c.has_scope(Scope::Folder) && c.has_scope(Scope::Game));
        c = open("B", Some("/jeux/Hacks"));
        c.set(Scope::Game, "audio.volume", Some(Value::Int(40))).unwrap();
        assert_eq!((volume(&c), c.view(Scope::Folder).int("audio.volume")), (40, 30));
        // Copie faite par Android : le dossier d'origine est noté à côté.
        std::fs::create_dir_all(&root).unwrap();
        let rom = root.join("a.gb");
        assert_eq!(folder_of(&rom).unwrap().file_name(), root.file_name());
        std::fs::write(root.join("a.gb.dossier"), "/jeux/Hacks").unwrap();
        assert_eq!(folder_of(&rom).unwrap(), Path::new("/jeux/Hacks"));
        std::fs::write(root.join("a.gb.dossier"), "").unwrap();
        assert!(folder_of(&rom).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn profile_sits_between_menu_and_command_line() {
        let root = std::env::temp_dir().join(format!("multiemurust-profile-{}", std::process::id()));
        let dirs = Dirs { root: root.clone() };
        let mut c = Config::load(&dirs).unwrap();
        c.set(Scope::Global, "audio.volume", Some(Value::Int(30))).unwrap();
        c.set(Scope::Global, "video.scale", Some(Value::Text("integer".into()))).unwrap();
        c.save_profile("Salon").unwrap();
        c.set(Scope::Global, "audio.volume", Some(Value::Int(70))).unwrap();
        // Remettre une valeur d'origine dans un profil doit aussi se retenir.
        c.force("video.scale=fit").unwrap();
        c.save_profile("Bureau").unwrap();
        c.forced.clear();
        assert_eq!(c.effective().text("video.scale"), "fit");
        c.flush().unwrap();

        let mut c = Config::load(&dirs).unwrap();
        assert_eq!(c.profiles(), ["Bureau", "Salon"]);
        assert_eq!(c.effective().int("audio.volume"), 70);
        c.use_profile(Some("Salon")).unwrap();
        assert_eq!(c.effective().int("audio.volume"), 30);
        c.force("audio.volume=55").unwrap();
        assert_eq!((c.effective().int("audio.volume"), c.effective().text("video.scale")), (55, "integer"));
        c.release("audio.volume");
        assert_eq!(c.effective().int("audio.volume"), 70);
        for bad in ["../config", "", "a/b", "absent"] {
            assert!(c.use_profile(Some(bad)).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn damaged_file_is_kept_aside() {
        let root = std::env::temp_dir().join(format!("multiemurust-abime-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let dirs = Dirs { root: root.clone() };
        // Un fichier retouché dans le Bloc-notes peut commencer par une marque invisible.
        std::fs::write(root.join("config.toml"), "\u{feff}[audio]\nvolume = 30\n").unwrap();
        assert_eq!(Config::load(&dirs).unwrap().effective().int("audio.volume"), 30);
        std::fs::write(root.join("config.toml"), "[audio\nvolume = 30").unwrap();
        let mut c = Config::load(&dirs).unwrap();
        assert_eq!((c.warnings.len(), c.effective().int("audio.volume")), (1, 100));
        c.set(Scope::Global, "audio.volume", Some(Value::Int(40))).unwrap();
        c.flush().unwrap();
        assert_eq!(std::fs::read_to_string(root.join("config.toml.abime")).unwrap(), "[audio\nvolume = 30");
        assert_eq!(Config::load(&dirs).unwrap().effective().int("audio.volume"), 40);
        std::fs::remove_dir_all(root).unwrap();
    }
}
