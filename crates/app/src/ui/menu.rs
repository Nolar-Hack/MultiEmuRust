//! Menu en jeu : un tiroir à gauche, le jeu reste visible à droite. Tout se
//! fait à la manette, au doigt ou à la souris. Les pages de réglages sont
//! construites à partir des définitions : un nouveau réglage dans un cœur
//! apparaît ici sans rien ajouter.

use super::{words, Action, BAD, BrowseFor, Images, Look, TextFor, WARN, ago, body, bold, icon, icons, label, mix, picture_rounded, plan::{self, Section}, presets, slid, Tile, tile, title};
use crate::cheats::{self, Cheats};
use crate::config::{Config, Owned, SHADER_PARAM, Scope};
use crate::game::Slot;
use crate::mine::{Do, List};
use crate::video::Shader;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use emu_core::{Kind, SettingDef, Settings, Value, settings::parse_color};
use std::path::Path;
use std::rc::Rc;

/// Une commande de menu, d'où qu'elle vienne.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key { Up, Down, Left, Right, Ok, Back, Prev, Next, Reset, Alt, /// Lettre d'avant ou d'après, dans une liste de jeux.
    Fore, Aft }

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Page { /// Réglages choisis par le joueur.
    Mine, Speed, Game, States, Image, Sound, Core, Controls, Second, General, /// Dossiers de jeux : fait partie de « Mes jeux », pas des réglages.
    Library }

pub const PAGES: [(Page, &str, &str); 10] = [
    (Page::Game, icon::PAD, "Jeu"),
    (Page::Mine, icon::STAR, "Mes réglages"),
    (Page::Image, icon::SCREEN, "Image"),
    (Page::Sound, icon::SOUND, "Son"),
    (Page::Controls, icon::KEYS, "Commandes"),
    (Page::Speed, icon::FAST, "Vitesse"),
    (Page::States, icon::STATES, "Sauvegardes"),
    (Page::Second, icon::TABLET, "Compagnon"),
    (Page::Core, icon::CHIP, "Console"),
    (Page::General, icon::SLIDERS, "Général"),
];

/// Sous-page ouverte par-dessus une page.
#[derive(Clone)]
enum Sub {
    Choice(&'static SettingDef),
    Color(&'static SettingDef),
    Section(&'static Section),
    /// Groupe de réglages propre à la console.
    Core(&'static str),
    Shader,
    ShaderMore,
    /// Grande famille de shaders, puis famille.
    Group(&'static str),
    Family(usize),
    Styles,
    /// Choisir la console ou le dossier à régler.
    Whom(Scope),
    /// Remettre à zéro un jeu, un dossier, une console ou tout.
    Wipe,
    /// Dire la console d'un dossier.
    Kind(String),
    /// Ce qui sert moins souvent pendant une partie.
    More,
    Profiles,
    /// Changer l'ordre d'une liste, ou ce qu'elle montre.
    Arrange(List),
    Frontend,
    /// Réglages trouvés par la recherche.
    Search,
    /// Réglages changés à ce niveau.
    Changed,
    /// Dossier de shaders, `""` pour la racine.
    Shaders(String),
    Favorites,
    Found,
    Params,
    /// Codes trouvés par leur nom.
    Codes,
    Text(TextFor),
    Cheats,
    /// Codes connus : numéro de la liste.
    Known(usize),
}

impl Sub {
    /// De quoi reconnaître une page ouverte en bas.
    fn id(&self) -> &'static str {
        match self { Sub::Section(s) => s.name, Sub::Core(g) => g, Sub::Styles => "styles", _ => "" }
    }
}

pub struct Menu {
    pub page: Page,
    pub scope: Scope,
    /// Portée choisie à la main ; sinon elle dépend de la rubrique.
    picked: Option<Scope>,
    subs: Vec<(Sub, usize)>,
    cursor: usize,
    /// Page ouverte sur l'écran du bas : celle de la ligne choisie en haut.
    low: Vec<(Sub, usize)>,
    low_cursor: usize,
    low_follow: bool,
    values: Option<(Scope, Rc<Settings>)>,
    low_key: Option<Key>,
    low_hints: Vec<(&'static str, &'static str)>,
    /// La manette règle en bas ; sinon elle choisit en haut.
    inside: bool,
    /// Demandée par la ligne choisie, pendant le dessin.
    lead: Option<Sub>,
    /// Commandes reçues, une par image.
    keys: Vec<Key>,
    /// Multiplie le pas des curseurs quand la direction reste tenue.
    pub boost: i64,
    follow: bool,
    /// Bouton qui attend une confirmation.
    armed: Option<&'static str>,
    /// De même, pour des réglages à effacer.
    doomed: Option<std::path::PathBuf>,
    /// Niveaux qui changent quelque chose, lus une fois par ouverture.
    owned: Option<Vec<Owned>>,
    pub presets: presets::Presets,
    pub search: String,
    /// Réglage cherché.
    pub wanted: String,
    /// Code de triche en train d'être écrit.
    code: String,
    /// Mots cherchés dans les codes connus.
    wanted_code: String,
    pub profile_name: String,
    /// Réglage en attente d'une touche.
    pub capture: Option<&'static str>,
    start: super::start::Start,
    pub focus: Option<Focus>,
    /// Commande tout juste attribuée, qui peut encore devenir une combinaison.
    pub last_capture: Option<&'static str>,
}

/// Ce que le menu affiche, sans pouvoir le modifier directement.
pub struct View<'a> {
    pub cfg: &'a Config,
    pub now: &'a Settings,
    pub look: Look,
    /// Nom du jeu, nom et code de sa console.
    pub game: Option<(&'a str, &'a str, &'a str)>,
    pub core_defs: &'static [SettingDef],
    /// Ce qui n'a de sens que pour cette console ou ce jeu.
    pub aim: plan::Aim,
    pub slots: &'a [Option<Slot>],
    pub slot: u32,
    pub shader: Option<&'a Shader>,
    pub shader_loading: bool,
    pub shader_dir: &'a Path,
    pub favorites: &'a [String],
    pub cheats: Option<&'a Cheats>,
    /// Un chargement peut être annulé ; une sauvegarde, dans tel emplacement.
    pub undo: (bool, Option<u32>),
    pub backups: Option<&'a [Option<Slot>; 3]>,
    /// Temps passé sur ce jeu, en secondes.
    pub played: Option<u64>,
    pub recents: &'a [crate::recents::Recent],
    pub launch: &'a crate::launch::Launch,
    pub fast: bool,
    /// Image du jeu et son numéro, pour la couleur du fond.
    pub frame: Option<(&'a emu_core::Frame, u32)>,
    pub library: &'a crate::library::Library,
    pub covers: &'a crate::covers::Covers,
    pub mine: &'a crate::mine::Mine,
    /// Dernier jeu joué de chaque étagère : son rang et ce qu'on en sait.
    pub lasts: &'a [Option<(usize, crate::recents::Recent)>],
    /// Un jeu tourne ; sinon `game` est seulement celui qu'on règle.
    pub live: bool,
    /// Où le jeu reste visible, en points.
    pub hole: Option<Rect>,
    /// Un second écran donne le détail de la ligne choisie.
    pub helped: bool,
    /// Le compagnon reste visible au-dessus du détail.
    pub sheet: bool,
    /// Charge de l'appareil, et s'il est branché.
    pub battery: Option<(u8, bool)>,
    /// Le dernier geste venait du doigt.
    pub by_touch: bool,
}

/// La ligne choisie, pour l'écran du bas.
#[derive(Clone)]
pub struct Focus {
    pub page: Page,
    pub icon: &'static str,
    pub section: String,
    pub title: String,
    pub help: String,
    pub def: Option<&'static SettingDef>,
    pub slot: Option<usize>,
    pub scope: Scope,
    /// Peut-on choisir pour qui ?
    pub scoped: bool,
}

/// Ce que montre l'écran du bas pendant qu'on est dans le menu.
#[derive(Clone, Copy, PartialEq)]
pub enum Below { Companion, Game, Detail, /// Le compagnon, avec l'explication par-dessus.
    Sheet }

pub fn scope_name(s: Scope, v: &View) -> String {
    match (s, v.game) {
        (Scope::Global, _) => "Tous les jeux".to_string(),
        (Scope::System, Some((_, sys, _))) => sys.to_string(),
        (Scope::System, None) => "Console".into(),
        (Scope::Folder, _) => format!("Dossier {}", crate::library::short(v.cfg.folder())),
        (Scope::Game, _) => "Ce jeu".into(),
    }
}

/// Couleur du fond : le jeu en cours, sinon l'image donnée.
pub fn blur(ui: &Ui, v: &View, images: &mut Images, last: Option<&std::sync::Arc<companion::Picture>>) -> Option<egui::TextureHandle> {
    match (v.frame, last) {
        (Some((f, tick)), _) if f.pixels.len() >= f.width * f.height && f.width > 0 =>
            Some(images.get(ui.ctx(), "fond", tick as u64, false, || super::tiny((f.width, f.height), |i| [f.pixels[i][0], f.pixels[i][1], f.pixels[i][2]], (12, 8)))),
        (_, Some(img)) => Some(super::blurred(images, ui.ctx(), img)),
        _ => None,
    }
}

impl Menu {
    /// Image du jeu mis en avant sur l'accueil.
    pub fn picture<'a>(&self, v: &View<'a>) -> Option<&'a std::sync::Arc<companion::Picture>> {
        v.recents.get(self.start.card()).and_then(|r| r.picture.as_ref()).filter(|_| v.game.is_none())
    }
}

/// Ce qui est arrivé à une ligne.
#[derive(Default)]
struct Hit { /// Point touché : seul ce qui s'y trouve agit.
    tap: Option<egui::Pos2>, ok: bool, step: i64, reset: bool, alt: bool, pin: bool, /// Appui long.
    long: bool, focused: bool, rect: Option<Rect> }

/// Suite de lignes parcourue au curseur.
struct Rows<'a> {
    ui: &'a mut Ui,
    look: Look,
    n: usize,
    cursor: &'a mut usize,
    key: Option<Key>,
    follow: bool,
    help: Option<String>,
    hints: Vec<(&'static str, &'static str)>,
    /// La dernière ligne a la main ; nom de celle qui l'a.
    hot: bool,
    named: std::cell::RefCell<String>,
    /// Réglage ou état sous le curseur.
    def: Option<&'static SettingDef>,
    slot: Option<usize>,
    cols: Option<Cols>,
    /// Hauteur de chaque bloc, et s'il s'agit d'un titre.
    items: Vec<(f32, bool)>,
    /// Place de chaque ligne et sa colonne.
    spots: Vec<(f32, usize)>,
    /// Changer de colonne.
    hop: bool,
    /// Écran du bas : chaque réglage porte son explication.
    low: bool,
    /// La manette est sur l'autre écran : ici, la ligne choisie reste marquée, sans plus.
    away: bool,
}

/// Deux colonnes : la première s'arrête avant le bloc `cut`.
struct Cols { at: egui::Pos2, w: f32, y: [f32; 2], cut: usize }

/// Où couper la liste pour deux colonnes de même hauteur, de préférence avant un titre.
fn cut(items: &[(f32, bool)]) -> usize {
    let total: f32 = items.iter().map(|i| i.0).sum();
    let mut best = (f32::MAX, items.len());
    let mut above = 0.0;
    for k in 1..items.len() {
        above += items[k - 1].0;
        let cost = above.max(total - above) + if items[k].1 { 0.0 } else { 100.0 } + if items[k - 1].1 { 1000.0 } else { 0.0 };
        if cost < best.0 {
            best = (cost, k);
        }
    }
    best.1
}

/// Hauteur d'une ligne, avec l'espace qui la sépare des autres.
const ROW: f32 = 52.0;
const SPACE: f32 = 3.0;
/// Haut du contenu, sous le titre et les rubriques.
const TOP: f32 = 176.0;
/// Entre la liste et la grande image.
const GAP: f32 = 26.0;

/// À quoi sert une ligne qui n'est pas un réglage.
fn tell(row: &str, p: Page) -> &'static str {
    let is = |t: &str| row.starts_with(t);
    match row {
        "" => about(p),
        "Tous les jeux" => "Ce que vous changerez ensuite vaudra partout, sauf là où une console, un dossier ou un jeu a son propre choix.",
        "Un seul dossier…" => "Pour donner ses propres réglages à un seul de vos dossiers de jeux.",
        "Reprendre" => "Revenir au jeu, là où il s'est arrêté.",
        "Sauvegarder ici" => "Garde une copie de la partie à cet instant précis.",
        "Reprendre la sauvegarde" => "Revient au moment de la dernière sauvegarde de cet emplacement. On peut ensuite annuler.",
        "Autres actions" => "Avance rapide, capture d'écran, redémarrage, traduction, autre jeu.",
        "Avance rapide" => "Le jeu accélère jusqu'à ce qu'on la coupe.",
        "Capture d'écran" => "Enregistre l'image du jeu.",
        "Codes de triche" => "Des codes connus pour ce jeu, ou les vôtres.",
        "Redémarrer la console" => "Comme le bouton Reset : ce qui n'est pas sauvegardé est perdu.",
        "Retour à l'accueil" => "Ferme le jeu et montre les derniers joués.",
        "Quitter" => "Ferme MultiEmuRust.",
        "Shader" => "Imite un vieil écran : télévision, Game Boy, borne d'arcade…",
        "Style tout prêt" => "Change toute l'allure de l'image d'un seul toucher.",
        "Chercher un réglage…" => "Écrivez un mot : volume, carte, vibration…",
        "Réglages modifiés" => "Tout ce que vous avez changé, au même endroit, pour le revoir ou le remettre d'origine.",
        "Annuler la remise à zéro" => "Remet les réglages tels qu'ils étaient juste avant. Possible tant que MultiEmuRust reste ouvert.",
        "Remettre à zéro…" => "Pour un jeu, un dossier, une console ou tout. Vous choisissez, et vous pouvez annuler.",
        "Lancer depuis Cocoon" => "Crée les fichiers qui permettent à Cocoon ou Daijishō de lancer MultiEmuRust avec vos options.",
        "Choisir une console…" => "Chaque console a ses propres réglages.",
        "Annuler le chargement" => "Revient à la partie telle qu'elle était juste avant.",
        "Annuler la dernière sauvegarde" => "Remet la sauvegarde d'avant, que vous venez de remplacer.",
        "Recommencer sa carte" => "Efface la carte déjà dessinée ; elle se redessine en jouant. Votre partie n'est pas touchée.",
        "Remettre cette console d'origine" => "Annule tout ce que vous avez changé sur cette page. Vos sauvegardes ne sont pas touchées.",
        "Paramètres du shader" => "Tout ce que l'auteur du shader laisse régler, un par un.",
        "Réglages avancés" => "Choisir un fichier vous-même, et l'appliquer au jeu ou à tout l'écran.",
        "Favoris" => "Les shaders que vous avez marqués avec Y.",
        "Toute la bibliothèque" => "Tous les shaders, dossier par dossier.",
        "Relire le dossier" => "À faire après avoir copié des shaders.",
        "Rétablir toute cette page" | "Remettre tout ceci à zéro" => "Retrouve les réglages d'origine.",
        "Tout couper" => "Arrête tous les codes de triche.",
        "Chercher les nouveaux jeux" => "Relit vos dossiers.",
        "Ranger mes réglages" => "Change leur ordre, ou enlève ceux qui ne servent plus.",
        "Ordre des rubriques" => "Met devant celles qui vous servent, et cache les autres. La recherche trouve toujours tout.",
        "Ordre de l'accueil" => "Choisit ce que montre l'accueil, et dans quel ordre.",
        "Remettre l'ordre de départ" => "Retrouve la liste d'origine. Vos réglages ne changent pas.",
        "Profils" => "Enregistre tous vos réglages sous un nom, pour passer d'un ensemble à un autre.",
        _ if is("Ouvrir un jeu") => "Choisir un autre jeu dans les dossiers.",
        _ if is("Appliquer une traduction") => "Avec un fichier de traduction (IPS, UPS ou BPS). Votre jeu d'origine n'est pas modifié.",
        _ => "",
    }
}

/// Marge sur les côtés, la même que l'accueil.
fn margin(size: egui::Vec2) -> f32 {
    if size.x < 500.0 { 16.0 } else { 30.0 }
}

/// Ce que contient une rubrique, quand la ligne n'a rien à ajouter.
fn about(p: Page) -> &'static str {
    match p {
        Page::Game => "Reprendre, sauvegarder, tricher ou changer de jeu.",
        Page::Mine => "Les réglages que vous voulez garder sous la main.",
        Page::States => "Des copies de la partie, à reprendre quand on veut.",
        Page::Image => "Taille, couleurs, shaders et bordures.",
        Page::Sound => "Le volume, et un son plus doux ou plus net.",
        Page::Core => "Les réglages qui n'existent que sur une console : accessoires, couleurs, sons.",
        Page::Speed => "Vitesse du jeu, avance rapide et retour en arrière.",
        Page::Controls => "Manette, clavier, raccourcis et écran tactile.",
        Page::Second => "Ce que montre le second écran.",
        Page::General => "L'apparence, l'accueil, vos profils, et la remise à zéro.",
        Page::Library => "Ajouter des jeux, compléter les jaquettes.",
    }
}

impl Rows<'_> {
    /// Réserve la place d'un bloc, dans la bonne colonne.
    fn place(&mut self, height: f32, heading: bool, sense: Sense) -> (Rect, egui::Response) {
        let i = self.items.len();
        self.items.push((height, heading));
        let Some(c) = &mut self.cols else { return self.ui.allocate_exact_size(vec2(self.ui.available_width(), height), sense) };
        let col = (i >= c.cut) as usize;
        let r = Rect::from_min_size(c.at + vec2(col as f32 * (c.w + GAP), c.y[col]), vec2(c.w, height));
        c.y[col] += height;
        (r, self.ui.allocate_rect(r, sense))
    }

    fn row(&mut self, height: f32) -> Hit {
        let i = self.n;
        self.n += 1;
        let (rect, resp) = self.place(height, false, Sense::click());
        self.spots.push((rect.center().y, self.cols.as_ref().map_or(0, |c| (self.items.len() > c.cut) as usize)));
        let mut h = Hit { rect: Some(rect), ..Default::default() };
        if resp.clicked() {
            *self.cursor = i;
            h.tap = resp.interact_pointer_pos();
        }
        if resp.long_touched() || resp.secondary_clicked() {
            *self.cursor = i;
            h.long = true;
        }
        h.focused = *self.cursor == i;
        self.hot = h.focused;
        if h.focused {
            if self.follow {
                self.ui.scroll_to_rect(rect.expand2(vec2(0.0, height)), None);
            }
            match self.key {
                Some(Key::Ok) => h.ok = true,
                Some(Key::Left) => h.step = -1,
                Some(Key::Right) => h.step = 1,
                Some(Key::Reset) => h.reset = true,
                Some(Key::Alt) => h.alt = true,
                Some(Key::Aft) => h.pin = true,
                _ => {}
            }
        }
        if self.ui.is_rect_visible(rect) {
            let on = self.ui.ctx().animate_bool_with_time(resp.id.with("vu"), h.focused, 0.10);
            let p = self.ui.painter();
            let r = rect.shrink2(vec2(0.0, SPACE));
            p.rect_filled(r, 14.0, mix(self.look.card, self.look.raised, if resp.hovered() { 0.5 } else { on * 0.7 }));
            if on > 0.0 {
                p.rect_stroke(r, 14.0, Stroke::new(if self.away { 1.5 } else { 2.5 } * on, if self.away { mix(self.look.raised, self.look.accent, 0.45) } else { self.look.accent }), StrokeKind::Outside);
            }
        } else {
            h.rect = None;
        }
        h
    }

    fn title(&mut self, text: &str) {
        let (r, _) = self.place(34.0, true, Sense::hover());
        label(self.ui.painter(), pos2(r.left() + 14.0, r.bottom() - 6.0), Align2::LEFT_BOTTOM, text, bold(14.0), self.look.accent, r.width() - 20.0);
    }

    fn note(&mut self, text: &str) {
        let w = self.cols.as_ref().map_or(self.ui.available_width(), |c| c.w) - 28.0;
        let g = self.ui.painter().layout(text.into(), body(13.5), self.look.dim, w);
        let (r, _) = self.place(g.size().y + 14.0, false, Sense::hover());
        self.ui.painter().galley(r.min + vec2(14.0, 7.0), g, self.look.dim);
    }

    /// Libellé à gauche ; rend la place qui reste à droite.
    fn name(&self, r: Rect, ico: &str, text: &str, under: &str, right: f32, dim: bool) {
        if self.hot {
            *self.named.borrow_mut() = text.into();
        }
        let p = self.ui.painter();
        let mut x = r.left() + 16.0;
        if !ico.is_empty() {
            p.text(pos2(x + 9.0, r.center().y), Align2::CENTER_CENTER, ico, icons(20.0), self.look.accent);
            x += 32.0;
        }
        let w = r.right() - right - x - 8.0;
        let ink = if dim { self.look.dim } else { self.look.text };
        if under.is_empty() {
            label(p, pos2(x, r.center().y), Align2::LEFT_CENTER, text, body(15.5), ink, w);
        } else {
            label(p, pos2(x, r.center().y - 8.5), Align2::LEFT_CENTER, text, body(15.5), ink, w);
            label(p, pos2(x, r.center().y + 10.5), Align2::LEFT_CENTER, under, body(12.0), self.look.dim, w);
        }
    }

    /// Ligne qui fait quelque chose, avec une valeur facultative à droite.
    fn button(&mut self, ico: &str, text: &str, under: &str, value: &str, on: bool) -> Hit {
        let mut h = self.row(if under.is_empty() { ROW } else { 58.0 });
        if let Some(r) = h.rect {
            let vw = if value.is_empty() { 0.0 } else {
                label(self.ui.painter(), pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, value, body(13.5), self.look.dim, r.width() * 0.45) + 14.0
            };
            self.name(r, ico, text, under, vw, !on);
        }
        // Une ligne qui mène quelque part s'ouvre d'un toucher ; un réglage, non.
        h.ok |= h.tap.is_some();
        h.ok &= on;
        if h.focused {
            // Une ligne sans valeur à changer : la direction mène à l'autre colonne.
            self.hop |= h.step != 0;
            if self.help.is_none() && !under.is_empty() {
                self.help = Some(under.into());
            }
        }
        if h.focused && on {
            // Le plus général d'abord : une ligne plus précise le remplace.
            self.hints.insert(0, ("A", "Choisir"));
        }
        h
    }

    /// Le doigt est-il sur l'interrupteur de cette ligne ?
    fn flipped(h: &Hit) -> bool {
        h.ok || h.rect.zip(h.tap).is_some_and(|(r, p)| p.x > r.right() - 84.0)
    }
    fn switch(&self, r: Rect, on: bool, id: egui::Id) {
        let t = self.ui.ctx().animate_bool_with_time(id, on, 0.12);
        let b = Rect::from_center_size(pos2(r.right() - 38.0, r.center().y), vec2(42.0, 24.0));
        let p = self.ui.painter();
        p.rect_filled(b, 12.0, mix(mix(self.look.raised, self.look.dim, 0.35), self.look.accent, t));
        p.circle_filled(pos2(b.left() + 12.0 + 18.0 * t, b.center().y), 8.5, Color32::WHITE);
    }
}

/// Un code connu : version du jeu et rang, puis nom et code.
fn code_row(r: &mut Rows, v: &View, (i, j): (usize, usize), (name, code): &(String, String), out: &mut Vec<Action>) {
    let on = v.cheats.is_some_and(|c| c.uses(name, code));
    let h = r.row(ROW);
    if let Some(b) = h.rect {
        r.name(b, "", name, "", 70.0, false);
        r.switch(b, on, egui::Id::unique(("connu", i, j)));
    }
    if h.focused {
        r.help = Some(code.clone());
        r.hints.push(("A", if on { "Couper" } else { "Activer" }));
    }
    if Rows::flipped(&h) {
        out.push(Action::Cheat(cheats::Do::Known(i, j)));
    }
}

impl Menu {
    pub fn new() -> Self {
        Self {
            page: Page::Game, scope: Scope::Global, picked: None, subs: vec![], cursor: 0, low: vec![], low_cursor: 0, low_follow: false, values: None, low_key: None, low_hints: vec![], inside: false, lead: None, keys: vec![], boost: 1, follow: false, armed: None,
            presets: Default::default(), search: String::new(), wanted: String::new(), code: String::new(), wanted_code: String::new(), profile_name: String::new(), capture: None, last_capture: None, doomed: None, owned: None, start: Default::default(), focus: None,
        }
    }

    /// Ce qui complète le menu sur l'autre écran.
    pub fn below(&self, game: bool) -> Below {
        match self.page {
            Page::Game if !game && self.subs.is_empty() => Below::Companion,
            _ if !game => Below::Detail,
            // Le jeu ne reste visible que là où il montre l'effet du réglage.
            _ if self.page != Page::Second && !self.low.is_empty() => if self.low_seen() { Below::Game } else { Below::Detail },
            Page::Second => Below::Sheet,
            // La sauvegarde choisie se montre en grand, à la place du jeu.
            Page::States if self.focus.as_ref().is_some_and(|f| f.slot.is_some()) => Below::Detail,
            _ => Below::Game,
        }
    }
    /// Une page est ouverte en bas.
    pub fn lower(&self) -> bool {
        !self.low.is_empty()
    }
    /// Ses réglages se voient sur l'image du jeu.
    fn low_seen(&self) -> bool {
        match self.low.first().map(|s| &s.0) {
            Some(Sub::Styles) => true,
            Some(Sub::Core(g)) => matches!(*g, "Couleurs" | "Couleurs des sprites" | "Affichage" | "Calques"),
            Some(Sub::Section(_)) => self.page == Page::Image,
            _ => false,
        }
    }
    /// Ces rubriques changent l'image : autant la voir.
    pub fn shows_game(&self) -> bool {
        matches!(self.page, Page::Game | Page::Image | Page::Core)
    }

    /// Le menu vient de s'ouvrir.
    pub fn opened(&mut self) {
        self.subs.clear();
        self.keys.clear();
        self.shut();
        (self.page, self.cursor, self.capture, self.armed) = (Page::Game, 0, None, None);
    }
    pub fn press(&mut self, k: Key) {
        self.keys.push(k);
    }
    /// Un champ de texte attend le clavier.
    /// Jeu mis en avant sur l'accueil.
    pub fn home(&mut self) -> &mut super::start::Start {
        &mut self.start
    }
    /// Règle un jeu, son dossier ou sa console sans le lancer.
    pub fn aim(&mut self, scope: Scope) {
        self.go(Page::Image);
        (self.scope, self.picked) = (scope, Some(scope));
    }
    /// Cette page règle-t-elle quelque chose qui peut dépendre du jeu ?
    fn scoped(&self) -> bool {
        match self.subs.last().map(|s| &s.0) {
            Some(Sub::Cheats | Sub::Known(_) | Sub::Codes | Sub::More | Sub::Profiles | Sub::Arrange(_) | Sub::Frontend | Sub::Text(_) | Sub::Wipe | Sub::Kind(_)) => false,
            Some(Sub::Search | Sub::Changed | Sub::Whom(_)) => true,
            _ => !matches!(self.page, Page::Game | Page::General | Page::Library),
        }
    }
    fn layer(&self) -> bool {
        matches!(self.subs.last(), Some((Sub::Core(plan::LAYER), _)))
    }
    /// Y sert déjà à autre chose sur ces listes.
    fn alt_taken(&self) -> bool {
        self.layer() || matches!(self.subs.last(), Some((Sub::Family(_) | Sub::Shaders(_) | Sub::Favorites | Sub::Found | Sub::Shader | Sub::Group(_), _)))
    }
    fn next_scope(&mut self, v: &View, step: i64) {
        let all: Vec<_> = Scope::ALL.into_iter().filter(|s| v.cfg.has_scope(*s)).collect();
        let at = all.iter().position(|s| *s == self.scope).unwrap_or(0) as i64;
        self.scope = all[(at + step).rem_euclid(all.len() as i64) as usize];
        self.picked = Some(self.scope);
    }
    pub fn typing(&self) -> bool {
        matches!(self.subs.last(), Some((Sub::Text(_), _)))
    }
    pub fn go(&mut self, p: Page) {
        self.subs.clear();
        self.shut();
        (self.page, self.cursor, self.follow) = (p, 0, true);
        (self.armed, self.doomed, self.owned) = (None, None, None);
    }

    /// Referme l'écran du bas.
    fn shut(&mut self) {
        self.low.clear();
        (self.inside, self.low_key, self.low_cursor) = (false, None, 0);
    }

    /// Une ligne qui mène à des réglages. Avec un second écran, ils s'y ouvrent dès
    /// qu'elle est choisie, et la liste reste en place ; sinon, sur une sous-page.
    fn lead(&mut self, h: &Hit, s: Sub, v: &View) {
        if v.helped {
            if h.focused {
                self.lead = Some(s);
                // Au doigt, on touche directement en bas ; à la manette, A y descend.
                self.inside |= h.ok && h.tap.is_none();
            }
        } else if h.ok {
            self.open(s, 0);
        }
    }

    /// La page du bas, à régler au doigt ou à la manette.
    pub fn lower_show(&mut self, ui: &mut Ui, v: &View, images: &mut Images) -> Vec<Action> {
        self.values = None;
        let mut out = vec![];
        let key = self.low_key.take();
        // Les pages ne savent pas sur quel écran elles sont : on leur prête l'autre.
        let scope = self.scope;
        std::mem::swap(&mut self.subs, &mut self.low);
        std::mem::swap(&mut self.cursor, &mut self.low_cursor);
        std::mem::swap(&mut self.follow, &mut self.low_follow);
        if self.layer() && v.cfg.has_scope(Scope::Game) {
            self.scope = Scope::Game;
        }
        match key {
            Some(Key::Up) => self.cursor = self.cursor.wrapping_sub(1),
            Some(Key::Down) => self.cursor += 1,
            Some(Key::Back) if self.subs.len() > 1 => { self.back(); }
            Some(Key::Back) => self.inside = false,
            _ => {}
        }
        if matches!(key, Some(Key::Up | Key::Down | Key::Back)) {
            self.armed = None;
        }
        if self.subs.len() > 1 {
            let (q, resp) = ui.allocate_exact_size(vec2(130.0, 38.0), Sense::click());
            ui.painter().rect_filled(q, 12.0, if resp.hovered() { v.look.raised } else { v.look.card });
            ui.painter().text(pos2(q.left() + 20.0, q.center().y), Align2::CENTER_CENTER, icon::LEFT, icons(17.0), v.look.accent);
            label(ui.painter(), pos2(q.left() + 38.0, q.center().y), Align2::LEFT_CENTER, "Retour", bold(14.0), v.look.text, 88.0);
            if resp.clicked() { self.back(); }
        }
        const NONE: usize = usize::MAX / 2;
        let at = if self.inside { self.cursor } else { NONE };
        let mut cursor = at;
        let depth = self.subs.len();
        let follow = std::mem::take(&mut self.follow) || key.is_some();
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut rows = Rows { ui, look: v.look, n: 0, cursor: &mut cursor, key: key.filter(|k| !matches!(k, Key::Back)), follow, help: None, hints: vec![], hot: false, named: Default::default(), def: None, slot: None,
            cols: None, items: vec![], spots: vec![], hop: false, low: true, away: false };
        self.content(&mut rows, v, images, &mut out);
        let (n, hints) = (rows.n, std::mem::take(&mut rows.hints));
        rows.ui.allocate_space(vec2(1.0, 10.0));
        self.low_hints = hints;
        if depth == self.subs.len() && cursor != NONE {
            // Toucher une ligne donne aussi la main à la manette, au même endroit.
            self.inside |= at == NONE;
            self.cursor = if n == 0 { 0 } else if cursor == usize::MAX { self.follow = true; n - 1 } else if cursor >= n { self.follow = true; 0 } else { cursor };
        }
        self.scope = scope;
        std::mem::swap(&mut self.subs, &mut self.low);
        std::mem::swap(&mut self.cursor, &mut self.low_cursor);
        std::mem::swap(&mut self.follow, &mut self.low_follow);
        out
    }

    fn open(&mut self, s: Sub, cursor: usize) {
        self.subs.push((s, self.cursor));
        (self.cursor, self.follow) = (cursor, true);
    }
    /// Les réglages vus du niveau choisi. Chaque ligne les demande : une image ne les calcule qu'une fois.
    fn values(&mut self, v: &View) -> Rc<Settings> {
        let scope = self.scope;
        if self.values.as_ref().is_some_and(|x| x.0 != scope) { self.values = None }
        self.values.get_or_insert_with(|| (scope, Rc::new(v.cfg.view(scope)))).1.clone()
    }

    /// Faux s'il n'y avait rien à refermer.
    fn back(&mut self) -> bool {
        let Some((_, c)) = self.subs.pop() else { return false };
        (self.cursor, self.follow) = (c, true);
        true
    }

    /// Les rubriques, toujours dans le même ordre ; « Jeu » n'existe que pendant une partie.
    /// Le joueur choisit l'ordre des autres ; « Général » ferme toujours la marche, pour retrouver ce qu'il a caché.
    fn pages(v: &View, here: Page) -> Vec<(Page, &'static str, &'static str)> {
        let named = |p: Page| PAGES.into_iter().find(|x| x.0 == p);
        // Une rubrique cachée se montre quand même si l'on y est.
        let mine = v.mine.list(List::Tabs).iter().map(|i| (plan::tab(&i.id), i.on)).filter(|(p, on)| *on || *p == here).filter_map(|(p, _)| named(p));
        named(Page::Game).filter(|_| v.live).into_iter().chain(mine).chain(named(Page::General)).collect()
    }

    /// Place de la grande image à droite, en points ; `None` sur un écran étroit.
    pub fn hero(size: egui::Vec2, aspect: f32) -> Option<Rect> {
        if size.x < size.y * 1.15 || size.x < 620.0 {
            return None;
        }
        let pad = margin(size);
        let w = ((size.x - pad * 2.0 - GAP) * 0.46).min((size.y - TOP - 160.0).max(80.0) * aspect);
        Some(Rect::from_min_size(pos2(size.x - pad - w, TOP), vec2(w, w / aspect)))
    }

    /// `slide` : de 0, fermé, à 1, ouvert.
    pub fn show(&mut self, ui: &mut Ui, v: &View, images: &mut Images, slide: f32) -> Vec<Action> {
        self.values = None;
        let mut out = vec![];
        let key = if self.keys.is_empty() || slide < 0.6 { None } else { Some(self.keys.remove(0)) };
        if !v.helped { self.shut() }
        // La manette est en bas : ici, seuls restent les rubriques et « Pour qui ».
        let key = match key {
            Some(k) if self.inside && !matches!(k, Key::Prev | Key::Next | Key::Alt) => { self.low_key = Some(k); None }
            k => k,
        };
        if key.is_some() {
            self.follow = true;
        }
        self.lead = None;
        let scoped = self.scoped() && (self.page != Page::Core || v.game.is_some() || !self.subs.is_empty());
        // Une bordure ou un shader de Game Boy n'a rien à faire sur une autre console.
        let console = matches!(self.page, Page::Image | Page::Core) && v.game.is_some();
        self.scope = match self.picked.filter(|s| v.cfg.has_scope(*s)) {
            _ if !scoped => Scope::Global,
            // Le bon décor change d'un jeu à l'autre.
            _ if self.layer() && v.cfg.has_scope(Scope::Game) => Scope::Game,
            // Un réglage de console ne regarde qu'elle, son dossier ou un jeu.
            Some(Scope::Global) if console && self.page == Page::Core => Scope::System,
            Some(s) => s,
            None if console => Scope::System,
            None => Scope::Global,
        };
        let look = v.look;
        if !v.live && self.page == Page::Game && self.subs.is_empty() {
            if v.game.is_some() {
                out.push(Action::Untarget);
                self.picked = None;
            }
            self.shut();
            match self.start.show(ui, v, key, images, &mut out) {
                Some(super::start::Go::Settings) => self.go(Self::pages(v, Page::General)[0].0),
                Some(super::start::Go::Folders) => self.go(Page::Library),
                Some(super::start::Go::Ask(what)) => self.ask(what, &mut out),
                None => {}
            }
            return out;
        }
        let full = ui.ctx().content_rect();
        // Rien de ce qui est dessous ne doit recevoir les clics.
        ui.interact(full, egui::Id::unique("fond des réglages"), Sense::click_and_drag());
        let last = self.picture(v);
        let blur = blur(ui, v, images, last);
        // Avec un second écran, le jeu n'est plus dessous : le fond doit être plein.
        if v.hole.is_none() && !v.helped {
            ui.set_opacity(slide);
        }
        super::backdrop(ui.painter(), full, v.hole, &look, blur.as_ref());
        if let Some(h) = v.hole {
            // Cache aussi l'escalier des coins.
            ui.painter().rect_stroke(h, super::ROUND, Stroke::new(2.0, look.raised), StrokeKind::Middle);
        }
        ui.set_opacity(slide);
        let p = ui.painter().clone();
        let area = full.shrink2(vec2(margin(full.size()), 22.0));

        let shelves = self.page == Page::Library;
        let pages = Self::pages(v, self.page);
        let at = pages.iter().position(|p| p.0 == self.page).unwrap_or(0);
        // Première ligne : la barre de l'application, ou le jeu en pause.
        if v.live {
            let (g, sys, _) = v.game.unwrap_or_default();
            let y = area.top() + 15.0;
            p.text(pos2(area.left(), y), Align2::LEFT_CENTER, icon::PAUSE, icons(26.0), look.accent);
            let b = Rect::from_min_size(pos2(area.right() - 150.0, area.top() - 8.0), vec2(150.0, super::start::HIGH));
            if area.width() > 720.0 { super::vitals(&p, pos2(if self.page == Page::Game { area.right() } else { b.left() - 16.0 }, y), &look, v.battery); }
            // La page « Jeu » a déjà sa ligne « Reprendre ».
            if self.page != Page::Game && tile(ui, b, &look, Tile { icon: icon::PLAY, text: "Reprendre", on: true, enabled: true, hold: false }).clicked() { out.push(Action::Resume) }
            label(&p, pos2(area.left() + 36.0, y - 11.0), Align2::LEFT_CENTER, sys, bold(12.5), look.accent, b.left() - area.left() - 60.0);
            label(&p, pos2(area.left() + 36.0, y + 9.0), Align2::LEFT_CENTER, &super::start::clean(g), title(19.0), look.text, b.left() - area.left() - 60.0);
        } else {
            let here = if shelves { super::start::GAMES } else { super::start::SETTINGS };
            match super::start::bar(ui, area, &look, here, None, v.battery) {
                Some(super::start::HOME) => { self.start.go_home(); self.go(Page::Game) }
                Some(super::start::GAMES) => { self.start.games_tab(v.library); self.go(Page::Game) }
                Some(super::start::SETTINGS) => self.go(Self::pages(v, Page::General)[0].0),
                Some(super::start::SEARCH) => self.ask(TextFor::Game, &mut out),
                Some(_) => out.push(Action::Quit),
                None => {}
            }
        }
        // Deuxième ligne : les étagères, ou les rubriques.
        let second = Rect::from_min_size(pos2(area.left(), area.top() + 52.0), vec2(area.width(), if shelves { 46.0 } else { 52.0 }));
        if shelves {
            let tabs = self.start.tabs(v.library);
            if let Some(t) = self.start.strip(ui, second, &tabs, v, &mut out) && t != super::start::Tab::Add {
                self.start.turn(t);
                self.go(Page::Game);
            }
        } else {
            let gap = if area.width() < 640.0 { 5.0 } else { 8.0 };
            let tw = (area.width() + gap) / pages.len() as f32 - gap;
            for (i, (page, ico, name)) in pages.iter().enumerate() {
                let b = Rect::from_min_size(pos2(second.left() + i as f32 * (tw + gap), second.top()), vec2(tw, second.height()));
                if super::tile_as(ui, b, &look, Tile { icon: ico, text: name, on: i == at, enabled: true, hold: false }, true).clicked() {
                    self.go(*page);
                    self.capture = None;
                }
            }
        }

        // Troisième ligne : où l'on est, puis pour qui l'on règle.
        let name = match self.subs.last() {
            None if shelves => "Ajouter une console ou des jeux".to_string(),
            None if self.page == Page::Core => v.game.map_or("Choisissez une console", |g| g.1).to_string(),
            None => pages[at].2.to_string(),
            Some((s, _)) => match s {
                Sub::Choice(d) | Sub::Color(d) => plan::title(d, v.aim),
                Sub::Section(s) => s.name.into(),
                Sub::Core(g) => words::group(g).0.into(),
                Sub::Shader => "Shader".into(),
                Sub::ShaderMore => "Réglages avancés".into(),
                Sub::Group(g) => g.to_string(),
                Sub::Family(i) => presets::FAMILIES[*i].name.into(),
                Sub::Styles => "Styles tout prêts".into(),
                Sub::Profiles => "Profils".into(),
                Sub::Arrange(List::Pins) => "Ranger mes réglages".into(),
                Sub::Arrange(List::Tabs) => "Ordre des rubriques".into(),
                Sub::Arrange(List::Home) => "Ordre de l'accueil".into(),
                Sub::Whom(Scope::Folder) => "Régler quel dossier ?".into(),
                Sub::Whom(_) => "Régler quelle console ?".into(),
                Sub::Wipe => "Remettre à zéro".into(),
                Sub::Kind(d) => format!("Quelle console ? {}", crate::library::tail(d)),
                Sub::More => "Autres actions".into(),
                Sub::Frontend => "Cocoon".into(),
                Sub::Search => format!("« {} »", self.wanted),
                Sub::Cheats | Sub::Known(_) | Sub::Codes => "Codes de triche".into(),
                Sub::Changed => "Réglages modifiés".into(),
                Sub::Shaders(d) if d.is_empty() => "Bibliothèque".into(),
                Sub::Shaders(d) => d.trim_end_matches('/').rsplit('/').next().unwrap_or(d).into(),
                Sub::Favorites => "Favoris".into(),
                Sub::Found => format!("« {} »", self.search),
                Sub::Params => "Réglages du shader".into(),
                Sub::Text(_) => "Écrire".into(),
            },
        };
        let line = second.bottom() + 26.0;
        let mut x = area.left() + 2.0;
        // Une console ouverte se referme comme une sous-page.
        let one = self.page == Page::Core && !v.live && v.game.is_some() && self.subs.is_empty();
        if !self.subs.is_empty() || one {
            let b = Rect::from_min_size(pos2(area.left(), line - 18.0), vec2(40.0, 36.0));
            let resp = ui.interact(b, egui::Id::unique("retour"), Sense::click());
            p.rect_filled(b, 12.0, if resp.hovered() { look.raised } else { look.card });
            p.text(b.center(), Align2::CENTER_CENTER, icon::LEFT, icons(18.0), look.accent);
            if resp.clicked() && !self.back() {
                self.leave_console(&mut out);
            }
            x = b.right() + 12.0;
        }
        let mut right = area.right();
        if scoped && !self.layer() && !matches!(self.subs.last(), Some((Sub::Whom(_), _))) && (self.page != Page::Core || v.game.is_some()) {
            right = self.whom(ui, v, &look, line, area, key);
        } else if self.page == Page::General && self.subs.is_empty() {
            let w = label(&p, pos2(right, line), Align2::RIGHT_CENTER, "Ces réglages valent partout", body(13.5), look.dim, area.width() * 0.5);
            right -= w + 10.0;
        }
        label(&p, pos2(x, line), Align2::LEFT_CENTER, &name, title(20.0), look.text, right - x - 12.0);

        // Commandes générales ; le reste va à la ligne sous le curseur.
        match key {
            Some(Key::Up) => self.cursor = self.cursor.wrapping_sub(1),
            Some(Key::Down) => self.cursor += 1,
            Some(k @ (Key::Prev | Key::Next)) => {
                if shelves {
                    self.start.beside(v.library, if k == Key::Next { 2 } else { 0 });
                    self.go(Page::Game);
                } else {
                    let n = pages.len();
                    self.go(pages[(at + if k == Key::Next { 1 } else { n - 1 }) % n].0);
                }
            }
            Some(Key::Back) => {
                (self.armed, self.doomed) = (None, None);
                if !self.back() {
                    if v.live { out.push(Action::Resume) } else if one { self.leave_console(&mut out) } else { self.start.go_home(); self.go(Page::Game) }
                }
            }
            _ => {}
        }
        if matches!(key, Some(Key::Up | Key::Down)) {
            (self.armed, self.doomed) = (None, None);
        }

        // La place de l'image n'est prise que là où elle sert.
        let hero = v.hole.and(Self::hero(full.size(), v.hole.map_or(1.0, |h| h.width() / h.height().max(1.0))));
        let foot = area.bottom() - if hero.is_some() || v.helped { 22.0 } else { 62.0 };
        let list = Rect::from_min_max(pos2(area.left(), TOP - SPACE), pos2(hero.map_or(area.right(), |h| h.left() - GAP), foot));
        let mut cursor = self.cursor;
        let follow = std::mem::take(&mut self.follow);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list).id_salt(("page", self.page as u8, self.subs.len(), &name)));
        // Le contour de la ligne choisie déborde un peu.
        child.set_clip_rect(list.expand2(vec2(5.0, 0.0)));
        let two = hero.is_none() && list.width() > 760.0 && !matches!(self.subs.last(), Some((Sub::Color(_) | Sub::Text(_), _)));
        let key_cut = egui::Id::unique(("colonnes", self.page as u8, self.subs.len(), &name));
        let known = ui.data(|d| d.get_temp::<usize>(key_cut));
        if two && known.is_none() {
            // Une image pour mesurer la page, sans la montrer de travers.
            child.set_opacity(0.0);
        }
        let mut hop = false;
        let (mut def, mut slot) = (None, None);
        let (help, hints, n, named) = super::dash::scroll()
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let ui_min = ui.cursor().min;
                let mut rows = Rows { ui, look, n: 0, cursor: &mut cursor, key, follow, help: None, hints: vec![], hot: false, named: Default::default(), def: None, slot: None,
                    cols: two.then(|| Cols { at: ui_min, w: (list.width() - GAP) / 2.0, y: [0.0; 2], cut: known.unwrap_or(usize::MAX) }), items: vec![], spots: vec![], hop: false, low: false, away: self.inside };
                self.content(&mut rows, v, images, &mut out);
                rows.ui.allocate_space(vec2(1.0, 10.0));
                if two {
                    let k = cut(&rows.items);
                    rows.ui.data_mut(|d| d.insert_temp(key_cut, k));
                    if rows.hop && let Some(&(y, col)) = rows.spots.get(*rows.cursor) {
                        let near = rows.spots.iter().enumerate().filter(|s| s.1.1 != col).min_by(|a, b| (a.1.0 - y).abs().total_cmp(&(b.1.0 - y).abs()));
                        if let Some((i, _)) = near {
                            *rows.cursor = i;
                            hop = true;
                        }
                    }
                }
                (def, slot) = (rows.def, rows.slot);
                (rows.help, rows.hints, rows.n, rows.named.into_inner())
            }).inner;
        // La ligne choisie décide de ce qui est ouvert en bas.
        match self.lead.take() {
            Some(s) if self.low.first().is_some_and(|l| l.0.id() == s.id()) => {}
            Some(s) => {
                let enter = self.inside && !self.low.is_empty() && key == Some(Key::Ok);
                self.shut();
                self.inside = enter;
                self.low.push((s, 0));
            }
            None => self.shut(),
        }
        // Une sous-page vient de s'ouvrir : son curseur est déjà placé.
        if !self.follow {
            self.cursor = if n == 0 { 0 } else if cursor == usize::MAX { self.follow = true; n - 1 } else if cursor >= n { self.follow = true; 0 } else { cursor };
        }

        self.follow |= hop;

        // L'aide de la ligne : sur l'autre écran, sous la grande image, ou en bas.
        let help = help.filter(|h| !h.is_empty()).unwrap_or_else(|| if def.is_some() { String::new() } else { tell(&named, self.page).into() });
        self.focus = Some(Focus {
            page: self.page, icon: if shelves { icon::FOLDER } else { pages[at].1 }, section: match (shelves, self.subs.is_empty()) { (true, _) => "Mes jeux".into(), (_, true) => pages[at].2.into(), _ => format!("{} › {name}", pages[at].2) },
            title: named.clone(), help: help.clone(), def, slot, scope: self.scope, scoped,
        });
        if v.helped {
        } else if let Some(h) = hero {
            let mut y = h.bottom() + 16.0;
            p.text(pos2(h.left(), y), Align2::LEFT_TOP, pages[at].2, bold(14.0), look.accent);
            y += 22.0;
            if !named.is_empty() {
                label(&p, pos2(h.left(), y), Align2::LEFT_TOP, &named, title(22.0), look.text, h.width());
                y += 32.0;
            }
            let g = p.layout(help, body(14.5), look.dim, h.width());
            p.with_clip_rect(Rect::from_min_max(pos2(h.left(), y), pos2(h.right(), foot))).galley(pos2(h.left(), y), g, look.dim);
        } else {
            let g = p.layout(help, body(13.0), look.dim, area.width() - 4.0);
            p.with_clip_rect(Rect::from_min_max(pos2(area.left(), foot), pos2(area.right(), foot + 38.0))).galley(pos2(area.left() + 2.0, foot + 3.0), g, look.dim);
        }
        // Au doigt, les lettres des boutons ne diraient rien.
        if v.by_touch {
            return out;
        }
        let mut at = area.left_bottom() + vec2(2.0, -4.0);
        let mut hint = |key: &str, text: &str| at = super::hint(&p, at, &look, key, text);
        let hints = if self.inside { self.low_hints.clone() } else { hints };
        let precise = |i: usize| !hints[i + 1..].iter().any(|h| h.0 == hints[i].0);
        for (k, t) in (0..hints.len()).filter(|i| precise(*i)).map(|i| hints[i]) {
            hint(k, t);
        }
        if self.inside {
            hint("B", "Revenir à la liste");
            hint("L1 R1", "Rubrique");
            return out;
        }
        hint("B", match (self.subs.is_empty(), v.live) { (false, _) => "Retour", (_, true) => "Reprendre", _ if one => "Consoles", _ => "Accueil" });
        if scoped && !self.alt_taken() && (!v.live || v.cfg.has_scope(Scope::System)) {
            hint("Y", "Pour qui");
        }
        hint("L1 R1", if shelves { "Consoles" } else { "Rubrique" });
        out
    }

    /// Revient à la liste des consoles.
    fn leave_console(&mut self, out: &mut Vec<Action>) {
        (self.picked, self.owned, self.cursor, self.follow, self.scope) = (None, None, 0, true, Scope::Global);
        self.shut();
        out.push(Action::Aim(None, None));
    }

    /// Pour qui l'on règle : tous les niveaux côte à côte, celui qui compte allumé,
    /// avec ce que chacun change déjà. Rend le bord gauche de l'ensemble.
    fn whom(&mut self, ui: &mut Ui, v: &View, look: &Look, line: f32, area: Rect, key: Option<Key>) -> f32 {
        let p = ui.painter().clone();
        let narrow = area.width() < 760.0;
        let have = |s: Scope| v.cfg.has_scope(s);
        let mut list: Vec<(Scope, String)> = vec![];
        for s in Scope::ALL {
            match s {
                _ if narrow && s != self.scope => {}
                Scope::Global if self.page == Page::Core => {}
                _ if have(s) => list.push((s, scope_name(s, v))),
                Scope::System if !v.live => list.push((s, "Une console…".into())),
                Scope::Folder if !v.live => list.push((s, "Un dossier…".into())),
                _ => {}
            }
        }
        let most = if narrow { area.width() * 0.4 } else { 156.0 };
        let sizes: Vec<f32> = list.iter().map(|(s, t)| p.layout_no_wrap(t.clone(), bold(13.5), look.text).size().x.min(most) + 26.0 + if have(*s) && v.cfg.count(*s) > 0 { 24.0 } else { 0.0 }).collect();
        let all = Rect::from_min_max(pos2(area.right() - sizes.iter().sum::<f32>() - 8.0, line - 19.0), pos2(area.right(), line + 19.0));
        p.rect_filled(all, 14.0, look.card);
        let mut x = all.left() + 4.0;
        let mut open = None;
        for ((s, text), w) in list.iter().zip(sizes) {
            let b = Rect::from_min_size(pos2(x, all.top() + 4.0), vec2(w, 30.0));
            x += w;
            let resp = ui.interact(b, egui::Id::unique(("pour qui", *s as usize)), Sense::click());
            let on = *s == self.scope;
            if on { p.rect_filled(b, 11.0, look.accent); } else if resp.hovered() { p.rect_filled(b, 11.0, look.raised); }
            let ink = if on { look.over(look.accent) } else { look.text };
            label(&p, pos2(b.left() + 13.0, line), Align2::LEFT_CENTER, text, bold(13.5), ink, most);
            let n = if have(*s) { v.cfg.count(*s) } else { 0 };
            if n > 0 {
                let c = pos2(b.right() - 18.0, line);
                p.circle_filled(c, 10.0, if on { look.panel } else { look.raised });
                p.text(c, Align2::CENTER_CENTER, if n > 99 { "+".into() } else { n.to_string() }, bold(11.0), look.accent);
            }
            if resp.clicked() {
                // Sans jeu, toucher de nouveau la console ou le dossier en propose un autre.
                if narrow && v.live { self.next_scope(v, 1) }
                else if have(*s) && !(on && !v.live && *s != Scope::Global) && !narrow { self.picked = Some(*s) }
                else { open = Some(*s) }
            }
        }
        if key == Some(Key::Alt) && !self.alt_taken() {
            if v.live { self.next_scope(v, 1) } else { open = Some(Scope::System) }
        }
        if let Some(s) = open { self.open(Sub::Whom(s), 0) }
        let mut left = all.left() - 10.0;
        left -= label(&p, pos2(left, line), Align2::RIGHT_CENTER, "Régler pour", body(13.5), look.dim, 90.0) + 10.0;
        // Ce qui a été changé pour ceux-là, et de quoi le remettre à zéro.
        let n = v.cfg.count(self.scope);
        if n > 0 && !narrow && self.subs.is_empty() {
            let text = format!("{n} changé{}", if n > 1 { "s" } else { "" });
            let w = p.layout_no_wrap(text.clone(), bold(13.0), look.accent).size().x + 44.0;
            let b = Rect::from_min_size(pos2(left - w, line - 17.0), vec2(w, 34.0));
            let resp = ui.interact(b, egui::Id::unique("changés"), Sense::click());
            p.rect(b, 12.0, if resp.hovered() { look.raised } else { look.card }, Stroke::new(1.0, look.raised), StrokeKind::Inside);
            p.text(pos2(b.left() + 17.0, line), Align2::CENTER_CENTER, icon::RESET, icons(15.0), look.accent);
            p.text(pos2(b.left() + 32.0, line), Align2::LEFT_CENTER, text, bold(13.0), look.accent);
            if resp.clicked() { self.open(Sub::Changed, 0) }
            left = b.left() - 10.0;
        }
        left
    }

    /// Consoles et dossiers à régler sans lancer de jeu.
    fn whom_page(&mut self, r: &mut Rows, v: &View, what: Scope, out: &mut Vec<Action>) {
        let owned = self.owned.get_or_insert_with(|| v.cfg.owned()).clone();
        let many = |n: usize| match n { 0 => String::new(), 1 => "1 réglage".into(), n => format!("{n} réglages") };
        let l = v.library;
        let mut to = None;
        if r.button(icon::GLOBE, "Tous les jeux", "", &many(v.cfg.count(Scope::Global)), true).ok { to = Some((None, None)) }
        let folders = what == Scope::Folder;
        if !folders && !l.shelves.is_empty() && r.button(icon::FOLDER, "Un seul dossier…", "", "", true).ok {
            return self.open(Sub::Whom(Scope::Folder), 0);
        }
        if !folders { r.title("Consoles") }
        let mine = |id: &str| l.shelves.iter().any(|s| s.system == id);
        let (first, then): (Vec<_>, Vec<_>) = crate::game::systems().partition(|s| mine(s.info.id));
        for s in first.into_iter().chain(then).filter(|_| !folders) {
            let n = owned.iter().find(|o| o.scope == Scope::System && o.system == s.info.id).map_or(0, |o| o.count);
            let h = r.button(icon::CHIP, s.info.name, "", &many(n), true);
            if h.focused { r.help = Some(format!("Les réglages choisis ensuite vaudront pour tous les jeux {}.", s.info.name)); }
            if h.ok { to = Some((Some(s.info.id), None)) }
        }
        if folders {
            r.title("Dossiers de jeux");
            if l.shelves.is_empty() { r.note("Aucun dossier pour l'instant : « Ajouter » se trouve sur l'accueil et dans « Mes jeux ».") }
        }
        for s in l.shelves.iter().filter(|_| folders) {
            let path = v.cfg.folder_path(&crate::config::real(s.dir.clone().into()));
            let n = owned.iter().find(|o| o.path == path).map_or(0, |o| o.count);
            let h = r.button(icon::FOLDER, &s.name, "", &many(n), true);
            if h.focused { r.help = Some(format!("Seulement les {} jeux rangés dans {}. Ces réglages passent avant ceux de la console.", s.games.len(), s.dir)); }
            if h.ok { to = Some((Some(s.system), Some(s.dir.clone()))) }
        }
        if let Some((sys, dir)) = to {
            self.picked = Some(match (&sys, &dir) { (None, _) => Scope::Global, (_, None) => Scope::System, _ => Scope::Folder });
            out.push(Action::Aim(sys, dir));
            while matches!(self.subs.last(), Some((Sub::Whom(_), _))) { self.back(); }
        }
    }

    /// Tout ce qui a été changé, niveau par niveau, et de quoi l'effacer.
    fn wipe(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let owned = self.owned.get_or_insert_with(|| v.cfg.owned()).clone();
        let name = |id: &str| crate::game::systems().find(|s| s.info.id == id).map_or(id.to_string(), |s| s.info.name.to_string());
        let n = v.cfg.wiped();
        if n > 0 && r.button(icon::BACK, "Annuler la remise à zéro", "", &format!("{n} niveau{}", if n > 1 { "x" } else { "" }), true).ok {
            self.owned = None;
            return out.push(Action::Unwipe);
        }
        if owned.is_empty() {
            return r.note("Rien n'a été changé : tout est comme à l'origine.");
        }
        let total: usize = owned.iter().map(|o| o.count).sum();
        let mut gone = None;
        let every = std::path::PathBuf::from("*");
        let mut row = |r: &mut Rows, ico: &str, text: &str, help: String, n: usize, key: &std::path::PathBuf, paths: Vec<std::path::PathBuf>, doomed: &mut Option<std::path::PathBuf>| {
            let armed = doomed.as_ref() == Some(key);
            let h = r.button(ico, if armed { "Appuyer encore pour remettre à zéro" } else { text }, "", &format!("{n} réglage{}", if n > 1 { "s" } else { "" }), true);
            if armed && let Some(b) = h.rect {
                r.ui.painter().rect_stroke(b.shrink2(vec2(0.0, SPACE)), 14.0, Stroke::new(2.5, WARN), StrokeKind::Outside);
            }
            if h.focused { r.help = Some(help); }
            if h.ok {
                *doomed = (!armed).then(|| key.clone());
                if armed { gone = Some(paths) }
            }
        };
        let doomed = &mut self.doomed;
        row(r, icon::TRASH, "Tout, partout", "Jeux, dossiers, consoles et réglages généraux reviennent à l'origine. Vos sauvegardes, vos jeux et vos profils ne sont pas touchés.".into(), total, &every, owned.iter().map(|o| o.path.clone()).collect(), doomed);
        for (scope, head, ico) in [(Scope::Global, "", icon::GLOBE), (Scope::System, "Par console", icon::CHIP), (Scope::Folder, "Par dossier", icon::FOLDER), (Scope::Game, "Par jeu", icon::PAD)] {
            let list: Vec<_> = owned.iter().filter(|o| o.scope == scope).collect();
            if !list.is_empty() && !head.is_empty() { r.title(head) }
            for o in list {
                let (text, help) = match scope {
                    Scope::Global => ("Tous les jeux".to_string(), "Les réglages généraux. Ceux propres à une console, un dossier ou un jeu restent.".to_string()),
                    Scope::System => (name(&o.system), format!("Ce qui a été changé pour tous les jeux {}.", name(&o.system))),
                    Scope::Folder => (o.name.clone(), format!("Ce qui a été changé pour le dossier « {} ».", o.name)),
                    Scope::Game => (super::start::clean(&o.name), format!("Ce qui a été changé pour ce seul jeu, {}.", name(&o.system))),
                };
                row(r, ico, &text, help, o.count, &o.path, vec![o.path.clone()], doomed);
            }
        }
        if let Some(paths) = gone {
            self.owned = None;
            out.push(Action::Wipe(paths));
        }
    }

    fn kind(&mut self, r: &mut Rows, dir: &str, out: &mut Vec<Action>) {
        r.note(&format!("Tous les jeux de {dir} seront lancés comme des jeux de cette console."));
        for s in crate::game::systems() {
            if r.button(icon::CHIP, s.info.name, "", "", true).ok {
                out.push(Action::Tell(dir.into(), s.info.id));
                self.back();
                return;
            }
        }
    }

    fn content(&mut self, r: &mut Rows, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        match self.subs.last().map(|s| s.0.clone()) {
            Some(Sub::Choice(d)) => return self.choice(r, v, d, out),
            Some(Sub::Color(d)) => return self.color(r, v, d, out),
            Some(Sub::Section(s)) => return self.section(r, v, s, out),
            Some(Sub::Core(g)) => {
                let list: Vec<_> = v.core_defs.iter().filter(|d| d.group == g).collect();
                self.settings(r, v, &list, out);
                return self.restore(r, v, &list, out);
            }
            Some(Sub::Styles) => return self.styles(r, v, out),
            Some(Sub::ShaderMore) => return self.shader_more(r, v, out),
            Some(Sub::Group(g)) => return self.group(r, g),
            Some(Sub::Family(i)) => return self.family(r, v, i, out),
            Some(Sub::Shader) => return self.shader(r, v, out),
            Some(Sub::Profiles) => return self.profiles(r, v, out),
            Some(Sub::Arrange(l)) => return self.arrange(r, v, l, out),
            Some(Sub::Whom(s)) => return self.whom_page(r, v, s, out),
            Some(Sub::Wipe) => return self.wipe(r, v, out),
            Some(Sub::Kind(d)) => return self.kind(r, &d, out),
            Some(Sub::More) => return self.more(r, v, out),
            Some(Sub::Frontend) => return self.frontend(r, v, out),
            Some(Sub::Search) => return self.found(r, v, out),
            Some(Sub::Cheats) => return self.cheats(r, v, out),
            Some(Sub::Codes) => return self.codes(r, v, out),
            Some(Sub::Known(i)) => return self.known(r, v, i, out),
            Some(Sub::Changed) => return self.changed(r, v, out),
            Some(Sub::Shaders(dir)) => return self.library(r, v, &dir, out),
            Some(Sub::Favorites) => {
                if v.favorites.is_empty() {
                    r.note("Dans la bibliothèque, Y (ou un appui long) ajoute un shader aux favoris.");
                }
                v.favorites.iter().for_each(|f| self.preset(r, v, f, presets::name(f), f, out));
                return;
            }
            Some(Sub::Found) => {
                let found: Vec<String> = self.presets.search(&self.search).into_iter().map(String::from).collect();
                if found.is_empty() {
                    r.note("Aucun shader ne porte ce nom.");
                }
                found.iter().for_each(|f| self.preset(r, v, f, presets::name(f), f, out));
                return;
            }
            Some(Sub::Params) => return self.params(r, v, out),
            Some(Sub::Text(what)) => return self.text(r, what, out),
            None => {}
        }
        match self.page {
            Page::Game => self.game(r, v, out),
            Page::Library => self.library_page(r, v, out),
            Page::Mine => self.mine(r, v, out),
            Page::States => self.states(r, v, images, out),
            Page::Image => {
                let h = r.button(icon::WAND, "Style tout prêt", "", presets::style_now(v.now).map_or("À ma façon", |s| s.1), true);
                self.lead(&h, Sub::Styles, v);
                if !self.subs.is_empty() { return }
                let shader = if v.now.bool("shader.enabled") { presets::name(v.now.text("shader.preset")) } else { "" };
                if r.button(icon::BRUSH, "Shader", "", if shader.is_empty() { "Aucun" } else { shader }, true).ok {
                    return self.open(Sub::Shader, 0);
                }
                let bezel = crate::options::OPTIONS.iter().find(|d| d.key == "bezel.mode").map_or("", |d| shown(d, v.now));
                let h = r.button(plan::BEZEL.icon, plan::BEZEL.name, "", bezel, true);
                if h.focused {
                    r.help = Some(plan::BEZEL.help.into());
                }
                self.lead(&h, Sub::Section(&plan::BEZEL), v);
                if !self.subs.is_empty() { return }
                r.title("Taille et forme");
                self.front(r, v, out);
                r.title("Plus de réglages");
                self.cards(r, v);
            }
            Page::Sound | Page::Speed => self.front(r, v, out),
            Page::Controls => {
                let all = plan::sections(Page::Controls).1;
                r.title("Manette");
                self.card_list(r, v, &all[..4].iter().collect::<Vec<_>>());
                r.title("Autres façons de jouer");
                self.card_list(r, v, &all[4..].iter().collect::<Vec<_>>());
            }
            Page::Core if v.game.is_none() => self.consoles(r, v, out),
            Page::Core => self.console(r, v, out),
            Page::General => {
                r.title("Réglages de l'application");
                self.cards(r, v);
                if !self.subs.is_empty() { return }
                if !cfg!(target_os = "android") && r.button(plan::FOLDERS.icon, plan::FOLDERS.name, "", "", true).ok {
                    return self.open(Sub::Section(&plan::FOLDERS), 0);
                }
                r.title("À votre façon");
                for (ico, name, l) in [(icon::LIST, "Ordre des rubriques", List::Tabs), (icon::HOME, "Ordre de l'accueil", List::Home)] {
                    let hidden = v.mine.list(l).iter().filter(|i| !i.on).count();
                    if r.button(ico, name, "", &match hidden { 0 => String::new(), 1 => "1 caché".into(), n => format!("{n} cachés") }, true).ok {
                        return self.open(Sub::Arrange(l), 0);
                    }
                }
                if r.button(icon::USER, "Profils", "", v.cfg.profile().unwrap_or("Aucun"), true).ok {
                    return self.open(Sub::Profiles, 0);
                }
                r.title("Outils");
                if r.button(icon::SEARCH, "Chercher un réglage…", "", "", true).ok {
                    return self.ask(TextFor::Setting, out);
                }
                if r.button(icon::GLOBE, "Lancer depuis Cocoon", "", "", true).ok {
                    return self.open(Sub::Frontend, 0);
                }
                let n: usize = self.owned.get_or_insert_with(|| v.cfg.owned()).iter().map(|o| o.count).sum();
                if r.button(icon::RESET, "Remettre à zéro…", "", &match n { 0 => "Rien de changé".into(), 1 => "1 réglage changé".into(), n => format!("{n} réglages changés") }, true).ok {
                    self.owned = None;
                    return self.open(Sub::Wipe, 0);
                }
            }
            Page::Second => {
                self.front(r, v, out);
                r.title("Contenu");
                self.cards(r, v);
                if v.live {
                    r.title("Ce jeu");
                    // Les jeux à fiche complète ont leur propre carte.
                    if !v.aim.creatures && let Some(d) = v.core_defs.iter().find(|d| d.group == plan::LAYER) {
                        let (name, help) = words::group(plan::LAYER);
                        let h = r.button(icon::MAP, name, "", shown(d, v.now), true);
                        if h.focused {
                            r.help = Some(help.into());
                        }
                        self.lead(&h, Sub::Core(plan::LAYER), v);
                        if !self.subs.is_empty() { return }
                    }
                    if self.confirm(r, icon::TRASH, "Recommencer sa carte", true) {
                        out.push(Action::ForgetMap);
                    }
                }
            }
        }
    }

    /// Les réglages préférés du joueur, puis de quoi en changer.
    fn mine(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let s = self.values(v);
        // Celui d'une console n'a de sens que sur elle.
        let list: Vec<_> = v.mine.list(List::Pins).iter().filter_map(|i| plan::find(&i.id))
            .filter(|(d, core)| !plan::absent(d) && plan::fits(d.key, v.aim) && (!core || v.core_defs.iter().any(|c| c.key == d.key)) && plan::useful(d.key, &s)).collect();
        for (d, _) in &list {
            self.setting(r, v, d, out);
        }
        if list.is_empty() {
            r.note("Rien ici pour l'instant.");
        }
        r.title("À votre façon");
        r.note(if v.by_touch { "Pour ajouter un réglage ici, ou l'enlever : gardez le doigt dessus, dans n'importe quelle rubrique." } else { "Pour ajouter un réglage ici, ou l'enlever : R2 sur sa ligne, dans n'importe quelle rubrique." });
        if r.button(icon::SEARCH, "Chercher un réglage…", "", "", true).ok {
            return self.ask(TextFor::Setting, out);
        }
        if r.button(icon::LIST, "Ranger mes réglages", "", "", !v.mine.list(List::Pins).is_empty()).ok {
            return self.open(Sub::Arrange(List::Pins), 0);
        }
        let n = v.cfg.count(self.scope);
        if r.button(icon::SLIDERS, "Réglages modifiés", "", &if n == 0 { "Aucun".into() } else { n.to_string() }, n > 0).ok {
            self.open(Sub::Changed, 0);
        }
    }

    /// Une ligne par élément : la direction le déplace, A le montre ou le cache.
    fn arrange(&mut self, r: &mut Rows, v: &View, l: List, out: &mut Vec<Action>) {
        r.note(if l == List::Pins { "Les flèches déplacent, la croix enlève." } else { "Les flèches déplacent, l'interrupteur montre ou cache." });
        let list = v.mine.list(l);
        let mut to = None;
        for (i, item) in list.iter().enumerate() {
            let (ico, name, help) = match l {
                List::Pins => match plan::find(&item.id) {
                    Some((d, core)) => ("", plan::title(d, v.aim), plan::place(d, core)),
                    None => ("", item.id.clone(), String::new()),
                },
                List::Tabs => PAGES.iter().find(|p| p.0 == plan::tab(&item.id)).map_or(("", String::new(), String::new()), |p| (p.1, p.2.into(), about(p.0).into())),
                List::Home => { let b = plan::block(&item.id); (b.0, b.1.into(), b.2.into()) }
            };
            let h = r.row(ROW);
            if h.focused {
                r.help = Some(help);
                r.hints.extend([("◀ ▶", "Monter, descendre"), ("A", if l == List::Pins { "Enlever" } else if item.on { "Cacher" } else { "Montrer" })]);
            }
            let mut step = h.step;
            if let Some(b) = h.rect {
                r.name(b, ico, &name, "", 170.0, !item.on);
                let p = r.ui.painter();
                for (dx, up) in [(-150.0, true), (-106.0, false)] {
                    let c = pos2(b.right() + dx, b.center().y);
                    let can = if up { i > 0 } else { i + 1 < list.len() };
                    p.circle_filled(c, 17.0, r.look.raised);
                    let k = if up { -1.0 } else { 1.0 };
                    let points = [vec2(-6.0, -3.0), vec2(0.0, 3.0), vec2(6.0, -3.0)].map(|q| c + vec2(q.x, q.y * k));
                    p.line(points.to_vec(), Stroke::new(2.2, if can { r.look.text } else { r.look.dim.gamma_multiply(0.4) }));
                    if h.tap.is_some_and(|t| (t.x - c.x).abs() < 21.0) { step = if up { -1 } else { 1 } }
                }
                if l == List::Pins {
                    p.text(pos2(b.right() - 38.0, b.center().y), Align2::CENTER_CENTER, icon::CROSS, icons(20.0), r.look.dim);
                } else {
                    r.switch(b, item.on, egui::Id::unique(("ranger", &item.id)));
                }
                if h.ok || h.tap.is_some_and(|t| t.x > b.right() - 78.0) { out.push(Action::Mine(Do::Flip(l, i))) }
            }
            if step != 0 && let Some(k) = i.checked_add_signed(step as isize).filter(|k| *k < list.len()) {
                out.push(Action::Mine(Do::Move(l, i, k)));
                to = Some(k);
            }
        }
        if v.mine.changed(l) {
            r.title("");
            if self.confirm(r, icon::RESET, "Remettre l'ordre de départ", true) { out.push(Action::Mine(Do::Reset(l))) }
        }
        // La ligne déplacée reste choisie.
        if let Some(k) = to { *r.cursor = k }
    }

    /// Réglages montrés d'emblée dans la rubrique.
    fn front(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        self.groups(r, v, plan::sections(self.page).0, out);
    }

    /// Une ligne par sous-rubrique, avec le nombre de réglages changés.
    fn cards(&mut self, r: &mut Rows, v: &View) {
        self.card_list(r, v, &plan::sections(self.page).1.iter().collect::<Vec<_>>());
    }
    fn card_list(&mut self, r: &mut Rows, v: &View, list: &[&'static Section]) {
        for s in list {
            let list = within(s, |d| !plan::absent(d) && plan::fits(d.key, v.aim));
            if list.is_empty() {
                continue;
            }
            let h = r.button(s.icon, s.name, "", &changed(&list, v.now), true);
            self.lead(&h, Sub::Section(s), v);
            if h.focused {
                r.help = Some(s.help.into());
            }
        }
    }

    /// Une ligne par console : chacune a ses propres réglages, même sans jeu lancé.
    fn consoles(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let owned = self.owned.get_or_insert_with(|| v.cfg.owned()).clone();
        let mine = |id: &str| v.library.shelves.iter().any(|s| s.system == id);
        let (first, then): (Vec<_>, Vec<_>) = crate::game::systems().partition(|s| mine(s.info.id));
        for (head, list) in [("Mes consoles", first), ("Les autres", then)] {
            if !list.is_empty() { r.title(head) }
            for s in list {
                let many = s.info.settings.iter().filter(|d| d.group != plan::LAYER).count();
                let n = owned.iter().find(|o| o.scope == Scope::System && o.system == s.info.id).map_or(0, |o| o.count);
                let value = match n { 0 => format!("{} réglages", many), 1 => "1 changé".into(), n => format!("{n} changés") };
                let h = r.button(icon::CHIP, s.info.name, "", &value, true);
                if h.focused {
                    let names: Vec<_> = plan::core_groups(s.info.settings).into_iter().filter(|g| *g != plan::LAYER).map(|g| words::group(g).0.to_lowercase()).collect();
                    r.help = Some(format!("{} réglages rien que pour elle : {}.", many, names.join(", ")));
                }
                if h.ok {
                    self.picked = Some(Scope::System);
                    (self.cursor, self.follow) = (0, true);
                    out.push(Action::Aim(Some(s.info.id), None));
                    return;
                }
            }
        }
    }

    /// Tout ce qui est propre à la console : le matériel d'abord, le reste en sous-rubriques.
    fn console(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        for g in plan::core_groups(v.core_defs).into_iter().filter(|g| *g != plan::LAYER) {
            let list: Vec<_> = v.core_defs.iter().filter(|d| d.group == g).collect();
            let (name, help) = words::group(g);
            if g == "Console" {
                r.title(name);
                self.settings(r, v, &list, out);
                r.title("Plus de réglages");
                continue;
            }
            let h = r.button(plan::core_icon(g), name, "", &match changed(&list, v.now) { t if t.is_empty() => list.len().to_string(), t => t }, true);
            self.lead(&h, Sub::Core(g), v);
            if !self.subs.is_empty() { return }
            if h.focused {
                r.help = Some(help.into());
            }
        }
        r.title("");
        let list: Vec<_> = v.core_defs.iter().filter(|d| v.cfg.is_set(self.scope, d.key)).collect();
        if !list.is_empty() && self.confirm(r, icon::RESET, "Remettre cette console d'origine", true) {
            out.extend(list.iter().map(|d| Action::Set(self.scope, d.key.into(), None)));
        }
    }

    fn section(&mut self, r: &mut Rows, v: &View, s: &'static Section, out: &mut Vec<Action>) {
        if s.groups.iter().any(|g| g.contains(", ")) {
            r.note(if cfg!(target_os = "android") { "Pour une combinaison, tenez le premier bouton et appuyez sur le suivant." } else { "Échap efface. Pour une combinaison, tenez la première touche et appuyez sur la suivante." });
        }
        self.groups(r, v, s.groups, out);
        if v.aim.system.is_none() && s.groups.iter().any(|g| g.starts_with("Joueur")) {
            r.note("Les boutons propres à une console (X, Y, L, R, C, Z…) apparaissent quand on la choisit en haut.");
        }
        let list: Vec<_> = crate::options::OPTIONS.iter().filter(|d| s.groups.contains(&d.group)).collect();
        self.restore(r, v, &list, out);
    }

    /// Remet d'un coup une sous-rubrique comme à l'origine.
    fn restore(&mut self, r: &mut Rows, v: &View, list: &[&'static SettingDef], out: &mut Vec<Action>) {
        let mine: Vec<_> = list.iter().filter(|d| v.cfg.is_set(self.scope, d.key)).collect();
        if mine.is_empty() {
            return;
        }
        r.title("");
        if self.confirm(r, icon::RESET, "Rétablir toute cette page", true) {
            out.extend(mine.iter().map(|d| Action::Set(self.scope, d.key.into(), None)));
        }
    }

    fn found(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let all = crate::options::OPTIONS.iter().map(|d| (d, false)).chain(v.core_defs.iter().map(|d| (d, true)));
        let list: Vec<_> = all.map(|(d, core)| (d, plan::place(d, core)))
            .filter(|(d, place)| !plan::absent(d) && plan::matches(d, place, &self.wanted)).collect();
        if list.is_empty() {
            r.note("Aucun réglage ne correspond.");
        }
        self.placed(r, v, &list, out);
    }

    /// Réglages changés au niveau choisi.
    fn changes(&self, v: &View) -> Vec<(&'static SettingDef, String)> {
        let all = crate::options::OPTIONS.iter().map(|d| (d, false)).chain(v.core_defs.iter().map(|d| (d, true)));
        all.filter(|(d, _)| v.cfg.is_set(self.scope, d.key)).map(|(d, core)| (d, plan::place(d, core))).collect()
    }

    fn changed(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let list = self.changes(v);
        if list.is_empty() {
            return r.note("Vous n'avez rien changé ici.");
        }
        self.placed(r, v, &list, out);
        r.title("");
        if self.confirm(r, icon::RESET, "Remettre tout ceci à zéro", true) {
            out.extend(list.iter().map(|(d, _)| Action::Set(self.scope, d.key.into(), None)));
        }
    }

    /// Réglages venus de plusieurs rubriques, sous le nom de chacune.
    fn placed(&mut self, r: &mut Rows, v: &View, list: &[(&'static SettingDef, String)], out: &mut Vec<Action>) {
        let mut last = "";
        for (d, place) in list {
            if place != last {
                r.title(place);
                last = place;
            }
            self.setting(r, v, d, out);
        }
    }

    /// Valeur entre deux flèches, calée à droite.
    fn arrows(&self, r: &Rows, b: Rect, text: &str, on: bool, ink: Color32) -> Rect {
        let p = r.ui.painter();
        let right = b.right() - 12.0;
        let c = if on { r.look.dim } else { r.look.raised };
        p.text(pos2(right, b.center().y), Align2::RIGHT_CENTER, icon::RIGHT, icons(13.0), c);
        let w = label(p, pos2(right - 20.0, b.center().y), Align2::RIGHT_CENTER, text, bold(14.0), ink, b.width() * 0.5);
        p.text(pos2(right - 27.0 - w, b.center().y), Align2::RIGHT_CENTER, icon::LEFT, icons(13.0), c);
        Rect::from_min_max(pos2(right - 20.0 - w, b.top()), pos2(right - 20.0, b.bottom()))
    }

    fn groups(&mut self, r: &mut Rows, v: &View, wanted: &[&'static str], out: &mut Vec<Action>) {
        let s = self.values(v);
        for (i, g) in wanted.iter().enumerate() {
            let list: Vec<_> = crate::options::OPTIONS.iter().filter(|d| d.group == *g && !plan::absent(d) && plan::fits(d.key, v.aim)).collect();
            if (i > 0 || g.contains(", ") && wanted.len() > 1) && list.iter().any(|d| plan::useful(d.key, &s)) {
                r.title(g);
            }
            self.settings(r, v, &list, out);
        }
    }

    /// Une ligne par réglage, sans ceux qui n'auraient aucun effet.
    fn settings(&mut self, r: &mut Rows, v: &View, list: &[&'static SettingDef], out: &mut Vec<Action>) {
        let s = self.values(v);
        for d in list {
            if plan::useful(d.key, &s) {
                self.setting(r, v, d, out);
            }
        }
    }

    fn setting(&mut self, r: &mut Rows, v: &View, d: &'static SettingDef, out: &mut Vec<Action>) {
        self.setting_row(r, v, d, out);
        // En bas, il y a la place : chaque réglage s'explique sous sa ligne.
        if r.low && !matches!(d.kind, Kind::Bind(_)) {
            let s = self.values(v);
            let mut t = words::help(d);
            if matches!(d.kind, Kind::Choice(_)) && s.text(d.key) != "auto" && let about = words::choice(d.key, s.text(d.key)) && !about.is_empty() {
                t = format!("{t}\n{} : {about}", shown(d, &s));
            }
            r.note(&t);
        }
    }
    fn setting_row(&mut self, r: &mut Rows, v: &View, d: &'static SettingDef, out: &mut Vec<Action>) {
        let s = self.values(v);
        // Sur l'écran du bas, un choix passe au suivant : pas de page à ouvrir.
        let helped = v.helped || r.low;
        let id = egui::Id::unique(("réglage", d.key));
        let h = r.row(ROW);
        let mine = v.cfg.is_set(self.scope, d.key);
        if h.focused {
            r.def = Some(d);
            let mut t = words::help(d);
            // Sans second écran, l'explication du choix en cours suit celle du réglage.
            if !helped && matches!(d.kind, Kind::Choice(_)) {
                t = format!("{t} {}", words::choice(d.key, s.text(d.key)));
            }
            if !helped && v.cfg.effective().0.get(d.key) != s.0.get(d.key) {
                t = format!("En ce moment, un autre réglage passe avant celui-ci. {t}");
            }
            r.help = Some(t);
            if mine {
                r.hints.push(("X", "Rétablir"));
            }
        }
        let loved = v.mine.pinned(d.key);
        if h.focused { r.hints.push(("R2", if loved { "Enlever de mes réglages" } else { "Garder dans mes réglages" })) }
        if h.pin || h.long {
            return out.push(Action::Mine(Do::Pin(d.key)));
        }
        let mut set = |x: Option<Value>| out.push(Action::Set(self.scope, d.key.into(), x));
        if h.reset && mine {
            return set(None);
        }
        let Some(b) = h.rect else {
            return;
        };
        // Un point signale ce qui a été changé à ce niveau, une étoile un réglage préféré.
        let left = pos2(b.left() + 9.0, b.center().y);
        if loved && self.page != Page::Mine {
            r.ui.painter().text(left - vec2(1.5, 0.0), Align2::CENTER_CENTER, icon::STAR, icons(9.0), if mine { r.look.accent } else { r.look.dim });
        } else if mine {
            r.ui.painter().circle_filled(left, 2.5, r.look.accent);
        }
        let half = b.width() * 0.5;
        match d.kind {
            Kind::Bool(_) => {
                let on = s.bool(d.key);
                r.name(b, "", &plan::title(d, v.aim), "", 70.0, false);
                r.switch(b, on, id);
                if Rows::flipped(&h) || h.step != 0 {
                    set(Some(Value::Bool(if h.step != 0 { h.step > 0 } else { !on })));
                }
            }
            Kind::Int { min, max, .. } => {
                r.name(b, "", &plan::title(d, v.aim), "", half, false);
                let x = s.int(d.key);
                let step = match max - min { 0..=40 => 1, 41..=120 => 1, 121..=400 => 5, _ => 16 };
                if let Some(f) = self.slider(r, b, id, x as f64, min as f64, max as f64, 1.0, &words::number(d, x)) {
                    set(Some(Value::Int(f.round() as i64)));
                } else if h.step != 0 {
                    set(Some(Value::Int((x + h.step * step * if step == 1 && max - min > 40 { self.boost } else { 1 }).clamp(min, max))));
                }
                if h.focused { r.hints.push(("◀ ▶", "Régler")); }
            }
            Kind::Float { min, max, .. } => {
                r.name(b, "", &plan::title(d, v.aim), "", half, false);
                let x = s.float(d.key);
                if let Some(f) = self.slider(r, b, id, x, min, max, 0.0, &format!("{x:.2}")) {
                    set(Some(Value::Float(f)));
                } else if h.step != 0 {
                    set(Some(Value::Float((x + h.step as f64 * (max - min) / 100.0 * self.boost as f64).clamp(min, max))));
                }
                if h.focused { r.hints.push(("◀ ▶", "Régler")); }
            }
            Kind::Choice(list) => {
                let at = list.iter().position(|c| c.0 == s.text(d.key)).unwrap_or(0);
                r.name(b, "", &plan::title(d, v.aim), "", half + 30.0, false);
                let word = self.arrows(r, b, list[at].1, true, r.look.text);
                // Au doigt : chaque flèche dans son sens, le mot ouvre la liste, le reste choisit la ligne.
                let near = |x: f32| h.tap.is_some_and(|p| (p.x - x).abs() < 22.0);
                let step = if h.step != 0 { h.step } else if near(word.right() + 14.0) { 1 } else if near(word.left() - 14.0) { -1 }
                    // Le second écran montre déjà tous les choix : une liste ici les répéterait.
                    else if helped && (h.ok || h.tap.is_some_and(|p| word.x_range().contains(p.x))) { 1 } else { 0 };
                if step != 0 {
                    let to = (at as i64 + step).rem_euclid(list.len() as i64) as usize;
                    set(Some(Value::Text(list[to].0.into())));
                } else if h.ok || h.tap.is_some_and(|p| word.x_range().contains(p.x)) {
                    self.open(Sub::Choice(d), at);
                }
                if h.focused { r.hints.extend([("◀ ▶", "Changer"), ("A", if helped { "Suivant" } else { "Liste" })]); }
            }
            Kind::Color(_) => {
                r.name(b, "", &plan::title(d, v.aim), "", 80.0, false);
                let c = parse_color(s.text(d.key)).unwrap_or_default();
                let q = Rect::from_center_size(pos2(b.right() - 36.0, b.center().y), vec2(44.0, 24.0));
                r.ui.painter().rect(q, 7.0, Color32::from_rgb(c[0], c[1], c[2]), Stroke::new(1.5, r.look.dim), StrokeKind::Inside);
                if h.ok || h.tap.is_some_and(|p| q.expand(12.0).contains(p)) {
                    self.open(Sub::Color(d), 0);
                }
            }
            Kind::Path(ext) => {
                let t = s.text(d.key);
                let name = if ext == ["slangp"] { presets::name(t).to_string() } else { Path::new(t).file_name().unwrap_or_default().to_string_lossy().into_owned() };
                r.name(b, "", &plan::title(d, v.aim), "", half, false);
                let name = if name.is_empty() { "Choisir…".into() } else { name };
                label(r.ui.painter(), pos2(b.right() - 14.0, b.center().y), Align2::RIGHT_CENTER, &name, body(14.0), r.look.dim, half);
                if h.ok || h.tap.is_some_and(|p| p.x > b.center().x) {
                    out.push(Action::Browse(ext, BrowseFor::Setting(d.key)));
                }
            }
            Kind::Bind(_) => {
                let waiting = self.capture == Some(d.key);
                r.name(b, "", &plan::title(d, v.aim), "", half, false);
                let t = s.text(d.key);
                let text = if waiting { "Appuyez…".into() } else { readable(t) };
                let ink = if waiting { r.look.accent } else if t.is_empty() { r.look.dim } else { r.look.text };
                let p = r.ui.painter();
                let g = p.layout_no_wrap(text, bold(13.5), ink);
                let q = Rect::from_min_size(pos2(b.right() - 12.0 - g.size().x - 20.0, b.center().y - 14.0), vec2(g.size().x + 20.0, 28.0));
                p.rect(q, 8.0, r.look.panel, Stroke::new(1.0, if waiting { r.look.accent } else { r.look.raised }), StrokeKind::Inside);
                p.galley(q.center() - g.size() / 2.0, g, ink);
                if h.ok || h.tap.is_some_and(|p| q.expand(12.0).contains(p)) {
                    self.capture = Some(d.key);
                }
            }
        }
    }

    /// Curseur au doigt ou à la souris. Rend la nouvelle valeur s'il a bougé.
    #[allow(clippy::too_many_arguments)]
    fn slider(&self, r: &Rows, b: Rect, id: egui::Id, x: f64, min: f64, max: f64, step: f64, text: &str) -> Option<f64> {
        let track = Rect::from_min_max(pos2(b.center().x + 2.0, b.center().y - 2.5), pos2(b.right() - 100.0, b.center().y + 2.5));
        let resp = r.ui.interact(track.expand2(vec2(10.0, 18.0)), id, Sense::click_and_drag());
        let t = if max > min { ((x - min) / (max - min)).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let p = r.ui.painter();
        p.rect_filled(track, 2.5, mix(r.look.raised, r.look.dim, 0.35));
        let knob = pos2(track.left() + track.width() * t, track.center().y);
        p.rect_filled(Rect::from_min_max(track.min, pos2(knob.x, track.bottom())), 2.5, r.look.accent);
        p.circle_filled(knob, if resp.is_pointer_button_down_on() { 10.0 } else { 7.5 }, Color32::WHITE);
        p.circle_stroke(knob, 7.5, Stroke::new(1.5, r.look.accent));
        label(p, pos2(b.right() - 14.0, b.center().y), Align2::RIGHT_CENTER, text, bold(14.0), r.look.text, 78.0);
        let at = slid(r.ui, &resp)?;
        let f = ((at.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64 * (max - min) + min;
        let f = if step > 0.0 { min + ((f - min) / step).round() * step } else { f };
        (f != x).then_some(f.clamp(min, max))
    }

    /// Demande un second appui avant d'agir.
    fn confirm(&mut self, r: &mut Rows, ico: &str, text: &'static str, on: bool) -> bool {
        let armed = self.armed == Some(text);
        let h = r.button(ico, if armed { "Appuyer encore pour confirmer" } else { text }, "", "", on);
        if armed && let Some(b) = h.rect {
            r.ui.painter().rect_stroke(b.shrink2(vec2(0.0, SPACE)), 14.0, Stroke::new(2.5, WARN), StrokeKind::Outside);
        }
        if h.ok {
            self.armed = (!armed).then_some(text);
        }
        h.ok && armed
    }

    /// L'essentiel d'une partie ; le reste est derrière « Autres actions ».
    fn game(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        if r.button(icon::PLAY, "Reprendre", "", "", true).ok {
            out.push(Action::Resume);
        }
        let used = v.slots.get(v.slot as usize).and_then(|s| s.as_ref());
        if r.button(icon::SAVE, "Sauvegarder ici", "", &if v.now.bool("emu.slot_auto") { "Nouvel emplacement".into() } else { format!("Emplacement {}", v.slot) }, true).ok {
            out.push(Action::Quick);
        }
        if r.button(icon::LOAD, "Reprendre la sauvegarde", "", &used.map_or("Vide".into(), |s| ago(s.age())), used.is_some()).ok {
            out.push(Action::Load(v.slot));
        }
        if v.undo.0 && r.button(icon::BACK, "Annuler le chargement", "", "", true).ok {
            out.push(Action::UndoLoad);
        }
        if let Some(c) = v.cheats && r.button(icon::WAND, "Codes de triche", "", &match c.active() { 0 => String::new(), 1 => "1 actif".into(), n => format!("{n} actifs") }, true).ok {
            return self.open(Sub::Cheats, 0);
        }
        if r.button(icon::PLUS, "Autres actions", "", "", true).ok {
            return self.open(Sub::More, 0);
        }
        if r.button(icon::HOME, "Retour à l'accueil", "", "", true).ok {
            out.push(Action::Home);
        }
        if self.confirm(r, icon::QUIT, "Quitter", true) {
            out.push(Action::Quit);
        }
    }

    fn more(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let h = r.button(icon::FAST, "Avance rapide", "", "", true);
        if let Some(b) = h.rect {
            r.switch(b, v.fast, egui::Id::unique("avance"));
        }
        if h.ok {
            out.push(Action::Fast);
        }
        if r.button(icon::CAMERA, "Capture d'écran", "", "", true).ok {
            out.push(Action::Capture);
        }
        if self.confirm(r, icon::RESET, "Redémarrer la console", true) {
            out.push(Action::Reset);
        }
        if r.button(icon::PLUS, "Appliquer une traduction…", "", "", true).ok {
            out.push(Action::Browse(&["ips", "ups", "bps"], BrowseFor::Patch));
        }
        if r.button(icon::FOLDER, "Ouvrir un jeu…", "", "", true).ok {
            out.push(Action::Browse(&[], BrowseFor::Game));
        }
    }

    fn cheats(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let Some(c) = v.cheats else { return };
        for (i, x) in c.list.iter().enumerate() {
            let under = if x.name == x.code { "" } else { &x.code };
            let h = r.row(if under.is_empty() { ROW } else { 58.0 });
            if let Some(b) = h.rect {
                r.name(b, "", &x.name, under, 70.0, false);
                r.switch(b, x.on, egui::Id::unique(("code", i)));
            }
            if h.focused {
                let armed = self.armed == Some("code");
                r.hints.extend([("A", if x.on { "Couper" } else { "Activer" }), ("X", if armed { "Confirmer" } else { "Effacer" })]);
            }
            if h.reset {
                if self.armed == Some("code") {
                    out.push(Action::Cheat(cheats::Do::Remove(i)));
                }
                self.armed = (self.armed != Some("code")).then_some("code");
            } else if Rows::flipped(&h) {
                out.push(Action::Cheat(cheats::Do::Switch(i)));
            }
        }
        if r.button(icon::PLUS, "Écrire un code…", "", "", true).ok {
            return self.ask(TextFor::Cheat, out);
        }
        if c.active() > 0 && r.button(icon::CROSS, "Tout couper", "", "", true).ok {
            out.push(Action::Cheat(cheats::Do::AllOff));
        }
        if !c.extra.is_empty() {
            r.note(&format!("Donnés au lancement : {}", c.extra.join(", ")));
        }
        if c.known.is_empty() {
            r.note("Aucun code connu pour ce jeu. Vous pouvez en écrire un : Game Genie, Action Replay ou GameShark.");
            return;
        }
        r.title("Codes connus pour ce jeu");
        if r.button(icon::SEARCH, "Chercher un code…", "", "", true).ok {
            return self.ask(TextFor::Code, out);
        }
        for (i, k) in c.known.iter().enumerate() {
            if r.button(icon::LIST, &k.title, "", &k.list.len().to_string(), true).ok {
                self.open(Sub::Known(i), 0);
            }
        }
        r.note("Choisissez la version qui correspond à votre jeu : un code prévu pour une autre région peut ne rien faire, ou bloquer la partie.");
    }

    fn known(&mut self, r: &mut Rows, v: &View, i: usize, out: &mut Vec<Action>) {
        let Some(k) = v.cheats.and_then(|c| c.known.get(i)) else { return };
        r.title(&k.title);
        for (j, x) in k.list.iter().enumerate() {
            code_row(r, v, (i, j), x, out);
        }
    }

    /// Codes connus dont le nom contient les mots cherchés, toutes versions du jeu réunies.
    fn codes(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        if r.button(icon::SEARCH, "Chercher un code…", "", &self.wanted_code, true).ok {
            return self.ask(TextFor::Code, out);
        }
        let want = plan::plain(&self.wanted_code);
        let mut left = 100;
        for (i, k) in v.cheats.iter().flat_map(|c| c.known.iter().enumerate()) {
            let mut titled = false;
            for (j, x) in k.list.iter().enumerate() {
                let name = plan::plain(&x.0);
                if left == 0 || !want.split_whitespace().all(|w| name.contains(w)) {
                    continue;
                }
                if !std::mem::replace(&mut titled, true) {
                    r.title(&k.title);
                }
                left -= 1;
                code_row(r, v, (i, j), x, out);
            }
        }
        match left {
            100 => r.note("Rien trouvé. Les codes connus sont écrits en anglais : lives, energy, money, jump…"),
            0 => r.note("Seuls les cent premiers sont montrés : ajoutez un mot."),
            _ => {}
        }
    }

    fn states(&mut self, r: &mut Rows, v: &View, images: &mut Images, out: &mut Vec<Action>) {
        if v.undo.1.is_some() && self.confirm(r, icon::BACK, "Annuler la dernière sauvegarde", true) {
            out.push(Action::UndoSave);
        }
        for (i, (b, name)) in v.backups.into_iter().flatten().zip(["Sauvegarde de secours", "Secours de la partie précédente", "Secours de la partie d'avant"]).enumerate() {
            if let Some(b) = b && r.button(icon::CLOCK, name, "", &ago(b.age()), true).ok {
                out.push(Action::LoadBackup(i));
            }
        }
        if !v.live {
            self.front(r, v, out);
            r.title("Emplacements d'un jeu");
            return r.note("Les dix emplacements d'un jeu apparaissent ici pendant la partie. Sur l'accueil, l'écran du bas montre ses moments gardés.");
        }
        for (i, s) in v.slots.iter().enumerate() {
            let slot = i as u32;
            let h = r.row(76.0);
            if h.focused {
                r.slot = Some(i);
                r.hop |= h.step != 0;
                *r.named.borrow_mut() = format!("Emplacement {i}");
                r.hints.extend(if s.is_some() { &[("A", "Charger"), ("Y", "Sauvegarder"), ("X", "Effacer")][..] } else { &[("A", "Sauvegarder ici")] }.iter().copied());
                r.help = Some(if s.is_some() { "Choisissez-le pour revenir à ce moment de la partie. Y le remplace par la partie en cours." } else { "Choisissez-le pour garder la partie telle qu'elle est maintenant." }.into());
            }
            let mut save = h.ok && s.is_none() || h.alt;
            let mut load = h.ok && s.is_some();
            let mut erase = h.reset && s.is_some();
            if let Some(b) = h.rect {
                let look = r.look;
                let thumb = Rect::from_min_size(pos2(b.left() + 12.0, b.top() + 8.0), vec2(84.0, 60.0));
                r.ui.painter().rect_filled(thumb, 7.0, look.panel);
                match s {
                    Some(s) => {
                        if let Some(p) = &s.picture {
                            let t = images.get(r.ui.ctx(), &format!("état {i}"), s.stamp(), false, || (p.width, p.height, p.rgba.clone()));
                            picture_rounded(r.ui.painter(), &t, thumb, cover(t.resolution_vec2(), thumb.size()), 7);
                        }
                    }
                    None => { r.ui.painter().text(thumb.center(), Align2::CENTER_CENTER, icon::PLUS, icons(20.0), look.dim); }
                }
                if slot == v.slot {
                    r.ui.painter().rect_stroke(thumb, 7.0, Stroke::new(2.0, look.accent), StrokeKind::Outside);
                }
                let x = thumb.right() + 14.0;
                let p = r.ui.painter();
                label(p, pos2(x, b.center().y - 10.0), Align2::LEFT_CENTER, &format!("Emplacement {i}"), bold(15.5), look.text, 150.0);
                let armed = self.armed == Some(ERASE[i]);
                let under = match s { _ if armed => "Effacer : appuyer encore".into(), Some(s) => ago(s.age()), None => "Vide".into() };
                label(p, pos2(x, b.center().y + 11.0), Align2::LEFT_CENTER, &under, body(13.0), if armed { WARN } else { look.dim }, 160.0);
                // Au doigt : les mêmes actions, en boutons.
                let small = |k: f32, ico: &str| {
                    let q = Rect::from_center_size(pos2(b.right() - 26.0 - k * 42.0, b.center().y), vec2(38.0, 44.0));
                    let resp = r.ui.interact(q, egui::Id::unique(("état", i, ico)), Sense::click());
                    r.ui.painter().text(q.center(), Align2::CENTER_CENTER, ico, icons(20.0), if resp.hovered() { look.text } else { look.dim });
                    resp.clicked()
                };
                if s.is_some() {
                    erase |= small(0.0, icon::TRASH);
                    save |= small(1.0, icon::SAVE);
                    load |= small(2.0, icon::PLAY);
                } else {
                    save |= small(0.0, icon::SAVE);
                }
                if erase {
                    load = false;
                    self.armed = (!armed).then_some(ERASE[i]);
                    if armed {
                        out.push(Action::Erase(slot));
                    }
                }
            }
            if save {
                out.push(Action::Save(slot));
            } else if load {
                out.push(Action::Load(slot));
            }
        }
        r.title("Reprise");
        self.front(r, v, out);
    }

    fn library_page(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let l = v.library;
        if r.button(icon::PLUS, "Choisir un dossier de jeux", "Une console, ou le dossier qui les contient toutes", "", true).ok {
            out.push(Action::AddRoot);
        }
        let n = l.count();
        if r.button(icon::RESET, "Chercher les nouveaux jeux", "", &if l.busy() { "En cours…".into() } else { format!("{n} jeu{}", if n > 1 { "x" } else { "" }) }, !l.roots.is_empty() && !l.busy()).ok {
            out.push(Action::Rescan);
        }
        if l.arranged() && r.button(icon::LIST, "Remettre les consoles dans l'ordre de départ", "", "", true).ok {
            out.push(Action::Unsort);
        }
        let working = v.covers.progress();
        let value = match working { Some((a, b)) => format!("{a} / {b}"), None => match v.covers.missing(l).len() { 0 if n > 0 => "Complet".into(), x => format!("{x} à trouver") } };
        if r.button(icon::SCREEN, if working.is_some() { "Arrêter les jaquettes" } else { "Télécharger les jaquettes" }, "Depuis libretro.com ; seuls les titres sont envoyés", &value, n > 0).ok {
            out.push(Action::Covers);
        }
        if !l.roots.is_empty() {
            r.title("Dossiers choisis");
            for (i, root) in l.roots.iter().enumerate().take(ROOTS.len()) {
                let name = crate::library::root_name(root);
                let armed = self.armed == Some(ROOTS[i]);
                let h = r.button(icon::FOLDER, crate::library::tail(&name), if armed { "Appuyer encore : le dossier quitte la liste, rien n'est effacé" } else { &name }, if armed { "" } else { "Retirer" }, true);
                if h.ok {
                    self.armed = (!armed).then_some(ROOTS[i]);
                    if armed {
                        out.push(Action::DropRoot(i));
                    }
                }
            }
        }
        if !l.unknown.is_empty() {
            r.title("Dossiers dont la console est inconnue");
            for d in l.unknown.iter().take(24) {
                let h = r.button(icon::FOLDER, crate::library::tail(d), "", "Quelle console ?", true);
                if h.focused { r.help = Some(format!("{d} : son nom ne dit pas la console, ou elle n'est pas prise en charge. Choisissez-la pour voir ses jeux.")); }
                if h.ok { return self.open(Sub::Kind(d.clone()), 0) }
            }
        }
        r.title("Autrement");
        if r.button(icon::DISC, "Ouvrir un fichier…", "Un jeu seul, ou un bios à installer", "", true).ok {
            out.push(super::start::by_hand());
        }
    }

    fn profiles(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        r.note("Un profil garde tous vos réglages sous un nom. Cocoon peut lancer un jeu avec le profil de votre choix.");
        let now = v.cfg.profile();
        let tick = |on: bool| if on { icon::CHECK } else { icon::USER };
        if r.button(tick(now.is_none()), "Aucun profil", "", "", true).ok {
            out.push(Action::Profile(None));
        }
        for p in v.cfg.profiles() {
            let h = r.button(tick(now == Some(&p)), &p, "", "", true);
            if h.focused {
                r.hints.extend([("A", "Utiliser"), ("X", if self.armed == Some("profil") { "Confirmer" } else { "Effacer" })]);
            }
            if h.reset {
                if self.armed == Some("profil") {
                    out.push(Action::EraseProfile(p.clone()));
                }
                self.armed = (self.armed != Some("profil")).then_some("profil");
            } else if h.ok {
                self.profile_name = p.clone();
                out.push(Action::Profile(Some(p)));
            }
        }
        r.title("Enregistrer les réglages actuels");
        let name = self.profile_name.trim().to_string();
        if r.button(icon::KEYS, "Nom du profil", "", if name.is_empty() { "Écrire…" } else { &name }, true).ok {
            self.ask(TextFor::Profile, out);
            return;
        }
        let known = v.cfg.profiles().contains(&name);
        if r.button(icon::SAVE, if known { "Remplacer ce profil" } else { "Créer ce profil" }, "", "", !name.is_empty()).ok {
            out.push(Action::SaveProfile(name));
        }
        if r.button(icon::FOLDER, "Lancer depuis Cocoon…", "", "", true).ok {
            self.open(Sub::Frontend, 0);
        }
    }

    /// Tout ce qu'il faut pour lancer un jeu depuis un autre programme.
    fn frontend(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        r.title("Ajouter MultiEmuRust à Cocoon ou Daijishō");
        let n = v.cfg.profiles().len();
        r.note(&format!("Un fichier par console, avec plusieurs façons de jouer{}. Dans Cocoon : Settings, Library & data, Platforms, Custom players, puis Select.",
            match n { 0 => ". Chaque profil que vous enregistrez en ajoute une".into(), 1 => " et votre profil".into(), n => format!(" et vos {n} profils") }));
        if r.button(icon::SAVE, "Créer les fichiers", if cfg!(target_os = "android") { "Dans Téléchargements, dossier MultiEmuRust" } else { "À côté des réglages, dossier frontends" }, "", true).ok {
            out.push(Action::Frontends);
        }
        r.title("Lancer avec les réglages de cette partie");
        let (android, c) = (v.launch.extras(), v.launch.command());
        if android.is_empty() {
            r.note("Aucune option pour l'instant : les réglages enregistrés suffisent.");
        } else {
            r.note(&android);
            if r.button(icon::COPY, "Copier pour Cocoon", "À ajouter aux arguments de lancement", "", true).ok {
                out.push(Action::Copy(android));
            }
        }
        if r.button(icon::COPY, "Copier la commande pour PC", "", "", true).ok {
            out.push(Action::Copy(c));
        }
        r.title("Mots simples");
        r.note("À écrire « -e mot valeur » dans Cocoon, « --mot valeur » sur PC. Une option mal écrite est ignorée : le jeu se lance quand même.");
        for (w, values, about) in [("style", "net, grand, tele, arcade, poche…", "image toute prête"), ("profile", "nom", "un de vos profils"), ("state", "0 à 9, auto, last, none", "où reprendre la partie"),
            ("tab", "game, map, bag, moments…", "onglet du compagnon"), ("menu", "true, false", "ouvrir le menu d'abord"), ("cheat", "code;code", "codes de triche"), ("patch", "fichier", "traduction ou modification")]
            .into_iter().chain(crate::launch::WORDS.iter().map(|w| (w.0, w.2, w.3))) {
            let h = r.button("", w, about, values, true);
            if h.ok {
                out.push(Action::Copy(format!("-e {w} ")));
            }
        }
    }

    /// Saisie : boîte du système sous Android, page d'écriture ailleurs.
    fn ask(&mut self, what: TextFor, out: &mut Vec<Action>) {
        if cfg!(target_os = "android") {
            let now = self.field(what).clone();
            out.push(Action::AskText(what, now));
        } else {
            self.open(Sub::Text(what), 0);
        }
    }

    fn field(&mut self, what: TextFor) -> &mut String {
        match what {
            TextFor::Game => &mut self.start.find,
            TextFor::Profile => &mut self.profile_name,
            TextFor::Search => &mut self.search,
            TextFor::Setting => &mut self.wanted,
            TextFor::Cheat => &mut self.code,
            TextFor::Code => &mut self.wanted_code,
        }
    }

    /// Ouvre la saisie d'un texte demandé par le compagnon, sur un ordinateur.
    #[cfg(not(target_os = "android"))]
    pub fn write(&mut self, what: TextFor) {
        self.open(Sub::Text(what), 0);
    }

    /// Le texte demandé par `ask` est arrivé.
    pub fn answered(&mut self, what: TextFor, text: String) -> Option<Action> {
        let some = !text.trim().is_empty();
        if what == TextFor::Cheat {
            self.code.clear();
            return some.then(|| Action::Cheat(cheats::Do::Write(text)));
        }
        if what == TextFor::Game {
            self.start.found(text.trim().into());
            self.go(Page::Game);
            return None;
        }
        *self.field(what) = text;
        match what {
            TextFor::Search if some => self.open(Sub::Found, 0),
            TextFor::Code if some => self.open(Sub::Codes, 0),
            TextFor::Setting if some => self.open(Sub::Search, 0),
            _ => {}
        }
        None
    }

    fn text(&mut self, r: &mut Rows, what: TextFor, out: &mut Vec<Action>) {
        let hint = asked(what).1;
        let e = egui::TextEdit::singleline(self.field(what)).font(body(18.0)).desired_width(f32::INFINITY).margin(egui::Margin::same(12)).hint_text(hint);
        r.ui.add_space(8.0);
        r.ui.add(e).request_focus();
        r.ui.add_space(8.0);
        if r.button(icon::CHECK, "Valider", "", "", true).ok {
            self.back();
            let text = self.field(what).clone();
            out.extend(self.answered(what, text));
        }
    }

    fn choice(&mut self, r: &mut Rows, v: &View, d: &'static SettingDef, out: &mut Vec<Action>) {
        let Kind::Choice(list) = d.kind else { return };
        let s = self.values(v);
        for (k, l) in list {
            let on = s.text(d.key) == *k;
            let h = r.button("", l, "", "", true);
            if on && let Some(b) = h.rect {
                r.ui.painter().text(pos2(b.right() - 24.0, b.center().y), Align2::CENTER_CENTER, icon::CHECK, icons(18.0), r.look.accent);
            }
            if h.focused {
                let t = words::choice(d.key, k);
                r.help = Some(if t.is_empty() { words::help(d) } else { t.into() });
            }
            if h.ok {
                out.push(Action::Set(self.scope, d.key.into(), Some(Value::Text(k.to_string()))));
                self.back();
            }
        }
    }

    fn color(&mut self, r: &mut Rows, v: &View, d: &'static SettingDef, out: &mut Vec<Action>) {
        let s = self.values(v);
        let mut c = parse_color(s.text(d.key)).unwrap_or_default();
        let before = c;
        let (q, _) = r.ui.allocate_exact_size(vec2(r.ui.available_width(), 60.0), Sense::hover());
        r.ui.painter().rect_filled(q.shrink2(vec2(0.0, 6.0)), 11.0, Color32::from_rgb(c[0], c[1], c[2]));
        for (i, n) in ["Rouge", "Vert", "Bleu"].into_iter().enumerate() {
            let h = r.row(ROW);
            let Some(b) = h.rect else { continue };
            r.name(b, "", n, "", b.width() * 0.5, false);
            let x = c[i] as f64;
            if let Some(f) = self.slider(r, b, egui::Id::unique(("couleur", i)), x, 0.0, 255.0, 1.0, &c[i].to_string()) {
                c[i] = f as u8;
            } else if h.step != 0 {
                c[i] = (c[i] as i64 + h.step * 3 * self.boost).clamp(0, 255) as u8;
            }
        }
        // Teintes toutes prêtes.
        const READY: [u32; 16] = [0x000000, 0x1A1C22, 0x4A4E5A, 0x9AA0AE, 0xFFFFFF, 0x9BBC0F, 0x8BAC0F, 0x306230, 0x0F380F, 0xE0F8D0, 0x3B2A6B, 0x7A2430, 0x20406A, 0xF2C14E, 0xD9534F, 0x5BC0BE];
        let w = r.ui.available_width() / 8.0;
        let (q, resp) = r.ui.allocate_exact_size(vec2(w * 8.0, 92.0), Sense::click());
        for (i, hex) in READY.into_iter().enumerate() {
            let k = [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8];
            let b = Rect::from_min_size(q.min + vec2((i % 8) as f32 * w, 8.0 + (i / 8) as f32 * 42.0), vec2(w, 40.0)).shrink(4.0);
            r.ui.painter().rect(b, 8.0, Color32::from_rgb(k[0], k[1], k[2]), Stroke::new(1.0, r.look.raised), StrokeKind::Inside);
            if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| b.contains(p)) {
                c = k;
            }
        }
        if c != before {
            out.push(Action::Set(self.scope, d.key.into(), Some(Value::Text(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])))));
        }
    }

    fn preset(&mut self, r: &mut Rows, v: &View, path: &str, name: &str, under: &str, out: &mut Vec<Action>) {
        let on = v.now.text("shader.preset") == path && v.now.bool("shader.enabled");
        let loved = v.favorites.iter().any(|f| f == path);
        let h = r.button("", name, under, "", true);
        if let Some(b) = h.rect {
            let q = Rect::from_center_size(pos2(b.right() - 24.0, b.center().y), vec2(40.0, 44.0));
            let star = r.ui.interact(q, egui::Id::unique(("favori", path, r.n)), Sense::click());
            let ink = if loved { WARN } else { mix(r.look.raised, r.look.dim, 0.3) };
            r.ui.painter().text(q.center(), Align2::CENTER_CENTER, icon::STAR, icons(18.0), ink);
            if star.clicked() {
                return out.push(Action::Favorite(path.into()));
            }
            if on {
                let (at, a) = (pos2(b.right() - 58.0, b.center().y), r.look.accent);
                if v.shader_loading {
                    let t = r.ui.input(|i| i.time) as f32 * 6.0;
                    r.ui.painter().circle_stroke(at, 8.0, Stroke::new(2.0, r.look.raised));
                    r.ui.painter().circle_filled(at + vec2(t.cos(), t.sin()) * 8.0, 3.0, a);
                } else {
                    r.ui.painter().text(at, Align2::CENTER_CENTER, icon::CHECK, icons(18.0), a);
                }
            }
        }
        if h.focused {
            r.hints.extend([("A", if on { "Retirer" } else { "Essayer" }), ("Y", if loved { "Oublier" } else { "Favori" })]);
            r.help = Some(match (v.helped, under) {
                (true, u) if u != path && !u.is_empty() => format!("{u}. Le jeu montre le résultat dès qu'on le choisit."),
                _ => path.into(),
            });
        }
        if h.alt || h.long {
            out.push(Action::Favorite(path.into()));
        } else if h.ok {
            out.push(Action::Set(self.scope, "shader.enabled".into(), Some(Value::Bool(!on))));
            if !on {
                out.push(Action::Set(self.scope, "shader.preset".into(), Some(Value::Text(path.into()))));
            }
        }
    }

    fn styles(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let now = presets::style_now(v.now).map(|s| s.1);
        for (_, name, under, list) in presets::STYLES {
            let need = list.iter().find(|x| x.0 == "shader.preset").map(|x| x.1);
            let have = need.is_none_or(|p| self.presets.all.iter().any(|a| a == p));
            let h = r.button("", name, under, "", have);
            if now == Some(*name) && let Some(b) = h.rect {
                r.ui.painter().text(pos2(b.right() - 24.0, b.center().y), Align2::CENTER_CENTER, icon::CHECK, icons(18.0), r.look.accent);
            }
            if h.ok {
                out.extend(list.iter().map(|(k, x)| Action::Set(self.scope, k.to_string(), Some(presets::style_value(x)))));
            }
        }
        r.note("Un style change d'un coup le shader, la bordure et la taille. Vous pouvez tout retoucher ensuite.");
    }

    fn shader(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        if let Some(d) = v.cfg.def("shader.enabled") {
            self.setting(r, v, d, out);
        }
        if r.button(icon::SLIDERS, "Réglages avancés", "", presets::name(v.now.text("shader.preset")), true).ok {
            return self.open(Sub::ShaderMore, 0);
        }
        if self.presets.all.is_empty() {
            r.note(&format!("Placez les shaders libretro (slang-shaders) dans {}", v.shader_dir.display()));
            if r.button(icon::RESET, "Relire le dossier", "", "", true).ok {
                self.presets.refresh();
            }
            return;
        }
        r.title("Choisir un shader");
        if let Some((i, sys)) = v.game.and_then(|g| Some((presets::family_of(g.2)?, g.1)))
            && r.button(presets::FAMILIES[i].icon, &format!("Pour {sys}"), "Les écrans d'époque de cette console", "", true).ok
        {
            return self.open(Sub::Family(i), 0);
        }
        for (g, under, ico) in presets::GROUPS {
            if r.button(ico, g, under, "", true).ok {
                return self.open(Sub::Group(g), 0);
            }
        }
        if r.button(icon::STAR, "Favoris", "", &v.favorites.len().to_string(), true).ok {
            return self.open(Sub::Favorites, 0);
        }
        if r.button(icon::LIST, "Toute la bibliothèque", "", &self.presets.all.len().to_string(), true).ok {
            self.open(Sub::Shaders(String::new()), 0);
        }
    }

    fn shader_more(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let list: Vec<_> = crate::options::OPTIONS.iter().filter(|d| d.group == "Shader" && d.key != "shader.enabled").collect();
        self.settings(r, v, &list, out);
        if let Some(sh) = v.shader.filter(|s| !s.params.is_empty())
            && r.button(icon::SLIDERS, "Paramètres du shader", "", &sh.params.iter().filter(|p| p.minimum < p.maximum).count().to_string(), true).ok
        {
            self.open(Sub::Params, 0);
        }
    }

    fn group(&mut self, r: &mut Rows, name: &str) {
        for (i, f) in presets::FAMILIES.iter().enumerate().filter(|(_, f)| f.group == name) {
            if r.button(f.icon, f.name, "", &self.presets.picks(i).count().to_string(), true).ok {
                return self.open(Sub::Family(i), 0);
            }
        }
    }

    fn family(&mut self, r: &mut Rows, v: &View, i: usize, out: &mut Vec<Action>) {
        let picks: Vec<_> = self.presets.picks(i).collect();
        for (path, name, under) in picks {
            self.preset(r, v, path, name, under, out);
        }
    }

    fn library(&mut self, r: &mut Rows, v: &View, dir: &str, out: &mut Vec<Action>) {
        if dir.is_empty() && r.button(icon::SEARCH, "Chercher…", "", "", true).ok {
            self.ask(TextFor::Search, out);
            return;
        }
        let (dirs, files) = self.presets.inside(dir);
        let files: Vec<String> = files.into_iter().map(String::from).collect();
        for (d, n) in dirs {
            if r.button(icon::FOLDER, &d.replace(['_', '-'], " "), "", &n.to_string(), true).ok {
                self.open(Sub::Shaders(format!("{dir}{d}/")), 0);
                return;
            }
        }
        for f in files {
            self.preset(r, v, &format!("{dir}{f}"), f.trim_end_matches(".slangp"), "", out);
        }
    }

    fn params(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let Some(sh) = v.shader else { return r.note("Le shader se prépare…") };
        let s = self.values(v);
        for p in &sh.params {
            // Certains shaders utilisent de faux paramètres comme titres.
            if p.minimum >= p.maximum {
                let t = p.description.trim().trim_matches(['-', '=', '[', ']', ' ', ':', '*']);
                if !t.is_empty() {
                    r.title(t);
                }
                continue;
            }
            let key = format!("{SHADER_PARAM}{}", p.id);
            let mine = v.cfg.is_set(self.scope, &key);
            let h = r.row(ROW);
            if h.focused {
                r.help = Some(format!("{} — d'origine : {}", p.description.trim(), p.initial));
                r.hints.push(("◀ ▶", "Régler"));
                if mine { r.hints.push(("X", "Rétablir")); }
            }
            if h.reset && mine {
                out.push(Action::Set(self.scope, key, None));
                continue;
            }
            let Some(b) = h.rect else { continue };
            if mine {
                r.ui.painter().circle_filled(pos2(b.left() + 10.0, b.center().y), 2.5, r.look.accent);
            }
            let x = if s.0.contains_key(&key) { s.float(&key) } else { p.initial as f64 };
            r.name(b, "", p.description.trim(), "", b.width() * 0.5, false);
            let (min, max, step) = (p.minimum as f64, p.maximum as f64, if p.step > 0.0 { p.step as f64 } else { (p.maximum - p.minimum) as f64 / 100.0 });
            let text = format!("{x:.3}");
            let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
            let new = self.slider(r, b, egui::Id::unique(("param", &p.id)), x, min, max, step, text)
                .or((h.step != 0).then(|| (x + h.step as f64 * step * self.boost as f64).clamp(min, max)));
            if let Some(f) = new {
                out.push(Action::Set(self.scope, key, Some(Value::Float(f))));
            }
        }
    }
}

/// Valeur en cours d'un réglage à choix, comme elle est écrite dans le menu.
fn shown(d: &'static SettingDef, s: &Settings) -> &'static str {
    let Kind::Choice(list) = d.kind else { return "" };
    list.iter().find(|c| c.0 == s.text(d.key)).map_or("", |c| c.1)
}

/// Réglages d'une sous-rubrique, dans l'ordre où elle les montre.
fn within(s: &Section, keep: impl Fn(&SettingDef) -> bool) -> Vec<&'static SettingDef> {
    s.groups.iter().flat_map(|g| crate::options::OPTIONS.iter().filter(move |d| d.group == *g)).filter(|d| keep(d)).collect()
}

/// « 3 modifiés », ou rien.
fn changed(list: &[&'static SettingDef], s: &Settings) -> String {
    match list.iter().filter(|d| s.0.get(d.key).is_some_and(|x| *x != d.default())).count() {
        0 => String::new(),
        1 => "1 modifié".into(),
        n => format!("{n} modifiés"),
    }
}

/// Ce qu'on demande d'écrire, et un exemple.
pub fn asked(what: TextFor) -> (&'static str, &'static str) {
    match what {
        TextFor::Game => ("Chercher un jeu", "zelda, sonic, mario…"),
        TextFor::Profile => ("Nom du profil", "Salon, voyage…"),
        TextFor::Search => ("Chercher un shader", "crt, lcd, scanline…"),
        TextFor::Code => ("Chercher un code", "lives, energy, money…"),
        TextFor::Cheat => ("Écrire un code de triche", "Vies infinies = SXIOPO"),
        TextFor::Setting => ("Chercher un réglage", "luminosité, bordure, volume…"),
    }
}

const ROOTS: [&str; 8] = ["dossier 1", "dossier 2", "dossier 3", "dossier 4", "dossier 5", "dossier 6", "dossier 7", "dossier 8"];

/// Une confirmation par emplacement.
const ERASE: [&str; 10] = ["e0", "e1", "e2", "e3", "e4", "e5", "e6", "e7", "e8", "e9"];

/// Partie centrale d'une image, aux proportions de sa place.
pub fn cover(image: egui::Vec2, place: egui::Vec2) -> Rect {
    let (a, b) = (image.x / image.y.max(1.0), place.x / place.y.max(1.0));
    let s = if a > b { vec2(b / a, 1.0) } else { vec2(1.0, a / b) };
    Rect::from_center_size(pos2(0.5, 0.5), s)
}

/// Nom d'une touche ou d'un bouton comme il est écrit sur l'appareil.
pub fn readable(t: &str) -> String {
    if t.is_empty() {
        return "—".into();
    }
    t.split('+').map(|n| {
        let n = n.trim_start_matches("key:").trim_start_matches("pad:");
        match n {
            "South" => "A", "East" => "B", "West" => "X", "North" => "Y",
            "LeftTrigger" => "L1", "RightTrigger" => "R1", "LeftTrigger2" => "L2", "RightTrigger2" => "R2",
            "LeftThumb" => "L3", "RightThumb" => "R3", "Mode" => "Accueil",
            "DPadUp" | "ArrowUp" => "Haut", "DPadDown" | "ArrowDown" => "Bas", "DPadLeft" | "ArrowLeft" => "Gauche", "DPadRight" | "ArrowRight" => "Droite",
            "Enter" => "Entrée", "Escape" => "Échap", "Backspace" => "Retour arrière", "Space" => "Espace",
            "ShiftLeft" => "Maj gauche", "ShiftRight" => "Maj droite", "ControlLeft" => "Ctrl gauche", "ControlRight" => "Ctrl droite",
            n => n.strip_prefix("Key").or(n.strip_prefix("Digit")).unwrap_or(n),
        }.to_string()
    }).collect::<Vec<_>>().join(" + ")
}

/// Message bref.
pub fn toast(p: &egui::Painter, area: Rect, look: &Look, text: &str, alpha: f32, error: bool, low: bool) {
    let g = p.layout(text.into(), bold(15.0), look.text, (area.width() - 90.0).clamp(80.0, 620.0));
    let size = g.size() + vec2(58.0, 20.0);
    // Dans les menus, les onglets sont en haut : le message se montre en bas.
    let y = if low { area.bottom() - size.y - 14.0 + 24.0 * (1.0 - alpha) } else { area.top() + 16.0 - 24.0 * (1.0 - alpha) };
    let r = Rect::from_min_size(pos2(area.center().x - size.x / 2.0, y), size);
    let mut p = p.clone();
    p.set_opacity(alpha);
    p.rect_filled(r.translate(vec2(0.0, 3.0)), 18.0, Color32::from_black_alpha(90));
    p.rect_filled(r, 18.0, look.card);
    p.text(pos2(r.left() + 24.0, r.center().y), Align2::CENTER_CENTER, if error { icon::WARNING } else { icon::INFO }, icons(20.0), if error { BAD } else { look.accent });
    p.galley(pos2(r.left() + 42.0, r.top() + 10.0), g, look.text);
}
