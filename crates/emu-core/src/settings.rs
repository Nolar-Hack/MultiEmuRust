//! Réglages déclaratifs. Un cœur décrit ses réglages, l'application en déduit
//! le menu, la validation et le fichier de configuration.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Bool(bool),
    Int { default: i64, min: i64, max: i64 },
    Float { default: f64, min: f64, max: f64 },
    /// (valeur, libellé). La première est la valeur par défaut.
    Choice(&'static [(&'static str, &'static str)]),
    /// Couleur `#rrggbb`.
    Color(&'static str),
    /// Chemin de fichier, avec les extensions acceptées.
    Path(&'static [&'static str]),
    /// Touche ou bouton, capturé dans le menu (`key:KeyX`, `pad:South`).
    Bind(&'static str),
}

impl Kind {
    /// Valeurs acceptées puis valeur d'origine, pour l'aide en ligne de commande.
    pub fn describe(&self) -> String {
        match self {
            Kind::Bool(d) => format!("true|false ({d})"),
            Kind::Int { default, min, max } => format!("{min}..{max} ({default})"),
            Kind::Float { default, min, max } => format!("{min}..{max} ({default})"),
            Kind::Choice(c) => format!("{} ({})", c.iter().map(|c| c.0).collect::<Vec<_>>().join("|"), c[0].0),
            Kind::Color(d) => format!("#rrggbb ({d})"),
            Kind::Path(["/"]) => "dossier".into(),
            Kind::Path(e) => format!("fichier {}", e.join(", ")),
            Kind::Bind(d) => format!("key:X, pad:X ou combinaison avec + ({d})"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SettingDef {
    pub key: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    /// Ne prend effet qu'au prochain chargement du jeu.
    pub restart: bool,
}

impl SettingDef {
    pub fn default(&self) -> Value {
        match self.kind {
            Kind::Bool(b) => Value::Bool(b),
            Kind::Int { default, .. } => Value::Int(default),
            Kind::Float { default, .. } => Value::Float(default),
            Kind::Choice(c) => Value::Text(c[0].0.into()),
            Kind::Color(c) | Kind::Bind(c) => Value::Text(c.into()),
            Kind::Path(_) => Value::Text(String::new()),
        }
    }

    /// Ramène une valeur dans les bornes ; `None` si elle est du mauvais type.
    pub fn sanitize(&self, v: &Value) -> Option<Value> {
        Some(match (self.kind, v) {
            (Kind::Bool(_), Value::Bool(b)) => Value::Bool(*b),
            (Kind::Int { min, max, .. }, Value::Int(i)) => Value::Int(*i.clamp(&min, &max)),
            (Kind::Float { min, max, .. }, Value::Float(f)) if f.is_finite() => {
                Value::Float(f.clamp(min, max))
            }
            (Kind::Float { min, max, .. }, Value::Int(i)) => Value::Float((*i as f64).clamp(min, max)),
            (Kind::Choice(c), Value::Text(t)) if c.iter().any(|(k, _)| k == t) => v.clone(),
            (Kind::Color(_), Value::Text(t)) if parse_color(t).is_some() => v.clone(),
            (Kind::Path(_) | Kind::Bind(_), Value::Text(_)) => v.clone(),
            _ => return None,
        })
    }
}

pub fn parse_color(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// Valeurs effectives, une fois les niveaux global/console/jeu fusionnés.
#[derive(Clone, Default, Debug)]
pub struct Settings(pub BTreeMap<String, Value>);

impl Settings {
    pub fn with_defaults(defs: &[SettingDef]) -> Self {
        Self(defs.iter().map(|d| (d.key.to_string(), d.default())).collect())
    }
    pub fn bool(&self, key: &str) -> bool {
        matches!(self.0.get(key), Some(Value::Bool(true)))
    }
    pub fn int(&self, key: &str) -> i64 {
        match self.0.get(key) {
            Some(Value::Int(i)) => *i,
            _ => 0,
        }
    }
    pub fn float(&self, key: &str) -> f64 {
        match self.0.get(key) {
            Some(Value::Float(f)) => *f,
            Some(Value::Int(i)) => *i as f64,
            _ => 0.0,
        }
    }
    pub fn text(&self, key: &str) -> &str {
        match self.0.get(key) {
            Some(Value::Text(t)) => t,
            _ => "",
        }
    }
    pub fn color(&self, key: &str) -> [u8; 3] {
        parse_color(self.text(key)).unwrap_or([0; 3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_and_rejects() {
        let d = SettingDef {
            key: "k", group: "", label: "", help: "", restart: false,
            kind: Kind::Int { default: 5, min: 0, max: 10 },
        };
        assert_eq!(d.sanitize(&Value::Int(99)), Some(Value::Int(10)));
        assert_eq!(d.sanitize(&Value::Bool(true)), None);
    }
}
