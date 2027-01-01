//! Langue de l'affichage. Tout est écrit en français dans le code ; l'anglais, choisi au
//! départ, vient d'un dictionnaire au moment de peindre. Le reste du programme n'en sait rien :
//! ni les réglages, ni ce que le compagnon lit dans les jeux.

use std::{borrow::Cow, cell::RefCell, collections::HashMap, rc::Rc, sync::{Arc, LazyLock, atomic::{AtomicBool, Ordering::Relaxed}}};

static WORDS: &str = include_str!("../assets/en.txt");
static ENGLISH: AtomicBool = AtomicBool::new(true);

pub fn choose(lang: &str) {
    ENGLISH.store(lang != "fr", Relaxed);
}
pub fn english() -> bool {
    ENGLISH.load(Relaxed)
}

/// Une phrase à trous : ses morceaux français, puis la phrase anglaise.
type Holes = (Vec<&'static str>, &'static str);
static BOOK: LazyLock<(HashMap<&str, &str>, Vec<Holes>)> = LazyLock::new(|| {
    let lines = || WORDS.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('|'));
    let mut exact: HashMap<&str, &str> = lines().filter(|l| !l.0.contains("{}")).collect();
    // Un réglage perd parfois son unité à l'écran : « Luminosité (%) » devient « Luminosité ».
    for (f, e) in lines().filter(|l| l.0.ends_with(')')) {
        if let (Some((f, _)), Some((e, _))) = (f.rsplit_once(" ("), e.rsplit_once(" (")) { exact.entry(f).or_insert(e); }
    }
    let mut holes: Vec<Holes> = lines().filter(|l| l.0.contains("{}")).map(|(f, e)| (f.split("{}").collect(), e)).collect();
    // La phrase la plus précise d'abord.
    holes.sort_by_key(|h| std::cmp::Reverse(h.0.iter().map(|p| p.len()).sum::<usize>()));
    (exact, holes)
});

/// Pour les essais : fichier où noter ce qui reste sans anglais.
static MISSING: LazyLock<Option<std::path::PathBuf>> = LazyLock::new(|| std::env::var_os("SANS_ANGLAIS").map(Into::into));

thread_local!(static SEEN: RefCell<HashMap<String, Rc<str>>> = RefCell::default());

/// Devant un texte lu dans le jeu : « Excalibur » n'y est pas notre nom français de la Master Sword.
const QUOTE: char = '\u{2060}';
pub fn quote(text: &str) -> String { format!("{QUOTE}{text}") }

/// Un nom écrit en japonais, en lettres latines : « ナイフ » devient « Naifu ». Nos polices n'ont pas ces signes, et peu de joueurs les lisent.
fn latin(text: &str) -> String {
    const ROWS: [(&str, &str); 15] = [
        ("アイウエオ", ""), ("カキクケコ", "k"), ("サシスセソ", "s"), ("タチツテト", "t"), ("ナニヌネノ", "n"), ("ハヒフヘホ", "h"), ("マミムメモ", "m"), ("ラリルレロ", "r"),
        ("ガギグゲゴ", "g"), ("ザジズゼゾ", "z"), ("ダヂヅデド", "d"), ("バビブベボ", "b"), ("パピプペポ", "p"), ("ヤ ユ ヨ", "y"), ("ワヰ ヱヲ", "w"),
    ];
    let mut out = String::new();
    let (mut twice, mut start, mut ours) = (false, true, false);
    for c in text.chars() {
        // Les deux écritures japonaises se suivent à distance fixe.
        let k = if ('ぁ'..='ゖ').contains(&c) { char::from_u32(c as u32 + 0x60).unwrap_or(c) } else { c };
        let last = out.chars().last();
        let small = "ァィゥェォャュョ".chars().position(|s| s == k);
        let sound = match k {
            'ッ' => { twice = true; continue }
            'ー' => {
                if let Some(v) = last.and_then(|l| "aiueoAIUEO".chars().position(|v| v == l)) { out.pop(); out.extend("āīūēōĀĪŪĒŌ".chars().nth(v)) }
                continue
            }
            'シ' => "shi".into(), 'チ' => "chi".into(), 'ツ' => "tsu".into(), 'フ' => "fu".into(), 'ジ' | 'ヂ' => "ji".into(), 'ヅ' => "zu".into(), 'ン' => "n".into(), 'ヴ' => "vu".into(),
            _ if small.is_some() => {
                let (n, glide) = small.map_or((0, false), |n| (n, n > 4));
                // « キャ » se dit « kya », « ファ » se dit « fa ».
                if last.is_some_and(|l| "iueo".contains(l)) { out.pop(); }
                let soft = ["sh", "ch", "Sh", "Ch", "j", "J"].iter().any(|s| out.ends_with(s));
                format!("{}{}", if glide && !soft { "y" } else { "" }, if glide { ["a", "u", "o"][n - 5] } else { ["a", "i", "u", "e", "o"][n] })
            }
            _ => match ROWS.iter().find_map(|(row, first)| Some(format!("{first}{}", ["a", "i", "u", "e", "o"][row.chars().position(|r| r == k && r != ' ')?]))) {
                Some(s) => s,
                None => {
                    let plain = match c { '　' => ' ', '・' => ' ', '、' => ',', '。' => '.', '「' | '」' => '"', '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c), _ => c };
                    out.push(plain);
                    (start, ours) = (!plain.is_alphanumeric(), plain.is_alphanumeric());
                    continue
                }
            },
        };
        if std::mem::take(&mut twice) { out.extend(sound.chars().next().map(|f| if f == 'c' { 't' } else { f })) }
        // « Sナイト » : une lettre de chez nous, puis un mot japonais.
        if std::mem::take(&mut ours) { out.push(' '); start = true }
        let mut letters = sound.chars();
        if start { out.extend(letters.next().map(|f| f.to_ascii_uppercase())) }
        start = false;
        out.extend(letters);
    }
    out
}

/// Le texte dans la langue choisie. Un texte inconnu, comme un nom de jeu, reste tel quel.
pub fn tr(text: &str) -> Cow<'_, str> {
    if text.chars().any(|c| ('ぁ'..='ヿ').contains(&c)) { return tr(&latin(text)).into_owned().into() }
    if let Some(t) = text.strip_prefix(QUOTE) { return t.into() }
    if !english() || !text.chars().any(char::is_alphabetic) { return text.into() }
    if let Some(t) = SEEN.with_borrow(|s| s.get(text).cloned()) { return t.to_string().into() }
    let out = find(text, 0).unwrap_or_else(|| text.into());
    if let Some(f) = &*MISSING && out == text && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
        let _ = std::io::Write::write_all(&mut f, format!("{text}\n").as_bytes());
    }
    SEEN.with_borrow_mut(|s| {
        // Les compteurs passent aussi par ici : la mémoire ne doit pas grossir sans fin.
        if s.len() > 4000 { s.clear() }
        s.insert(text.into(), out.as_str().into());
    });
    out.into()
}

fn find(text: &str, deep: u8) -> Option<String> {
    let (exact, holes) = &*BOOK;
    if let Some(e) = exact.get(text) { return Some((*e).into()) }
    if deep > 5 { return None }
    // Une ligne faite de plusieurs textes se traduit morceau par morceau, sauf si la phrase entière est connue.
    let cut = ["\n", "  ·  ", " · ", " › "].into_iter().find(|c| text.contains(c));
    for (pieces, english) in holes.iter().filter(|h| cut.is_none_or(|c| h.0.iter().any(|p| p.contains(c)))) {
        if let Some(caught) = fits(text, pieces) {
            let mut said = Vec::with_capacity(caught.len());
            for (i, c) in caught.iter().enumerate() {
                // « jeu{x} », « image{s} » : un pluriel, collé à son mot.
                let plural = matches!(*c, "s" | "x") && pieces[i].ends_with(char::is_alphabetic);
                said.push(if plural { "s".into() } else { find(c, deep + 1).unwrap_or_else(|| (*c).into()) });
            }
            return Some(fill(english, &said));
        }
    }
    if let Some(c) = cut { return parts(text, c, deep) }
    [", ", ". "].iter().filter(|c| text.contains(**c)).find_map(|c| parts(text, c, deep))
}

/// Des textes mis bout à bout, chacun traduit à part.
fn parts(text: &str, cut: &str, deep: u8) -> Option<String> {
    let mut any = false;
    let all: Vec<String> = text.split(cut).map(|p| {
        // Une phrase coupée a perdu son point.
        let t = find(p, deep + 1).or_else(|| (cut == ". ").then(|| find(&format!("{p}."), deep + 1)).flatten().map(|t| t.trim_end_matches('.').into()));
        any |= t.is_some();
        t.unwrap_or_else(|| p.into())
    }).collect();
    any.then(|| all.join(cut))
}

/// Ce qui remplit les trous, si le texte suit la phrase.
fn fits<'a>(text: &'a str, pieces: &[&str]) -> Option<Vec<&'a str>> {
    let mut rest = text.strip_prefix(pieces[0])?;
    let mut caught = vec![];
    for (i, p) in pieces.iter().enumerate().skip(1) {
        let last = i == pieces.len() - 1;
        let at = if p.is_empty() { if last { rest.len() } else { 0 } } else if last { rest.strip_suffix(p)?.len() } else { rest.find(p)? };
        caught.push(&rest[..at]);
        rest = &rest[at + p.len()..];
    }
    Some(caught)
}

fn fill(english: &str, said: &[String]) -> String {
    let (mut out, mut rest, mut next) = (String::new(), english, 0);
    while let Some((a, b)) = rest.split_once('{') {
        out.push_str(a);
        let Some((n, b)) = b.split_once('}') else { break };
        let i = n.parse().unwrap_or_else(|_| { next += 1; next - 1 });
        out.push_str(said.get(i).map_or("", |s| s.as_str()));
        rest = b;
    }
    out + rest
}

/// Peindre dans la langue choisie. Les noms de jeux et les icônes gardent les fonctions d'egui.
pub trait Speak {
    fn say(&self, text: impl AsRef<str>, font: egui::FontId, color: egui::Color32, width: f32) -> Arc<egui::Galley>;
    fn say_line(&self, text: impl AsRef<str>, font: egui::FontId, color: egui::Color32) -> Arc<egui::Galley>;
    fn write(&self, at: egui::Pos2, align: egui::Align2, text: impl AsRef<str>, font: egui::FontId, color: egui::Color32) -> egui::Rect;
}
impl Speak for egui::Painter {
    fn say(&self, text: impl AsRef<str>, font: egui::FontId, color: egui::Color32, width: f32) -> Arc<egui::Galley> {
        self.layout(tr(text.as_ref()).into_owned(), font, color, width)
    }
    fn say_line(&self, text: impl AsRef<str>, font: egui::FontId, color: egui::Color32) -> Arc<egui::Galley> {
        self.layout_no_wrap(tr(text.as_ref()).into_owned(), font, color)
    }
    fn write(&self, at: egui::Pos2, align: egui::Align2, text: impl AsRef<str>, font: egui::FontId, color: egui::Color32) -> egui::Rect {
        self.text(at, align, tr(text.as_ref()), font, color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en(t: &str) -> String { find(t, 0).unwrap_or_else(|| t.into()) }

    #[test]
    fn sentences_come_out_in_english() {
        for (f, e) in [
            ("Mes jeux", "My games"), ("3 jeux", "3 games"), ("1 jeu", "1 game"), ("12 images", "12 frames"),
            ("Disque 1 sur 3", "Disc 1 of 3"), ("hier  ·  3 h de jeu", "yesterday  ·  3 h played"),
            ("4 capturés", "4 caught"), ("Combat  ·  Force 40  ·  100 %", "Fighting  ·  Power 40  ·  100 %"), ("Vol  ·  Force 40  ·  100 %", "Flying  ·  Power 40  ·  100 %"), ("ensuite : Épée d'or", "next: Golden Sword"),
            ("Autrement pour Zelda et Mario", "Different for Zelda and Mario"),
            ("Joué il y a 5 min", "Played 5 min ago"), ("Super Metroid", "Super Metroid"), ("Astérix et Obélix", "Astérix et Obélix"),
        ] { assert_eq!(en(f), e, "{f}") }
        // Le même mot, chez nous puis dans le texte d'un jeu.
        assert_eq!((&*en("Excalibur"), &*tr(&quote("Excalibur"))), ("Master Sword", "Excalibur"));
    }

    #[test]
    fn japanese_names_become_readable() {
        for (j, l) in [
            ("ナイフ", "Naifu"), ("ポーション", "Pōshon"), ("かわのたて", "Kawanotate"), ("エクスカリバー", "Ekusukaribā"), ("ブラッドソード", "Buraddosōdo"), ("フェニックスのお", "Fenikkusunoo"),
            ("ティルヴィング", "Tiruvingu"), ("ミスリル x3", "Misuriru x3"), ("しゅりけん", "Shuriken"), ("キャップ", "Kyappu"), ("マッチ", "Matchi"), ("Sナイト", "S Naito"), ("マサムネ  ·  アルス", "Masamune  ·  Arusu"),
        ] { assert_eq!(tr(j), l, "{j}") }
    }

    /// Autant de trous des deux côtés, et rien d'écrit deux fois.
    #[test]
    fn dictionary_is_sound() {
        let mut seen = std::collections::HashSet::new();
        for l in WORDS.lines().filter(|l| !l.starts_with('#')) {
            let (f, e) = l.split_once('|').unwrap_or_else(|| panic!("{l}"));
            assert!(!e.contains('|') && !e.is_empty(), "{l}");
            if !e.contains("{0}") { assert_eq!(f.matches("{}").count(), e.matches("{}").count(), "{l}") }
            assert!(seen.insert(f), "en double : {f}");
        }
    }

    /// Tout réglage a son nom, son aide et ses choix en anglais.
    #[test]
    fn every_setting_speaks_english() {
        let french = |t: &str| t.chars().any(|c| "éèêàùçôîûœ«".contains(c)) || t.split(|c: char| !c.is_alphabetic()).any(|w| ["le", "la", "les", "du", "des", "un", "une", "pour", "sur", "avec", "jeu"].contains(&w.to_lowercase().as_str()));
        let mut bad = std::collections::BTreeSet::new();
        for d in crate::options::OPTIONS.iter().chain(crate::game::systems().flat_map(|s| s.info.settings)) {
            let mut all = vec![d.group.to_string(), d.label.into(), d.help.into()];
            if let emu_core::Kind::Choice(l) = d.kind { all.extend(l.iter().map(|c| c.1.to_string())) }
            bad.extend(all.into_iter().map(|t| en(&t)).filter(|t| french(t) && t != "Français (French)" && !t.contains("Pok")));
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
