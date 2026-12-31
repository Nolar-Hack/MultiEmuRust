enable dual_source_blending;

struct Frame { origin: vec2f, size: vec2f, scale: u32, layer: u32, b: u32, c: u32, view: vec4u, fine: array<vec4u, 16> }
@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var mirror: texture_2d_array<u32>;
@group(0) @binding(2) var sheet: texture_2d<f32>;

struct Point { @location(0) at: vec2f, @location(1) uvq: vec3f, @location(2) ends: vec4f, @location(3) color: vec3f, @location(4) info: vec4u }
struct Dot {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(linear) uvq: vec3f,
    @location(1) @interpolate(linear) color: vec3f,
    @location(2) @interpolate(flat) ends: vec4f,
    @location(3) @interpolate(flat) info: vec4u,
}
@vertex fn vs(p: Point) -> Dot {
    let at = (p.at * f32(frame.scale) - frame.origin) / frame.size * 2.0 - 1.0;
    return Dot(vec4f(at.x, -at.y, 0.0, 1.0), p.uvq, p.color, p.ends, p.info);
}

fn full(t: u32) -> vec3f { let c = vec3u(t, t >> 5u, t >> 10u) & vec3u(31u); return vec3f((c << vec3u(3u)) | (c >> vec3u(2u))); }

fn texel(at: vec2i, info: vec4u) -> u32 {
    let w = info.w;
    let u = ((u32(at.x) & w) | (w >> 16u)) & 255u;
    let v = ((u32(at.y) & (w >> 8u)) | (w >> 24u)) & 255u;
    let page = vec2u(info.y & 65535u, info.y >> 16u);
    let colors = vec2u(info.z & 65535u, info.z >> 16u);
    let row = (v + page.y) & 511u;
    let depth = info.x >> 16u & 3u;
    let layer = info.x >> 18u;
    if depth == 2u { return textureLoad(mirror, vec2u((page.x + u) & 1023u, row), layer, 0).r; }
    let k = 2u - depth;
    let t = textureLoad(mirror, vec2u((page.x + (u >> k)) & 1023u, row), layer, 0).r;
    let bits = 4u << depth;
    let i = t >> ((u & ((1u << k) - 1u)) * bits) & ((1u << bits) - 1u);
    return textureLoad(mirror, vec2u((colors.x + i) & 1023u, colors.y), layer, 0).r;
}

struct Ink { c: vec3f, a: f32, semi: bool }

const DITHERS = array<f32, 16>(-4.0, 0.0, -3.0, 1.0, 2.0, -2.0, 3.0, -1.0, -3.0, 1.0, -4.0, 0.0, 3.0, -1.0, 2.0, -2.0);

fn ink(d: Dot) -> Ink {
    let f = d.info.x;
    if (f & 1024u) != 0u { return Ink(d.color, 0.0, false); }
    if (f & 2048u) != 0u {
        let t = textureLoad(mirror, vec2u(d.uvq.xy), f >> 18u, 0).r;
        return Ink(full(t), max(f32(t >> 15u), 1.0 / 255.0), false);
    }
    let tint = clamp(floor(d.color + 0.5), vec3f(0.0), vec3f(255.0));
    var c = tint;
    var bit = false;
    if (f & 1u) != 0u {
        var uv = d.uvq.xy;
        if (f & 256u) == 0u { uv = clamp(uv / d.uvq.z + 0.5, d.ends.xy, d.ends.zw); }
        if (f & 64u) != 0u {
            // Mêle les quatre points voisins, sans ceux qui sont transparents.
            let p = uv - 0.5;
            let at = vec2i(floor(p));
            let k = floor(fract(p) * 16.0);
            let lo = vec2i(d.ends.xy);
            let hi = vec2i(d.ends.zw);
            var sum = vec3f(0.0);
            var all = 0.0;
            var marked = 0.0;
            for (var i = 0; i < 4; i++) {
                let o = vec2i(i & 1, i >> 1u);
                let w = select(16.0 - k.x, k.x, o.x == 1) * select(16.0 - k.y, k.y, o.y == 1);
                if w == 0.0 { continue; }
                let t = texel(clamp(at + o, lo, hi), d.info);
                if t == 0u { continue; }
                sum += full(t) * w;
                all += w;
                marked += w * f32(t >> 15u);
            }
            if all < 128.0 { discard; }
            c = floor(sum / all);
            bit = marked * 2.0 >= all;
        } else if (f & 32u) != 0u {
            // Une texture qui est elle-même une image fine.
            let page = vec2u(d.info.y & 65535u, d.info.y >> 16u);
            let at = ((vec2u(vec2i(floor(uv))) & vec2u(255u)) + page) & vec2u(1023u, 511u);
            let s = frame.scale;
            let t = textureLoad(sheet, at * s + min(vec2u(fract(uv) * f32(s)), vec2u(s - 1u)), 0);
            bit = t.a > 0.75;
            if !bit && all(t.rgb == vec3f(0.0)) { discard; }
            c = floor(t.rgb * 255.0 + 0.5);
        } else {
            let t = texel(vec2i(floor(uv)), d.info);
            if t == 0u { discard; }
            c = full(t);
            bit = (t >> 15u) != 0u;
        }
        if (f & 8u) == 0u { c = min(floor(c * tint / 128.0), vec3f(255.0)); }
    }
    let semi = (f & 4u) != 0u && ((f & 1u) == 0u || bit);
    let part = f >> 12u & 3u;
    if part == 1u && semi || part == 2u && !semi { discard; }
    if (f & 128u) != 0u {
        if (f & 16u) != 0u {
            let at = vec2u(d.pos.xy + frame.origin) & vec2u(3u);
            c = clamp(c + DITHERS[at.y * 4u + at.x], vec3f(0.0), vec3f(255.0));
        }
        let five = floor(c / 8.0);
        c = five * 8.0 + floor(five / 4.0);
    }
    return Ink(c, select(1.0 / 255.0, 1.0, bit || (f & 512u) != 0u), semi);
}

struct Both { @location(0) @blend_src(0) c: vec4f, @location(0) @blend_src(1) keep: vec4f }
@fragment fn both(d: Dot) -> Both {
    let i = ink(d);
    let mode = d.info.x >> 14u & 3u;
    var c = i.c;
    var keep = 0.0;
    if i.semi {
        keep = 1.0;
        if mode == 0u { c *= 0.5; keep = 0.5; } else if mode == 3u { c = floor(c / 4.0); }
    }
    return Both(vec4f(c / 255.0, i.a), vec4f(keep));
}
@fragment fn one(d: Dot) -> @location(0) vec4f {
    let i = ink(d);
    let quarter = i.semi && (d.info.x >> 14u & 3u) == 3u;
    return vec4f(select(i.c, floor(i.c / 4.0), quarter) / 255.0, i.a);
}

// --- Image montrée ---

@vertex fn screen(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}
fn is_fine(at: vec2u) -> bool {
    let t = at / (frame.scale * 16u);
    let i = t.y * 2u + (t.x >> 5u);
    return (frame.fine[i >> 2u][i & 3u] >> (t.x & 31u) & 1u) != 0u;
}
/// `p` : place dans la partie montrée ; rien au-dehors ne compte.
fn look(p: vec2i) -> vec4f {
    if any(p < vec2i(0)) || any(p >= vec2i(frame.view.zw)) { return vec4f(0.0); }
    let at = (vec2u(p) + frame.view.xy) % (vec2u(1024u, 512u) * frame.scale);
    if !is_fine(at) { return vec4f(0.0); }
    return textureLoad(sheet, at, 0);
}
/// La couleur d'à côté bouche un trou plus mince qu'un point d'origine.
fn across(p: vec2i, way: vec2i, s: i32) -> vec4f {
    for (var a = 1; a < s; a++) {
        let c = look(p - way * a);
        if c.a == 0.0 { continue; }
        for (var k = 1; k <= s - a; k++) { if look(p + way * k).a != 0.0 { return c; } }
        return vec4f(0.0);
    }
    return vec4f(0.0);
}
@fragment fn show(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(pos.xy);
    let at = (vec2u(p) + frame.view.xy) % (vec2u(1024u, 512u) * frame.scale);
    let small = full(textureLoad(mirror, at / frame.scale, frame.layer, 0).r) / 255.0;
    if !is_fine(at) { return vec4f(small, 1.0); }
    let own = textureLoad(sheet, at, 0);
    if own.a != 0.0 { return vec4f(own.rgb, 1.0); }
    // Un peu plus large si l'image d'origine, elle, est peinte là.
    let s = i32(frame.scale) + select(0, 2, any(abs(small - own.rgb) > vec3f(0.002)));
    var c = across(p, vec2i(0, 1), s);
    if c.a == 0.0 { c = across(p, vec2i(1, 0), s); }
    return vec4f(select(own.rgb, c.rgb, c.a != 0.0), 1.0);
}
