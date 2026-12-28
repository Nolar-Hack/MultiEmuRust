//! MultiRust : réécrit ce que naga refuse et que les shaders de RetroArch utilisent.
//!
//! - une matrice passée du sommet au fragment devient autant de vecteurs ;
//! - un entier passé de même doit être `flat` ;
//! - `modf` donne un type que naga perd en route : on le récrit avec `trunc`.

const MODF: &str = "
float _mr_modf(float x, out float i) { i = trunc(x); return x - i; }
vec2 _mr_modf(vec2 x, out vec2 i) { i = trunc(x); return x - i; }
vec3 _mr_modf(vec3 x, out vec3 i) { i = trunc(x); return x - i; }
vec4 _mr_modf(vec4 x, out vec4 i) { i = trunc(x); return x - i; }
#define modf _mr_modf
";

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

pub fn adapt(source: &str, vertex: bool) -> String {
    let way = if vertex { "out" } else { "in" };
    let (mut out, mut copies) = (String::new(), String::new());
    let mut header = find_word(source, "modf").is_none();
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
            Some((at, kind @ ("int" | "uint" | "ivec2" | "ivec3" | "ivec4" | "uvec2" | "uvec3" | "uvec4"), name, _)) => {
                out += &format!("layout(location = {at}) flat {way} {kind} {name};\n");
            }
            _ => {
                out += line;
                out.push('\n');
            }
        }
        if !header && line.trim_start().starts_with("#version") {
            out += MODF;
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
        let same = "#version 450\nlayout(location = 0) in vec2 uv;\nvoid main() {}\n";
        assert_eq!(adapt(same, false), same);
        assert!(adapt("#version 450\nvoid main() { modf(x, y); }\n", false).contains("#define modf"));
    }
}
