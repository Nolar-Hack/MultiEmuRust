//! Menu en jeu. Les pages de réglages sont construites à partir des
//! définitions : un nouveau réglage dans un cœur apparaît ici sans rien ajouter.

use crate::config::{Config, SHADER_PARAM, Scope};
use crate::video::Shader;
use egui::{Color32, RichText, Ui};
use emu_core::{Kind, SettingDef, Settings, Value, settings::parse_color};
use std::path::{Path, PathBuf};

pub enum TextFor { Profile, Search }

/// Champ de texte ordinaire, sauf sous Android où le clavier du système est nécessaire.
fn text_field(ui: &mut Ui, text: &mut String, what: TextFor, out: &mut Vec<Action>) {
    if !cfg!(target_os = "android") {
        ui.text_edit_singleline(text);
    } else if ui.add_sized([260.0, 28.0], egui::Button::new(if text.is_empty() { "Écrire…" } else { text.as_str() })).clicked() {
        out.push(Action::AskText(what, text.clone()));
    }
}

pub enum Action {
    Browse(&'static [&'static str], BrowseFor),
    Resume,
    Reset,
    Save,
    Load,
    Slot(u32),
    Set(Scope, String, Option<Value>),
    Profile(Option<String>),
    SaveProfile(String),
    Quit,
    /// Android : saisie dans une boîte du système, avec son clavier.
    AskText(TextFor, String),
}

#[derive(Clone, Copy, PartialEq)]
pub enum BrowseFor { Game, Setting(&'static str) }

#[derive(PartialEq, Clone, Copy)]
enum Page { Game, Profiles, App, Core, Shader, Controls }

pub struct Menu {
    page: Page,
    pub scope: Scope,
    pub search: String,
    presets: Vec<String>,
    presets_from: Option<PathBuf>,
    /// Réglage en attente d'une touche.
    pub capture: Option<&'static str>,
    /// Commande tout juste attribuée, qui peut encore devenir une combinaison.
    pub last_capture: Option<&'static str>,
    pub profile_name: String,
}

/// Ce que le menu affiche, sans pouvoir le modifier directement.
pub struct View<'a> {
    pub cfg: &'a Config,
    pub game: Option<(&'a str, &'a str)>,
    pub core_defs: &'static [SettingDef],
    pub slot: u32,
    pub slot_used: bool,
    pub shader: Option<&'a Shader>,
    pub shader_loading: bool,
    pub shader_dir: &'a Path,
    pub launch: &'a crate::launch::Launch,
}

fn list_presets(root: &Path, dir: &Path, depth: u32, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() && depth < 6 {
            list_presets(root, &p, depth + 1, out);
        } else if p.extension().is_some_and(|x| x == "slangp") && let Ok(r) = p.strip_prefix(root) {
            out.push(r.to_string_lossy().replace('\\', "/"));
        }
    }
}

impl Menu {
    pub fn new() -> Self {
        Self { page: Page::Game, scope: Scope::Global, search: String::new(), presets: vec![], presets_from: None, capture: None, last_capture: None, profile_name: String::new() }
    }

    pub fn show(&mut self, root: &mut Ui, v: &View) -> Vec<Action> {
        let mut out = vec![];
        let ctx = root.ctx().clone();
        let size = ctx.content_rect().size();
        egui::Window::new("MultiRust")
            .title_bar(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([(size.x * 0.9).min(760.0), (size.y * 0.88).min(620.0)])
            .show(&ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("MultiRust");
                    if let Some((name, system)) = v.game {
                        ui.label(RichText::new(format!("{name}  ·  {system}")).weak());
                    }
                });
                ui.horizontal(|ui| {
                    let mut tab = |p, name: &str| {
                        if ui.selectable_label(self.page == p, RichText::new(name).size(15.0)).clicked() {
                            self.page = p;
                            self.capture = None;
                        }
                    };
                    tab(Page::Game, "Jeu");
                    tab(Page::Profiles, "Profils");
                    tab(Page::App, "Réglages");
                    if !v.core_defs.is_empty() {
                        tab(Page::Core, "Console");
                    }
                    tab(Page::Shader, "Shaders");
                    tab(Page::Controls, "Commandes");
                });
                ui.separator();
                if !matches!(self.page, Page::Game | Page::Profiles) {
                    self.scope_bar(ui, v);
                }
                egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| match self.page {
                    Page::Game => self.game_page(ui, v, &mut out),
                    Page::Profiles => self.profiles_page(ui, v, &mut out),
                    Page::App => {
                        let defs: Vec<_> = crate::options::OPTIONS.iter()
                            .filter(|d| !matches!(d.kind, Kind::Bind(_)) && d.group != "Shader").collect();
                        self.settings(ui, v, &defs, &mut out);
                    }
                    Page::Core => self.settings(ui, v, &v.core_defs.iter().collect::<Vec<_>>(), &mut out),
                    Page::Shader => self.shader_page(ui, v, &mut out),
                    Page::Controls => {
                        ui.label("Cliquez sur une commande, puis appuyez sur la touche voulue. Échap efface. Pour une combinaison, tenez la première touche et appuyez sur la suivante.");
                        let defs: Vec<_> = crate::options::OPTIONS.iter().filter(|d| matches!(d.kind, Kind::Bind(_))).collect();
                        self.settings(ui, v, &defs, &mut out);
                    }
                });
            });
        out
    }

    fn scope_bar(&mut self, ui: &mut Ui, v: &View) {
        if !v.cfg.has_scope(self.scope) {
            self.scope = Scope::Global;
        }
        ui.horizontal(|ui| {
            ui.label("S'applique à :");
            for s in Scope::ALL {
                let name = match (s, v.game) {
                    (Scope::Global, _) => "tous les jeux".to_string(),
                    (Scope::System, Some((_, sys))) => format!("la console {sys}"),
                    (Scope::System, None) => "la console".into(),
                    (Scope::Game, _) => "ce jeu".into(),
                };
                ui.add_enabled_ui(v.cfg.has_scope(s), |ui| ui.selectable_value(&mut self.scope, s, name));
            }
        });
        ui.label(RichText::new("× retire un réglage de ce niveau, qui reprend alors la valeur du niveau au-dessus.").weak().small());
        ui.separator();
    }

    fn game_page(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let mut button = |ui: &mut Ui, on: bool, text: &str, a: Action| {
            if ui.add_enabled(on, egui::Button::new(RichText::new(text).size(16.0)).min_size([260.0, 32.0].into())).clicked() {
                out.push(a);
            }
        };
        let on = v.game.is_some();
        button(ui, true, "Ouvrir un jeu…", Action::Browse(&[], BrowseFor::Game));
        button(ui, on, "Reprendre", Action::Resume);
        button(ui, on, "Redémarrer la console", Action::Reset);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Emplacement :");
            for s in 0..10 {
                if ui.selectable_label(v.slot == s, s.to_string()).clicked() {
                    out.push(Action::Slot(s));
                }
            }
        });
        let mut button = |ui: &mut Ui, on: bool, text: &str, a: Action| {
            if ui.add_enabled(on, egui::Button::new(RichText::new(text).size(16.0)).min_size([260.0, 32.0].into())).clicked() {
                out.push(a);
            }
        };
        button(ui, on, "Sauvegarder l'état", Action::Save);
        button(ui, on && v.slot_used, "Charger l'état", Action::Load);
        ui.add_space(8.0);
        button(ui, true, "Quitter", Action::Quit);
        ui.add_space(8.0);
        if !cfg!(target_os = "android") {
            ui.label(RichText::new("Vous pouvez aussi déposer un jeu sur la fenêtre.").weak());
        }
    }

    fn profiles_page(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        ui.label("Un profil garde un ensemble complet de réglages. Un frontend comme Cocoon peut lancer un jeu avec le profil de son choix.");
        ui.add_space(8.0);
        let now = v.cfg.profile();
        if ui.selectable_label(now.is_none(), "Aucun profil").clicked() {
            out.push(Action::Profile(None));
        }
        for p in v.cfg.profiles() {
            if ui.selectable_label(now == Some(p.as_str()), &p).clicked() {
                self.profile_name = p.clone();
                out.push(Action::Profile(Some(p)));
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Nom :");
            text_field(ui, &mut self.profile_name, TextFor::Profile, out);
            let name = self.profile_name.trim();
            let text = if v.cfg.profiles().iter().any(|p| p == name) { "Remplacer par les réglages actuels" } else { "Enregistrer les réglages actuels" };
            if ui.add_enabled(!name.is_empty(), egui::Button::new(text)).clicked() {
                out.push(Action::SaveProfile(name.into()));
            }
        });
        ui.add_space(12.0);
        ui.label(RichText::new("Pour un frontend").strong());
        let command = v.launch.command();
        ui.horizontal_wrapped(|ui| {
            ui.monospace(&command);
            if ui.button("Copier").clicked() {
                ui.ctx().copy_text(command.clone());
            }
        });
    }

    fn settings(&mut self, ui: &mut Ui, v: &View, defs: &[&'static SettingDef], out: &mut Vec<Action>) {
        let values = v.cfg.view(self.scope);
        let mut group = "";
        for d in defs {
            // Android ne donne pas de vrai chemin vers un dossier choisi.
            if cfg!(target_os = "android") && matches!(d.kind, Kind::Path(["/"])) {
                continue;
            }
            if d.group != group {
                group = d.group;
                ui.add_space(10.0);
                ui.label(RichText::new(group).strong().size(15.0));
            }
            ui.horizontal(|ui| {
                self.reset_button(ui, v, d.key, out);
                let l = ui
                    .allocate_ui_with_layout([250.0, 20.0].into(), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(250.0);
                        ui.label(d.label)
                    })
                    .inner;
                let help = match (d.help, d.restart) {
                    ("", true) => "Au prochain lancement du jeu.".into(),
                    (h, true) => format!("{h} Au prochain lancement du jeu."),
                    (h, false) => h.to_string(),
                };
                if !help.is_empty() {
                    l.on_hover_text(help);
                }
                if let Some(val) = self.editor(ui, d, &values, out) {
                    out.push(Action::Set(self.scope, d.key.into(), Some(val)));
                }
            });
        }
    }

    fn reset_button(&self, ui: &mut Ui, v: &View, key: &str, out: &mut Vec<Action>) {
        let set = v.cfg.is_set(self.scope, key);
        if ui.add_enabled(set, egui::Button::new("×").frame(false)).clicked() {
            out.push(Action::Set(self.scope, key.into(), None));
        }
    }

    fn editor(&mut self, ui: &mut Ui, d: &'static SettingDef, s: &Settings, out: &mut Vec<Action>) -> Option<Value> {
        match d.kind {
            Kind::Bool(_) => {
                let mut b = s.bool(d.key);
                ui.checkbox(&mut b, "").changed().then_some(Value::Bool(b))
            }
            Kind::Int { min, max, .. } => {
                let mut i = s.int(d.key);
                ui.add(egui::Slider::new(&mut i, min..=max)).changed().then_some(Value::Int(i))
            }
            Kind::Float { min, max, .. } => {
                let mut f = s.float(d.key);
                ui.add(egui::Slider::new(&mut f, min..=max)).changed().then_some(Value::Float(f))
            }
            Kind::Choice(list) => {
                let now = s.text(d.key);
                let label = list.iter().find(|c| c.0 == now).map_or(now, |c| c.1);
                let mut pick = None;
                egui::ComboBox::from_id_salt(d.key).selected_text(label).width(260.0).show_ui(ui, |ui| {
                    for (k, l) in list {
                        if ui.selectable_label(*k == now, *l).clicked() {
                            pick = Some(Value::Text(k.to_string()));
                        }
                    }
                });
                pick
            }
            Kind::Color(_) => {
                let mut c = parse_color(s.text(d.key)).unwrap_or_default();
                ui.color_edit_button_srgb(&mut c).changed()
                    .then(|| Value::Text(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])))
            }
            Kind::Path(ext) => {
                let t = s.text(d.key);
                let name = Path::new(t).file_name().map_or("(aucun)".into(), |n| n.to_string_lossy());
                if ui.button("Choisir…").clicked() {
                    out.push(Action::Browse(ext, BrowseFor::Setting(d.key)));
                }
                ui.label(name).on_hover_text(t);
                None
            }
            Kind::Bind(_) => {
                let waiting = self.capture == Some(d.key);
                let t = s.text(d.key);
                let text = if waiting { "appuyez…" } else { &match t { "" => "—".into(), t => t.replace("key:", "").replace("pad:", "") } };
                if ui.add_sized([160.0, 20.0], egui::Button::new(text).selected(waiting)).clicked() {
                    self.capture = Some(d.key);
                }
                None
            }
        }
    }

    fn shader_page(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let s = v.cfg.view(self.scope);
        let defs: Vec<_> = crate::options::OPTIONS.iter().filter(|d| d.group == "Shader").collect();
        self.settings(ui, v, &defs, out);
        if v.shader_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Compilation du shader…");
            });
        }
        if self.presets_from.as_deref() != Some(v.shader_dir) {
            self.presets.clear();
            list_presets(v.shader_dir, v.shader_dir, 0, &mut self.presets);
            self.presets.sort();
            self.presets_from = Some(v.shader_dir.into());
        }
        ui.add_space(8.0);
        egui::CollapsingHeader::new(format!("Bibliothèque ({})", self.presets.len())).default_open(v.shader.is_none()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Chercher :");
                text_field(ui, &mut self.search, TextFor::Search, out);
                if ui.button("Actualiser").clicked() {
                    self.presets_from = None;
                }
            });
            if self.presets.is_empty() {
                ui.label(format!("Placez les shaders libretro (slang-shaders) dans {}", v.shader_dir.display()));
            }
            let find = self.search.to_lowercase();
            let list: Vec<_> = self.presets.iter().filter(|p| p.to_lowercase().contains(&find)).collect();
            egui::ScrollArea::vertical().id_salt("presets").max_height(180.0).show_rows(ui, 18.0, list.len(), |ui, r| {
                for p in &list[r] {
                    if ui.selectable_label(s.text("shader.preset") == p.as_str(), p.as_str()).clicked() {
                        out.push(Action::Set(self.scope, "shader.preset".into(), Some(Value::Text(p.to_string()))));
                    }
                }
            });
        });
        let Some(sh) = v.shader else { return };
        ui.add_space(8.0);
        ui.label(RichText::new("Paramètres du shader").strong());
        for p in &sh.params {
            // Certains shaders utilisent de faux paramètres comme titres.
            if p.minimum >= p.maximum {
                ui.label(RichText::new(&p.description).color(Color32::LIGHT_BLUE));
                continue;
            }
            let key = format!("{SHADER_PARAM}{}", p.id);
            let mut f = if s.0.contains_key(&key) { s.float(&key) as f32 } else { p.initial };
            ui.horizontal(|ui| {
                self.reset_button(ui, v, &key, out);
                let slider = egui::Slider::new(&mut f, p.minimum..=p.maximum).step_by(p.step as f64).text(p.description.trim());
                if ui.add(slider).changed() {
                    out.push(Action::Set(self.scope, key, Some(Value::Float(f as f64))));
                }
            });
        }
    }
}
