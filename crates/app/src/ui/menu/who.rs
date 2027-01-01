//! Pour qui l'on règle : tous les jeux, une console, ou un seul jeu. La colonne
//! de gauche les montre tous, avec ce que chacun a de différent.

use super::*;

/// Une ligne de la colonne.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Who {
    /// La partie en cours : reprendre, sauvegarder…
    Play,
    /// La règle générale.
    All,
    /// Une console de la bibliothèque, par son rang.
    Shelf(usize),
    /// La console du jeu en cours, ou d'un jeu qui n'est pas dans la bibliothèque.
    Console,
    Game,
    /// Choisir un jeu de cette console.
    Pick,
    /// Les couleurs des menus.
    Theme,
    /// Le temps de jeu et les jeux finis.
    Diary,
    /// Les échanges de Pokémon.
    Trade,
    /// Ce qui ne dépend d'aucun jeu.
    App,
}

pub(super) struct Door { pub who: Who, pub icon: &'static str, pub tint: Option<Color32>, pub name: String, pub under: String, pub help: String, pub inner: bool }

pub(super) const WIDE: f32 = 214.0;
/// Hauteur prise par les mêmes choix, mis en ligne sur un petit écran.
pub(super) const STRIP: f32 = 46.0;

fn apart(n: usize) -> String {
    match n { 0 => "Comme tous les jeux".into(), 1 => "1 réglage différent".into(), n => format!("{n} réglages différents") }
}

impl Menu {
    /// La console réglée, dans la bibliothèque.
    fn shelf(&self, v: &View) -> Option<usize> {
        let sys = v.game?.2;
        let mut of = v.library.shelves.iter().enumerate().filter(|s| s.1.system == sys);
        if v.cfg.one { return of.next().map(|s| s.0) }
        v.cfg.has_scope(Scope::Folder).then(|| of.find(|s| v.cfg.path(Scope::Folder) == v.cfg.folder_path(&crate::config::real(s.1.dir.clone().into()))).map(|s| s.0))?
    }

    pub(super) fn who(&self, v: &View) -> Who {
        match self.page {
            Page::Game | Page::States => Who::Play,
            Page::Look => Who::Theme,
            Page::Diary => Who::Diary,
            Page::Trade => Who::Trade,
            Page::Help | Page::Front | Page::Tools => Who::App,
            _ => match self.scope {
                Scope::Global => Who::All,
                Scope::Game => Who::Game,
                _ => self.shelf(v).filter(|_| !v.live).map_or(Who::Console, Who::Shelf),
            },
        }
    }

    /// Ce que cette console de la bibliothèque a de différent, lu dans ses fichiers.
    fn told(&mut self, v: &View, i: usize) -> (usize, Vec<std::path::PathBuf>) {
        let s = &v.library.shelves[i];
        let lone = v.library.shelves.iter().filter(|x| x.system == s.system).count() < 2;
        let path = v.cfg.folder_path(&crate::config::real(s.dir.clone().into()));
        let owned = self.owned.get_or_insert_with(|| v.cfg.owned());
        let mut keys = std::collections::BTreeSet::new();
        let mut files = vec![];
        for o in owned.iter().filter(|o| o.path == path || lone && o.scope == Scope::System && o.system == s.system) {
            keys.extend(o.keys.iter());
            files.push(o.path.clone());
        }
        (keys.len(), files)
    }

    /// Du plus général au plus précis.
    pub(super) fn doors(&mut self, v: &View) -> Vec<Door> {
        let door = |who, icon, name: &str, under: String, help: String| Door { who, icon, tint: None, name: name.into(), under, help, inner: false };
        let mut list = vec![];
        if v.live {
            list.push(door(Who::Play, icon::PAUSE, "Partie en pause", "Reprendre, sauvegarder".into(), "Reprendre la partie, la sauvegarder, ou changer de jeu.".into()));
        }
        list.push(door(Who::All, icon::GLOBE, "Tous les jeux", "Réglages communs".into(),
            "S'applique à toutes les consoles et à tous les jeux.".into()));
        let console = v.game.map_or("", |g| g.1);
        let game = |v: &View| {
            let n = v.cfg.count(Scope::Game);
            let name = v.game.map_or(String::new(), |g| super::super::start::clean(g.0));
            Door { inner: true, ..door(Who::Game, icon::PAD, if v.live { "Ce jeu seulement" } else { &name }, if n == 0 { "Comme sa console".into() } else { apart(n) },
                format!("S'applique seulement à {name}.")) }
        };
        let own = v.cfg.has_scope(Scope::Game);
        let here = self.shelf(v);
        if v.live || v.game.is_some() && here.is_none() {
            list.push(Door { tint: v.game.map(|g| crate::ui::tint(g.2)), ..door(Who::Console, icon::CHIP, console, apart(v.cfg.count(v.cfg.console())),
                format!("S'applique seulement aux jeux {console}.")) });
            if own { list.push(game(v)) }
        }
        if !v.live {
            for (i, s) in v.library.shelves.iter().enumerate() {
                let on = here == Some(i);
                let n = if on { v.cfg.count(v.cfg.console()) } else { self.told(v, i).0 };
                list.push(Door { tint: Some(crate::ui::tint(s.system)), ..door(Who::Shelf(i), icon::CHIP, &s.name, apart(n),
                    format!("S'applique seulement à vos {} jeux {}.", s.games.len(), s.name)) });
                if on && !matches!(self.who(v), Who::App | Who::Theme | Who::Diary | Who::Trade) {
                    if own { list.push(game(v)) }
                    list.push(Door { inner: true, ..door(Who::Pick, icon::SEARCH, if own { "Un autre jeu…" } else { "Un seul jeu…" }, String::new(), format!("Choisissez un jeu {} qui doit faire autrement que les autres.", s.name)) });
                }
            }
        }
        list.push(door(Who::Diary, icon::CLOCK, "Bilan de jeu", "Temps joué, jeux finis".into(), "Combien de temps vous avez joué, à quels jeux, et ceux que vous avez finis.".into()));
        if !v.live && v.library.shelves.iter().any(|s| s.games.iter().any(|g| crate::trade::maybe(s.system, &g.name))) {
            list.push(door(Who::Trade, icon::RESET, "Échanges Pokémon", "D'un jeu à l'autre".into(), "Donner un Pokémon d'une de vos parties à une autre, et faire évoluer ceux qui en ont besoin.".into()));
        }
        list.push(door(Who::Theme, icon::BRUSH, "Thème", "Couleurs et texte".into(), "Les couleurs des menus et la taille du texte.".into()));
        list.push(door(Who::App, icon::SLIDERS, "Aide et application", "Aide, accueil, outils".into(), "Des réponses simples, puis MultiEmuRust lui-même : son accueil, vos profils, la remise à zéro.".into()));
        list
    }

    /// Change ceux pour qui l'on règle, sans quitter l'onglet ni la page ouverte.
    pub(super) fn turn(&mut self, w: Who, v: &View, out: &mut Vec<Action>) {
        self.on_pick = w == Who::Pick;
        if w == self.who(v) || w == Who::Pick { return }
        let set = |p: Page| !matches!(p, Page::Game | Page::States | Page::Help | Page::Look | Page::Front | Page::Tools | Page::Diary | Page::Trade | Page::Library);
        let was = self.page;
        let page = match w {
            Who::Play => Page::Game,
            Who::Theme => Page::Look,
            Who::Diary => Page::Diary,
            Who::Trade => { out.push(Action::Teams); Page::Trade }
            Who::App => Page::Help,
            _ if set(was) => was,
            _ => self.tab,
        };
        if set(was) { self.tab = was }
        // Les réglages d'une console n'existent pas sur une autre, ni pour toutes.
        let page = if page == Page::Core && w == Who::All { Page::Image } else { page };
        if page != was || page == Page::Core || matches!(self.subs.last(), Some((Sub::Pick | Sub::Copy, _))) { self.go(page) }
        self.kept.clear();
        (self.armed, self.doomed, self.owned, self.follow) = (None, None, None, true);
        let scope = match w {
            Who::All => {
                if !v.live && v.game.is_some() { out.push(Action::Aim(None, None)) }
                Scope::Global
            }
            Who::Shelf(i) => {
                let s = &v.library.shelves[i];
                out.push(Action::Aim(Some(s.system), Some(s.dir.clone())));
                Scope::Folder
            }
            Who::Console => v.cfg.console(),
            Who::Game => Scope::Game,
            _ => return,
        };
        self.picked = Some(scope);
    }

    /// La ligne choisie dans la colonne.
    pub(super) fn door_at(&self, doors: &[Door], v: &View) -> usize {
        let w = self.who(v);
        doors.iter().position(|d| if self.on_pick { d.who == Who::Pick } else { d.who == w }).or_else(|| doors.iter().position(|d| d.who == w)).unwrap_or(0)
    }

    /// La colonne, ou la même chose en ligne. Rend la ligne touchée.
    pub(super) fn column(&self, ui: &mut Ui, r: Rect, doors: &[Door], at: usize, look: &Look, follow: bool) -> Option<Who> {
        let flat = r.width() > r.height();
        let mut tapped = None;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("pour qui"));
        child.set_clip_rect(r.expand2(vec2(4.0, if flat { 4.0 } else { 0.0 })));
        let area = if flat { egui::ScrollArea::horizontal() } else { egui::ScrollArea::vertical() };
        area.id_salt("liste pour qui").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            let mut each = |ui: &mut Ui| for (i, d) in doors.iter().enumerate() {
                let on = i == at;
                let size = if flat {
                    let w = ui.painter().say_line(d.name.clone(), bold(13.5), look.text).size().x;
                    vec2(w.min(190.0) + 54.0, 38.0)
                } else { vec2(ui.available_width(), if d.under.is_empty() { 36.0 } else { 47.0 }) };
                let (q, resp) = ui.allocate_exact_size(size, Sense::click());
                let b = if d.inner && !flat { q.with_min_x(q.left() + 16.0) } else { q };
                if on && follow { ui.scroll_to_rect(q.expand2(vec2(30.0, 40.0)), None) }
                let p = ui.painter();
                let hand = on && self.left;
                let fill = if hand { look.accent } else if on { look.raised } else if resp.hovered() { mix(look.card, look.raised, 0.5) } else { look.card };
                p.rect_filled(b, 13.0, fill);
                if on && !hand { p.rect_stroke(b, 13.0, Stroke::new(1.5, mix(look.raised, look.accent, 0.7)), StrokeKind::Inside); }
                let ink = if hand { look.over(look.accent) } else { look.text };
                let c = pos2(b.left() + 22.0, b.center().y);
                match d.tint {
                    Some(t) => {
                        let k = Rect::from_center_size(c, vec2(26.0, 26.0));
                        p.rect_filled(k, 8.0, t);
                        p.text(c, Align2::CENTER_CENTER, d.icon, icons(16.0), look.over(t));
                    }
                    None => { p.text(c, Align2::CENTER_CENTER, d.icon, icons(if d.inner { 15.0 } else { 20.0 }), if hand { ink } else { look.accent }); }
                }
                let (x, w) = (b.left() + 42.0, b.width() - 50.0);
                if flat || d.under.is_empty() {
                    label(p, pos2(x, b.center().y), Align2::LEFT_CENTER, &d.name, bold(13.5), ink, w + 6.0);
                } else {
                    crate::ui::fit(p, pos2(x, b.center().y - 8.5), Align2::LEFT_CENTER, &d.name, bold(14.5), ink, w);
                    let dim = if hand { ink.gamma_multiply(0.8) } else if d.under.contains("différent") { look.accent } else { look.dim };
                    crate::ui::fit(p, pos2(x, b.center().y + 10.0), Align2::LEFT_CENTER, &d.under, body(11.5), dim, w);
                }
                if resp.clicked() { tapped = Some(d.who) }
            };
            if flat { ui.horizontal(|ui| each(ui)); } else { each(ui) }
        });
        tapped
    }

    /// « Tous les jeux Game Boy ».
    pub(super) fn whose(&self, v: &View) -> String {
        match self.who(v) {
            Who::All => "Tous les jeux".into(),
            Who::Game => v.game.map_or("Ce jeu".into(), |g| super::super::start::clean(g.0)),
            _ => format!("Tous les jeux {}", scope_name(self.scope, v)),
        }
    }

    /// Où l'on est entre la règle générale et un seul jeu, et ce qui y est à part.
    pub(super) fn stair(&self, w: Who, v: &View) -> Option<(usize, Vec<(String, String)>)> {
        let step = match w { Who::All => 0, Who::Shelf(_) | Who::Console => 1, Who::Game | Who::Pick => 2, _ => return None };
        // La console vient de changer : ses réglages arrivent à l'image suivante.
        if w == Who::Pick || w != self.who(v) { return Some((step, vec![])) }
        let s = v.cfg.view(self.scope);
        Some((step, self.changes(v).into_iter().map(|(d, _)| (plan::title(d, v.aim), words::spell(d, &s))).collect()))
    }

    /// Choisir le jeu qui fera autrement que sa console.
    pub(super) fn pick_page(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let Some(s) = self.shelf(v).map(|i| &v.library.shelves[i]) else { return };
        r.note("Le jeu choisi aura ses propres réglages. Pour tout ce que vous ne changez pas, il suivra sa console.");
        if r.button(icon::SEARCH, "Chercher un jeu…", "", &self.pick, true).ok {
            return self.ask(TextFor::Pick, out);
        }
        let owned = self.owned.get_or_insert_with(|| v.cfg.owned());
        let many = |e: &crate::library::Entry| owned.iter().find(|o| o.scope == Scope::Game && o.system == s.system && o.name == e.name).map_or(0, |o| o.keys.len());
        let find = plan::plain(self.pick.trim());
        let all: Vec<_> = s.games.iter().filter(|e| plan::plain(&e.name).contains(&find)).map(|e| (e, many(e))).collect();
        let last = |e: &crate::library::Entry| v.recents.iter().any(|x| x.name == e.name && x.system.is_some_and(|y| y.0 == s.system));
        let parts: [(&str, Vec<_>); 3] = [
            ("Déjà réglés", all.iter().filter(|x| x.1 > 0).collect()),
            ("Joués récemment", all.iter().filter(|x| x.1 == 0 && last(x.0)).collect()),
            ("Ses autres jeux", all.iter().filter(|x| x.1 == 0 && !last(x.0)).collect()),
        ];
        if all.is_empty() { r.note("Aucun jeu ne porte ce nom.") }
        for (head, list) in parts {
            if !list.is_empty() { r.title(head) }
            for (e, n) in list.into_iter().take(400) {
                if r.button(icon::PAD, &super::super::start::clean(&e.name), "", &if *n == 0 { String::new() } else { apart(*n) }, true).ok {
                    self.pick.clear();
                    self.owned = None;
                    return out.push(Action::Play(e.source.clone(), vec![("configure", "game".into())]));
                }
            }
        }
    }

    /// Ce qui est à part ici : à revoir, à reprendre d'ailleurs, ou à oublier.
    pub(super) fn apart_page(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        let (list, w) = (self.changes(v), self.who(v));
        self.kept = list.iter().map(|(d, _)| d.key).collect();
        if list.is_empty() {
            r.note(match w {
                Who::All => "Vous n'avez encore rien changé. Les réglages que vous changerez s'afficheront ici.",
                Who::Game => "Rien de changé pour ce jeu : il a les réglages de sa console.",
                _ => "Rien de changé pour cette console : elle a les réglages communs.",
            });
        }
        self.placed(r, v, &list, out);
        let console = matches!(w, Who::Shelf(_) | Who::Console);
        if list.is_empty() && !console { return }
        r.title("");
        if console && v.library.shelves.len() > 1 && r.button(icon::COPY, "Faire comme une autre console…", "", "", true).ok {
            return self.open(Sub::Copy, 0);
        }
        let text = match w { Who::All => "Tout remettre d'origine", Who::Game => "Revenir aux réglages de sa console", _ => "Revenir aux réglages communs" };
        if !list.is_empty() && self.confirm(r, icon::RESET, text, true) {
            out.extend(list.iter().map(|(d, _)| Action::Set(self.scope, d.key.into(), None)));
            self.kept.clear();
        }
    }

    /// Prendre les réglages d'une autre console.
    pub(super) fn copy_page(&mut self, r: &mut Rows, v: &View, out: &mut Vec<Action>) {
        r.note("Copie ici les réglages de la console choisie.");
        let here = self.shelf(v);
        let mut any = false;
        for (i, s) in v.library.shelves.iter().enumerate().filter(|s| Some(s.0) != here) {
            let (n, files) = self.told(v, i);
            if n == 0 { continue }
            any = true;
            let key = std::path::PathBuf::from(&s.dir);
            let armed = self.doomed.as_ref() == Some(&key);
            let h = r.button(icon::CHIP, if armed { "Appuyer encore pour confirmer" } else { &s.name }, "", &apart(n), true);
            if armed && let Some(b) = h.rect {
                r.ui.painter().rect_stroke(b.shrink2(vec2(0.0, SPACE)), 14.0, Stroke::new(2.5, WARN), StrokeKind::Outside);
            }
            if h.ok {
                // Rien à perdre : pas besoin de demander deux fois.
                if armed || v.cfg.count(self.scope) == 0 {
                    (self.owned, self.doomed) = (None, None);
                    out.push(Action::Adopt(self.scope, files));
                    self.back();
                    return;
                }
                self.doomed = Some(key);
            }
        }
        if !any { r.note("Aucune autre console n'a de réglages à copier.") }
    }

    /// Ce que dit le niveau du dessus, pour une ligne réglée à part ; ou qui d'autre fait autrement.
    pub(super) fn status(&mut self, d: &'static SettingDef, v: &View, mine: bool) -> String {
        let up = v.cfg.above(self.scope);
        if mine {
            let Some(up) = up else { return format!("D'origine : {}", words::spell(d, &Settings([(d.key.to_string(), d.default())].into()))) };
            let scope = self.scope;
            if self.over.as_ref().is_some_and(|x| x.0 != scope) { self.over = None }
            let s = self.over.get_or_insert_with(|| (scope, Rc::new(v.cfg.view(up)))).1.clone();
            let from = if up != Scope::Global && v.cfg.is_set(up, d.key) { scope_name(up, v) } else { "Règle générale".into() };
            return format!("{from} : {}", words::spell(d, &s));
        }
        if up.is_some_and(|u| u != Scope::Global && v.cfg.is_set(u, d.key)) {
            return format!("Réglé pour {}", scope_name(v.cfg.console(), v));
        }
        if self.scope != Scope::Global || !self.scoped() { return String::new() }
        let owned = self.owned.get_or_insert_with(|| v.cfg.owned());
        let mut names: Vec<String> = vec![];
        for o in owned.iter().filter(|o| o.scope != Scope::Global && o.keys.iter().any(|k| k == d.key)) {
            let name = match o.scope {
                Scope::Folder => crate::library::short(&o.name),
                Scope::Game => super::super::start::clean(&o.name),
                _ => crate::game::systems().find(|s| s.info.id == o.system).map_or(o.system.clone(), |s| s.info.name.into()),
            };
            if !names.contains(&name) { names.push(name) }
        }
        match names.len() {
            0 => String::new(),
            1..=2 => format!("Autrement pour {}", names.join(" et ")),
            n => format!("Autrement pour {}, {} et {} de plus", names[0], names[1], n - 2),
        }
    }
}
