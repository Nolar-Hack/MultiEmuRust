enable dual_source_blending;

struct Style {
    at: vec4i,      // place dans la planche : x, y, feuille, sorte (0 rien, 1 planche, 2 écran)
    size: vec4i,    // largeur, hauteur, format de l'écran relu, réglages
    start: vec4i,   // départ dans l'écran relu, puis sa taille, en points d'origine
    env: vec4f, fog: vec4f, fix_a: vec4f, fix_b: vec4f,
    atest: vec4u, ctest: vec4u, // question, valeur, masque, posée ou non
    how: vec4u,     // calcul de couleur, facteurs de mélange, transparence écrite
}
// Version sur mesure : ces réglages sont alors connus d'avance, et le reste du programme disparaît.
override FIT: bool = false;
override BITS: i32 = 0;
override KIND: i32 = 0;
override FUNC: u32 = 0u;
override SRC: u32 = 0u;
override DST: u32 = 0u;
override TEST: u32 = 0u; // question sur la transparence (0 à 7, ou 8 : aucune), puis pareil pour la couleur
fn bits(i: u32) -> i32 { if FIT { return BITS; } return styles[i].size.w; }
fn sort(i: u32) -> i32 { if FIT { return KIND; } return styles[i].at.w; }
fn func(i: u32) -> u32 { if FIT { return FUNC; } return styles[i].how.x; }
fn atest(i: u32) -> u32 { if FIT { return TEST & 15u; } return select(8u, styles[i].atest.x, styles[i].atest.w != 0u); }
fn ctest(i: u32) -> u32 { if FIT { return TEST >> 4u; } return select(8u, styles[i].ctest.x, styles[i].ctest.w != 0u); }
fn src(i: u32) -> u32 { if FIT { return SRC; } return styles[i].how.y; }
fn dst(i: u32) -> u32 { if FIT { return DST; } return styles[i].how.z; }

@group(0) @binding(0) var<uniform> frame: vec4u;
@group(0) @binding(1) var<storage, read> styles: array<Style>;
@group(0) @binding(2) var<storage, read> extra: array<u32>;
@group(0) @binding(3) var atlas: texture_2d_array<f32>;
@group(0) @binding(4) var screen: texture_2d<f32>;

struct Point { @location(0) at: vec4f, @location(1) uv: vec3f, @location(2) c: vec4f, @location(3) spec: vec4f, @location(4) info: vec2u }
struct Dot {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec3f, @location(1) c: vec4f, @location(2) spec: vec4f,
    @location(3) @interpolate(flat) info: vec2u,
}
@vertex fn vs(p: Point) -> Dot { return Dot(p.at, p.uv, p.c, p.spec, p.info); }

const WRAP_X = 1; const WRAP_Y = 2; const LINEAR = 4; const ALPHA = 8; const DOUBLE = 16; const FOG = 32; const BLEND = 64; const CLEAR = 128;

fn passes(t: u32, a: u32, b: u32) -> bool {
    switch t { case 0u { return false; } case 1u { return true; } case 2u { return a == b; } case 3u { return a != b; } case 4u { return a < b; } case 5u { return a <= b; } case 6u { return a > b; } default { return a >= b; } }
}
/// `k` : cases par point d'origine ; `sub` : décalage dans le point, quand il n'y en a qu'une.
fn texel(i: u32, p: vec2i, k: i32, sub: vec2i) -> vec4f {
    let how = bits(i);
    let n = styles[i].size.xy * k;
    let q = select(clamp(p, vec2i(0), n - 1), ((p % n) + n) % n, vec2<bool>((how & WRAP_X) != 0, (how & WRAP_Y) != 0));
    if sort(i) == 1 { return textureLoad(atlas, styles[i].at.xy + q, styles[i].at.z, 0) * 255.0; }
    let s = i32(frame.x);
    let f = styles[i].start;
    var c = textureLoad(screen, min(f.xy * s + q * (s / k) + sub, f.zw * s - 1), 0) * 255.0;
    switch styles[i].size.z { case 0 { c.a = 255.0; } case 1 { c.a = select(0.0, 255.0, c.a >= 127.5); } case 2 { c.a = floor((c.a + 0.5) / 16.0) * 17.0; } default {} }
    return c;
}

struct Ink { c: vec4f, keep: vec3f }
fn ink(d: Dot) -> Ink {
    let i = d.info.x;
    var uv = d.uv.xy / d.uv.z;
    let far = dpdx(uv);
    let low = dpdy(uv);
    let how = bits(i);
    var c = d.c * 255.0;
    let kind = sort(i);
    if kind != 0 {
        let s = i32(frame.x);
        var k = 1;
        var sub = vec2i(0);
        // Un dessin posé point pour point est lu au milieu du point d'origine : plus fin, il baverait.
        if (d.info.y & 1u) != 0u {
            let cell = vec2i(d.pos.xy) % vec2i(s);
            let to = vec2f(f32(s) * 0.5) - (vec2f(cell) + 0.5);
            uv += far * to.x + low * to.y;
            if kind == 2 { sub = cell; }
        } else if kind == 2 { k = s; uv *= f32(s); }
        var t: vec4f;
        if (how & LINEAR) == 0 { t = texel(i, vec2i(floor(uv + 0.002)), k, sub); } else {
            let v = uv - 0.5;
            let p = floor(v);
            let f = floor((v - p) * 256.0) / 256.0;
            let q = vec2i(p);
            t = floor(mix(mix(texel(i, q, k, sub), texel(i, q + vec2i(1, 0), k, sub), f.x), mix(texel(i, q + vec2i(0, 1), k, sub), texel(i, q + vec2i(1, 1), k, sub), f.x), f.y) + 0.01);
        }
        let has = (how & ALPHA) != 0;
        let a = select(1.0, t.a / 255.0, has);
        switch func(i) {
            case 0u { c = vec4f(c.rgb * t.rgb / 255.0, c.a * a); }
            case 1u { c = vec4f(mix(c.rgb, t.rgb, a), c.a); }
            case 2u { c = vec4f(c.rgb * (1.0 - t.rgb / 255.0) + styles[i].env.rgb * t.rgb / 255.0, c.a * a); }
            case 3u { c = vec4f(t.rgb, select(c.a, t.a, has)); }
            default { c = vec4f(c.rgb + t.rgb, c.a * a); }
        }
    }
    if (how & DOUBLE) != 0 { c = vec4f(c.rgb * 2.0, c.a); }
    c = vec4f(c.rgb + d.spec.rgb * 255.0, c.a);
    if (how & FOG) != 0 { c = vec4f(mix(styles[i].fog.rgb, min(c.rgb, vec3f(255.0)), d.spec.a), c.a); }
    c = clamp(c + 0.25, vec4f(0.0), vec4f(255.0));
    let whole = vec4u(c);
    let ta = atest(i);
    if ta < 8u { let at = styles[i].atest; if !passes(ta, whole.a & at.z, at.y & at.z) { discard; } }
    let tc = ctest(i);
    if tc < 8u { let ct = styles[i].ctest; if !passes(tc, (whole.r | whole.g << 8u | whole.b << 16u) & ct.z, ct.y & ct.z) { discard; } }
    var o = Ink(vec4f(floor(c.rgb) / 255.0, f32(styles[i].how.w) / 255.0), vec3f(0.0));
    if (how & CLEAR) != 0 { o.c.a = f32(whole.a) / 255.0; }
    if (how & BLEND) != 0 {
        let a = c.a / 255.0;
        o.c = vec4f(c.rgb / 255.0 * factor(src(i), a, vec3f(1.0), i, false), o.c.a);
        o.keep = factor(dst(i), a, c.rgb / 255.0, i, true);
    }
    return o;
}
/// Les facteurs qui regardent l'image déjà là sont appliqués par la puce elle-même.
fn factor(k: u32, a: f32, other: vec3f, i: u32, second: bool) -> vec3f {
    switch k {
        case 0u { return other; } case 1u { return select(1.0 - other, vec3f(1.0), all(other == vec3f(1.0))); }
        case 2u { return vec3f(a); } case 3u { return vec3f(1.0 - a); }
        case 4u, 5u, 9u { return vec3f(1.0); } case 8u { return vec3f(2.0); }
        case 6u { return vec3f(a * 2.0); } case 7u { return vec3f(1.0 - min(a * 2.0, 1.0)); }
        default { if second { return styles[i].fix_b.rgb / 255.0; } return styles[i].fix_a.rgb / 255.0; }
    }
}

struct Both { @location(0) @blend_src(0) c: vec4f, @location(0) @blend_src(1) keep: vec4f }
@fragment fn both(d: Dot) -> Both { let i = ink(d); return Both(i.c, vec4f(i.keep, 1.0)); }
@fragment fn solid(d: Dot) -> @location(0) vec4f { return ink(d).c; }
/// Ce que le jeu a écrit lui-même : couleurs, puis profondeurs.
fn given(d: Dot) -> u32 { return extra[d.info.x + u32(d.pos.x) / frame.x]; }
@fragment fn patch_(d: Dot) -> @location(0) vec4f { return unpack4x8unorm(given(d)); }
@fragment fn relief(d: Dot) -> @builtin(frag_depth) f32 { return f32(given(d)) / 65535.0; }
