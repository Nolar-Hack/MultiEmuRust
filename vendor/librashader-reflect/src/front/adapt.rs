//! MultiRust : réécrit ce que naga refuse et que les shaders de RetroArch utilisent.
//!
//! - une structure passée de même devient autant de variables ;
//! - une matrice passée du sommet au fragment devient autant de vecteurs ;
//! - un entier passé de même doit être `flat` ;
//! - `modf` donne un type que naga perd en route : on le récrit avec `trunc` ;
//! - un petit tableau de couleurs rempli puis lu par indice devient une suite de choix : l'Adreno
//!   se bloque ou rend du noir quand une fonction en contient une vingtaine ;
//! - `isinf` et `isnan` n'existent pas en WGSL : on lit les bits.

/// Fonctions récrites : le nom, puis sa version pour chaque type.
fn rewritten(source: &str) -> String {
    let mut out = String::new();
    let sizes = [("float", "uint", "bool"), ("vec2", "uvec2", "bvec2"), ("vec3", "uvec3", "bvec3"), ("vec4", "uvec4", "bvec4")];
    if find_word(source, "modf").is_some() {
        for (f, ..) in sizes {
            out += &format!("{f} _mr_modf({f} x, out {f} i) {{ i = trunc(x); return x - i; }}\n");
        }
        out += "#define modf _mr_modf\n";
    }
    for (name, scalar, vector) in [("isinf", "==", "equal"), ("isnan", ">", "greaterThan")] {
        if find_word(source, name).is_none() {
            continue;
        }
        for (f, u, b) in sizes {
            let bits = "floatBitsToUint(x) & 0x7FFFFFFFu";
            out += &if f == "float" {
                format!("{b} _mr_{name}({f} x) {{ return ({bits}) {scalar} 0x7F800000u; }}\n")
            } else {
                format!("{b} _mr_{name}({f} x) {{ return {vector}({bits}, {u}(0x7F800000u)); }}\n")
            };
        }
        out += &format!("#define {name} _mr_{name}\n");
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Position d'un mot entier.
fn find_word(text: &str, word: &str) -> Option<usize> {
    text.match_indices(word).map(|m| m.0).find(|&i| {
        !text[..i].chars().next_back().is_some_and(is_word) && !text[i + word.len()..].chars().next().is_some_and(is_word)
    })
}

/// Colonnes et lignes de `mat3` ou `mat3x2`.
fn matrix(name: &str) -> Option<(u32, u32)> {
    let d: Vec<u32> = name.strip_prefix("mat")?.split('x').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    match d[..] {
        [n] if (2..=4).contains(&n) => Some((n, n)),
        [c, r] if (2..=4).contains(&c) && (2..=4).contains(&r) => Some((c, r)),
        _ => None,
    }
}

/// Champs d'une structure simple : (type, nom).
fn fields(source: &str, name: &str) -> Option<Vec<(String, String)>> {
    let start = source.match_indices("struct").map(|m| m.0)
        .find(|&i| find_word(source[i + 6..].trim_start(), name) == Some(0))?;
    let body = source[start..].split_once('{')?.1.split_once('}')?.0;
    let body: String = body.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join(" ");
    let mut out = vec![];
    for f in body.split(';').map(str::trim).filter(|f| !f.is_empty()) {
        let (kind, names) = f.split_once(char::is_whitespace)?;
        let plain = ["float", "int", "uint"].contains(&kind) || kind.trim_start_matches(['i', 'u']).starts_with("vec");
        for n in names.split(',').map(str::trim) {
            if !plain || !n.chars().all(is_word) {
                return None;
            }
            out.push((kind.to_string(), n.to_string()));
        }
    }
    Some(out)
}

/// Un tableau local : ce qu'il occupe dans le texte, son nom, ses lignes de noms de variables.
struct Table { from: usize, to: usize, name: String, rows: Vec<Vec<String>>, flat: bool }

/// Lit `vec3 nom[2][4] = { {a, b, c, d}, {…} };` ou `vec3 nom[3] = vec3[](a, b, c);` à cet endroit.
fn table(source: &str, from: usize) -> Option<Table> {
    let text = &source[from..];
    let kind = ["vec2", "vec3", "vec4"].into_iter().find(|k| find_word(text, k) == Some(0))?;
    let rest = text[4..].trim_start();
    let name: String = rest.chars().take_while(|c| is_word(*c)).collect();
    let (sizes, value) = rest[name.len()..].split_once('=')?;
    let sizes: Vec<usize> = sizes.trim().strip_prefix('[')?.strip_suffix(']')?.split("][").map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
    let (value, _) = value.split_once(';')?;
    let to = from + (value.as_ptr() as usize - text.as_ptr() as usize) + value.len() + 1;
    let value: String = value.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join(" ");
    let value = value.trim();
    let list = |t: &str| t.split(',').map(|e| e.trim().to_string()).collect::<Vec<_>>();
    let inner = match value.strip_prefix(kind) {
        Some(v) => v.trim_start().strip_prefix("[]")?.trim_start().strip_prefix('(')?.strip_suffix(')')?,
        None => value.strip_prefix('{')?.strip_suffix('}')?,
    };
    let rows: Vec<Vec<String>> = match sizes[..] {
        [_] => vec![list(inner)],
        [_, _] => inner.split('}').filter_map(|r| r.split_once('{')).map(|r| list(r.1)).collect(),
        _ => return None,
    };
    let (h, w) = (if sizes.len() == 2 { sizes[0] } else { 1 }, *sizes.last()?);
    let plain = |e: &String| e.chars().next().is_some_and(|c| c.is_alphabetic()) && e.chars().all(is_word);
    (rows.len() == h && h * w <= 128 && rows.iter().all(|r| r.len() == w && r.iter().all(plain)))
        .then_some(Table { from, to, name, rows, flat: sizes.len() == 1 })
}

/// `i <= 0 ? a : i == 1 ? b : c`
fn pick(index: &str, list: &[String]) -> String {
    let last = list.len() - 1;
    let mut out = String::from("(");
    for (n, e) in list.iter().enumerate() {
        out += &match n {
            _ if n == last => e.clone(),
            0 => format!("{index} <= 0 ? {e} : "),
            _ => format!("{index} == {n} ? {e} : "),
        };
    }
    out + ")"
}

/// Remplace la première lecture du tableau. `None` si elle ne suit pas la forme attendue.
fn read_table(scope: &str, t: &Table) -> Option<Option<String>> {
    let Some(at) = find_word(scope, &t.name) else { return Some(None) };
    let mut rest = scope[at + t.name.len()..].trim_start();
    let mut index = || {
        let (i, after) = rest.strip_prefix('[')?.split_once(']')?;
        rest = after;
        i.trim().chars().all(is_word).then(|| i.trim().to_string())
    };
    let row = if t.flat { "0".into() } else { index()? };
    let col = index()?;
    let rows: Vec<String> = t.rows.iter().map(|r| pick(&col, r)).collect();
    Some(Some(format!("{}{}{rest}", &scope[..at], pick(&row, &rows))))
}

fn without_tables(source: &str) -> String {
    let mut out = source.to_string();
    let mut from = 0;
    while let Some(at) = out[from..].match_indices("vec").map(|m| from + m.0).find(|i| table(&out, *i).is_some()) {
        from = at + 3;
        let Some(t) = table(&out, at) else { continue };
        // La portée : jusqu'à l'accolade qui ferme le bloc. Hors d'une fonction, on ne touche à rien.
        let mut depth = 0;
        let Some(end) = out[t.to..].char_indices().find(|(_, c)| {
            depth += match c { '{' => 1, '}' => -1, _ => 0 };
            depth < 0
        }) else { continue };
        let end = t.to + end.0;
        let mut scope = out[t.to..end].to_string();
        let done = loop {
            match read_table(&scope, &t) {
                Some(Some(s)) => scope = s,
                Some(None) => break true,
                None => break false,
            }
        };
        if done {
            // Les lignes gardent leur nombre, pour les messages d'erreur.
            let lines = "\n".repeat(out[t.from..t.to].matches('\n').count());
            let before = &out[..t.from];
            let before = before.trim_end().strip_suffix("const").unwrap_or(before);
            from = before.len();
            out = format!("{before}{lines}{scope}{}", &out[end..]);
        }
    }
    out
}

fn whole(kind: &str) -> bool {
    kind.starts_with('i') || kind.starts_with('u')
}

pub fn adapt(source: &str, vertex: bool) -> String {
    let source = &without_tables(source);
    let way = if vertex { "out" } else { "in" };
    let (mut out, mut copies) = (String::new(), String::new());
    let extra = rewritten(source);
    let mut header = extra.is_empty();
    for line in source.lines() {
        let code = line.split("//").next().unwrap_or("").trim();
        // `layout(location = N) [qualificatifs] out TYPE nom;`
        let parsed = (|| {
            let (layout, rest) = code.strip_prefix("layout")?.trim_start().strip_prefix('(')?.split_once(')')?;
            let at: u32 = layout.split_once('=').filter(|l| l.0.trim() == "location")?.1.trim().parse().ok()?;
            let words: Vec<&str> = rest.trim().strip_suffix(';')?.split_whitespace().collect();
            let w = words.iter().position(|w| *w == way)?;
            let (kind, name) = (*words.get(w + 1)?, *words.get(w + 2)?);
            (words.len() == w + 3 && name.chars().all(is_word)).then_some((at, kind, name, words[..w].join(" ")))
        })();
        match parsed {
            Some((at, kind, name, quals)) if matrix(kind).is_some() => {
                let (c, r) = matrix(kind).unwrap_or((4, 4));
                out += &format!("{kind} {name};");
                for i in 0..c {
                    out += &format!(" layout(location = {}) {quals} {way} vec{r} {name}_mr{i};", at + i);
                    copies += &if vertex { format!(" {name}_mr{i} = {name}[{i}];") } else { format!(" {name}[{i}] = {name}_mr{i};") };
                }
                out.push('\n');
            }
            Some((at, kind, name, quals)) if fields(source, kind).is_some() => {
                out += &format!("{kind} {name};");
                for (i, (k, f)) in fields(source, kind).unwrap_or_default().iter().enumerate() {
                    let flat = if whole(k) { "flat " } else { "" };
                    out += &format!(" layout(location = {}) {quals} {flat}{way} {k} {name}_mr{i};", at + i as u32);
                    copies += &if vertex { format!(" {name}_mr{i} = {name}.{f};") } else { format!(" {name}.{f} = {name}_mr{i};") };
                }
                out.push('\n');
            }
            Some((at, kind @ ("int" | "uint" | "ivec2" | "ivec3" | "ivec4" | "uvec2" | "uvec3" | "uvec4"), name, _)) => {
                out += &format!("layout(location = {at}) flat {way} {kind} {name};\n");
            }
            _ => {
                out += line;
                out.push('\n');
            }
        }
        if !header && line.trim_start().starts_with("#version") {
            out += &extra;
            header = true;
        }
    }
    let start = out.match_indices("main").map(|m| m.0)
        .find(|&i| out[..i].trim_end().ends_with("void") && out[i + 4..].trim_start().starts_with('('));
    if let (false, Some(i)) = (copies.is_empty(), start) {
        out.replace_range(i..i + 4, "_mr_main");
        let body = if vertex { format!("_mr_main();{copies}") } else { format!("{copies} _mr_main();") };
        out += &format!("\nvoid main() {{ {body} }}\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::adapt;

    #[test]
    fn matrices_become_vectors() {
        let v = adapt("#version 450\nlayout(location = 0) out vec2 uv;\nlayout(location = 1) out mat3x2 m; // note\nvoid main() { m = mat3x2(1.0); }\n", true);
        assert!(v.contains("mat3x2 m; layout(location = 1)  out vec2 m_mr0; layout(location = 2)  out vec2 m_mr1;"), "{v}");
        assert!(v.contains("void _mr_main()") && v.ends_with("void main() { _mr_main(); m_mr0 = m[0]; m_mr1 = m[1]; m_mr2 = m[2]; }\n"), "{v}");
        let v = adapt("struct T { float a, b; int n; };\nlayout(location = 2) in T t;\nvoid main() {}\n", false);
        assert!(v.contains("T t; layout(location = 2)  in float t_mr0; layout(location = 3)  in float t_mr1; layout(location = 4)  flat in int t_mr2;"), "{v}");
        assert!(v.contains("t.b = t_mr1;"), "{v}");
        let same = "#version 450\nlayout(location = 0) in vec2 uv;\nvoid main() {}\n";
        assert_eq!(adapt(same, false), same);
        let v = adapt("vec3 f() {\n if (x) {\n  vec3 m[2][2] = {\n   {a, b}, // une\n   {c, d}\n  };\n  r = m[w][z];\n }\n const vec3 n[3] = vec3[](a, b, c);\n return n[z];\n}\n", false);
        assert!(v.contains("r = (w <= 0 ? (z <= 0 ? a : b) : (z <= 0 ? c : d));"), "{v}");
        assert!(v.contains("return ((z <= 0 ? a : z == 1 ? b : c));") && !v.contains("vec3 m") && !v.contains("const"), "{v}");
        // Lu tout entier ou écrit ailleurs : on le laisse.
        let kept = "void f() {\n vec2 m[2] = vec2[](a, b);\n g(m);\n}\n";
        assert_eq!(adapt(kept, false), kept);
        assert!(adapt("#version 450\nvoid main() { modf(x, y); }\n", false).contains("#define modf"));
    }
}
