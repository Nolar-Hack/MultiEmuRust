enable dual_source_blending;

struct Tile { at: vec4i, how: vec4i, ends: vec4i, more: vec4i }
struct Style {
    mix: array<vec4u, 4>,
    prim: vec4i, env: vec4i, fog: vec4i, blend: vec4i,
    center: vec4i, width: vec4i, rest: vec4i,
    blender: array<vec4u, 2>,
    convert: vec4i,
    tex: array<vec4i, 2>,
    flags: vec4u,
}
@group(0) @binding(0) var<uniform> frame: vec4u;
@group(0) @binding(1) var<storage, read> styles: array<Style>;
@group(0) @binding(2) var<storage, read> tiles: array<Tile>;
@group(0) @binding(3) var<storage, read> extra: array<u32>;
@group(0) @binding(4) var atlas: texture_2d_array<f32>;

struct Point { @location(0) at: vec3f, @location(1) shade: vec4f, @location(2) stw: vec3f, @location(3) info: vec2u }
struct Dot {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(linear) shade: vec4f,
    @location(1) @interpolate(linear) stw: vec3f,
    @location(2) @interpolate(flat) info: vec2u,
}
@vertex fn vs(p: Point) -> Dot { return Dot(vec4f(p.at, 1.0), p.shade, p.stw, p.info); }

// Indications de la forme.
const TEXTURED = 1u;
const EXACT = 2u;
const FLAT = 4u;
const PATCH = 8u;
// Réglages.
const TWO = 1u;
const COPY = 2u;
const FORCE = 4u;
const PERSP = 8u;
const LODS = 16u;
const DETAIL = 32u;
const SHARPEN = 64u;
const ALPHA_CVG = 128u;
const CVG_ALPHA = 256u;
const USE0 = 512u;
const USE1 = 1024u;

// --- Textures ---

/// Position entière, voisine et reste, sur un axe. `m` : 1 miroir, 2 arrêt au bord.
fn axis(at: i32, shift: i32, mask: i32, low: i32, last: i32, m: i32) -> vec3i {
    var v = select(extractBits(at << u32(16 - shift), 0u, 16u), at >> u32(shift), shift < 11) - low;
    let stop = (m & 2) != 0;
    if stop { v = clamp(v, 0, last << 5u); }
    var a = v >> 5u;
    var b = a + 1;
    if stop { b = min(b, last); }
    if mask > 0 {
        let whole = (1 << u32(mask)) - 1;
        if (m & 1) != 0 { a ^= -((a >> u32(mask)) & 1); b ^= -((b >> u32(mask)) & 1); }
        a &= whole;
        b &= whole;
    }
    return vec3i(a, b, v & 31);
}
fn load(k: i32, s: i32, t: i32) -> vec4i {
    let at = tiles[k].at;
    let more = tiles[k].more;
    var p = vec2i(s, t);
    if (more.x & 16) != 0 { p = vec2i((t * more.y + s + more.z) & 0x7FF, t & 1); }
    else if t >= at.w { return vec4i(0); }
    return vec4i(textureLoad(atlas, at.xy + p, at.z, 0) * 255.0 + 0.5);
}
fn sample(k: i32, uv: vec2i, filter_: u32) -> vec4i {
    if k < 0 { return vec4i(0); }
    let how = tiles[k].how;
    let ends = tiles[k].ends;
    let more = tiles[k].more.x;
    let s = axis(uv.x, how.x, how.z, ends.x, ends.z, more & 3);
    let t = axis(uv.y, how.y, how.w, ends.y, ends.w, more >> 2u & 3);
    if filter_ == 0u { return load(k, s.x, t.x); }
    if filter_ == 2u {
        let a = load(k, s.x, t.x) * (32 - s.z) + load(k, s.y, t.x) * s.z;
        let b = load(k, s.x, t.y) * (32 - s.z) + load(k, s.y, t.y) * s.z;
        return (a * (32 - t.z) + b * t.z + 512) >> vec4u(10u);
    }
    // La console ne mélange que trois points voisins : le coin le plus proche, et ses deux voisins.
    let far = s.z + t.z >= 32;
    let sa = select(s.xy, s.yx, far);
    let ta = select(t.xy, t.yx, far);
    let w = select(vec2i(s.z, t.z), 32 - vec2i(s.z, t.z), far);
    let a = load(k, sa.x, ta.x);
    return a + ((w.x * (load(k, sa.y, ta.x) - a) + w.y * (load(k, sa.x, ta.y) - a) + 16) >> vec4u(5u));
}
fn video(i: u32, k: i32, c: vec4i) -> vec4i {
    if k < 0 || (tiles[k].more.x & 32) == 0 { return c; }
    let m = styles[i].convert;
    let u = c.x - 128;
    let v = c.y - 128;
    let y = c.z;
    return vec4i(y + ((m.x * v + 128) >> 8u), y + ((m.y * u + m.z * v + 128) >> 8u), y + ((m.w * u + 128) >> 8u), y);
}
fn place(stw: vec3f, persp: bool) -> vec2i {
    if persp { return clamp(vec2i(trunc(stw.xy * (32768.0 / max(stw.z, 1.0)))), vec2i(-65536), vec2i(65535)); }
    return vec2i(floor(stw.xy / 65536.0 + 0.015));
}

// --- Couleurs ---

var<private> regs: array<vec4i, 10>;
fn pick3(code: u32) -> vec3i { let v = regs[code >> 2u & 15u]; return select(vec3i(v[code & 3u]), v.rgb, code >= 64u); }
fn pick1(code: u32) -> i32 { return regs[code >> 2u & 15u][code & 3u]; }
fn wrap(v: vec4i) -> vec4i { return ((v + 0x80) & vec4i(0x1FF)) - 0x80; }

/// Couleur, puis part de l'image déjà peinte qui reste.
struct Ink { c: vec3f, keep: f32 }

fn ink(d: Dot) -> Ink {
    let scale = f32(frame.x);
    let dx = dpdx(d.stw);
    let dy = dpdy(d.stw);
    let px = floor(d.pos.xy);
    let what = d.info.y & 15u;
    if (what & PATCH) != 0u {
        let v = extra[d.info.x + u32(px.x) / frame.x];
        return Ink(vec3f(vec3u(v, v >> 8u, v >> 16u) & vec3u(255u)), 0.0);
    }
    if (what & FLAT) != 0u { return Ink(select(d.shade.rgb, d.stw, (u32(px.x) / frame.x & 1u) != 0u), 0.0); }
    let i = d.info.x;
    let flags = styles[i].flags.x;
    let field = styles[i].flags.w;
    if field < 2u && (u32(px.y) / frame.x & 1u) != field { discard; }

    regs[0] = vec4i(0);
    regs[1] = vec4i(0);
    regs[2] = vec4i(0);
    regs[3] = styles[i].prim;
    regs[4] = clamp(vec4i(d.shade / 65536.0), vec4i(0), vec4i(255));
    regs[5] = styles[i].env;
    var noise = (u32(px.x) * 0x9E3779B1u) ^ (u32(px.y) * 0x85EBCA77u) ^ d.info.y;
    noise ^= noise << 13u; noise ^= noise >> 17u; noise ^= noise << 5u;
    regs[6] = vec4i(256, 0, i32(noise >> 24u), 0);
    let rest = styles[i].rest;
    regs[7] = rest;
    regs[8] = styles[i].center;
    regs[9] = styles[i].width;

    if (what & TEXTURED) != 0u {
        var stw = d.stw;
        if (what & EXACT) != 0u { let off = px % vec2f(scale); stw -= dx * off.x + dy * off.y; }
        let persp = (flags & PERSP) != 0u;
        let uv = place(stw, persp);
        let kind = select(styles[i].flags.z, 0u, (flags & COPY) != 0u);
        var at = vec2i(0, 1);
        if (flags & LODS) != 0u {
            // Plus la surface est loin, plus on prend une petite version de la texture.
            let e = abs(place(stw + dx * scale, persp) - uv);
            let g = abs(place(stw + dy * scale, persp) - uv);
            let far = min(max(max(e.x, e.y), max(g.x, g.y)), 0x7FFF);
            let top = i32(styles[i].flags.y & 255u);
            let near = far < 32;
            let detail = (flags & DETAIL) != 0u;
            let sharpen = (flags & SHARPEN) != 0u;
            let l = max(max(far, rest.w), select(32, 0, sharpen || detail));
            let level = select(firstLeadingBit(l >> 5u), 0, l < 32);
            var frac = (l << 3u >> u32(level)) & 255;
            if near && l < 32 { frac = select(select(0, l << 3u, detail), (l << 3u) - 256, sharpen); }
            if level >= top && !(near && (sharpen || detail)) { frac = 255; }
            regs[6].w = frac;
            let lv = min(level, top);
            if detail { at = select(vec2i(min(lv + 1, top + 1), min(lv + 2, top + 1)), vec2i(0, 1), near); }
            else { at = vec2i(lv, select(min(lv + 1, top), lv, near && !sharpen)); }
        }
        at &= vec2i(7);
        if (flags & USE0) != 0u { let k = styles[i].tex[at.x >> 2u][at.x & 3]; regs[1] = video(i, k, sample(k, uv, kind)); }
        if (flags & USE1) != 0u { let k = styles[i].tex[at.y >> 2u][at.y & 3]; regs[2] = video(i, k, sample(k, uv, kind)); }
    }

    var o = regs[1];
    if (flags & COPY) == 0u {
        for (var pass_ = select(1u, 0u, (flags & TWO) != 0u); pass_ < 2u; pass_++) {
            let m = styles[i].mix[pass_ * 2u];
            let n = styles[i].mix[pass_ * 2u + 1u];
            let c = (pick3(m.x) - pick3(m.y)) * pick3(m.z) + (pick3(m.w) << vec3u(8u));
            let a = (pick1(n.x) - pick1(n.y)) * pick1(n.z) + (pick1(n.w) << 8u);
            regs[0] = wrap((vec4i(c, a) + 0x80) >> vec4u(8u));
        }
        o = clamp(regs[0], vec4i(0), vec4i(255));
    }
    var alpha = o.a;
    let force = (flags & FORCE) != 0u;
    // On n'adoucit pas les bords : on coupe au milieu de la transparence.
    if (flags & CVG_ALPHA) != 0u { if alpha < select(96, 32, force) { discard; } }
    else if (flags & ALPHA_CVG) != 0u { alpha = 255; }
    let test = styles[i].flags.y >> 8u;
    if test == 1u && alpha < select(styles[i].blend.a, 128, (flags & COPY) != 0u) || test == 2u && alpha < regs[6].z { discard; }

    var ink = Ink(vec3f(o.rgb), 0.0);
    if (flags & COPY) != 0u { return ink; }
    let passes = select(1u, 2u, (flags & TWO) != 0u);
    let blend = Ink(vec3f(styles[i].blend.rgb), 0.0);
    let fog = Ink(vec3f(styles[i].fog.rgb), 0.0);
    for (var pass_ = 0u; pass_ < passes; pass_++) {
        let b = styles[i].blender[pass_];
        var src: array<Ink, 4>;
        src[0] = ink; src[1] = Ink(vec3f(0.0), 1.0); src[2] = blend; src[3] = fog;
        let p = src[b.x];
        if pass_ + 1u == passes && !force { ink = p; break; }
        let m = src[b.z];
        var weigh = vec4i(alpha, styles[i].fog.a, regs[4].a, 0)[b.y];
        weigh += weigh >> 7u;
        let x = f32(weigh) / 256.0;
        let y = vec4f(1.0 - x, 1.0, 1.0, 0.0)[b.w];
        ink = Ink(min(p.c * x + m.c * y, vec3f(255.0)), min(p.keep * x + m.keep * y, 1.0));
    }
    return ink;
}

struct Both { @location(0) @blend_src(0) c: vec4f, @location(0) @blend_src(1) keep: vec4f }
@fragment fn both(d: Dot) -> Both { let i = ink(d); return Both(vec4f(i.c / 255.0, 1.0), vec4f(i.keep)); }
@fragment fn solid(d: Dot) -> @location(0) vec4f { return vec4f(ink(d).c / 255.0, 1.0); }
/// Ne sert qu'à marquer le pochoir.
@fragment fn nothing() -> @location(0) vec4f { return vec4f(0.0); }
/// Profondeurs écrites par le jeu lui-même.
@fragment fn relief(d: Dot) -> @builtin(frag_depth) f32 {
    let v = extra[d.info.x + u32(d.pos.x) / frame.x];
    return select(f32(v) / 262144.0, 1.0, v >= 0x3FFFFu);
}
