// Effects run over a symbol frame's composite, each a pass from one texture into another, doing
// the processor's sums on the same bytes (premultiplied throughout): the colour adjustments pixel
// by pixel, and the pixelate over the box round what is painted, which two passes find first (each
// row's painted span, then the box of the spans) and keep in a texture the pixelate reads.

struct Fx {
    // adjustments: hue, saturation, brightness, contrast; pixelate: the cell's side, the pivot
    a: vec4<f32>,
    // the picture's width and height in the textures (from their top left corners)
    size: vec4<f32>,
}

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var bounds: texture_2d<f32>;
@group(0) @binding(2) var<uniform> fx: Fx;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// a whole number below 65536 as two bytes (the low one first), and back
fn two_bytes(v: i32) -> vec2<f32> {
    return vec2<f32>(f32(v & 255), f32((v >> 8u) & 255)) / 255.0;
}

fn from_bytes(v: vec2<f32>) -> i32 {
    return i32(round(v.x * 255.0)) + i32(round(v.y * 255.0)) * 256;
}

// each row's painted span: its first painted pixel and one past its last (none: the first past
// the last)
@fragment
fn fs_rows(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let y = i32(p.y);
    let w = i32(fx.size.x);
    var first = w;
    var past = 0;
    for (var x = 0; x < w; x++) {
        if (textureLoad(src, vec2<i32>(x, y), 0).a > 0.0) {
            first = min(first, x);
            past = x + 1;
        }
    }
    return vec4<f32>(two_bytes(first), two_bytes(past));
}

// the box round every row's span (`src` the rows' spans): its top left corner in the first pixel,
// one past its bottom right in the second (nothing painted: the first past the second)
@fragment
fn fs_box(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let h = i32(fx.size.y);
    var lo = vec2<i32>(65535, 65535);
    var hi = vec2<i32>(0, 0);
    for (var y = 0; y < h; y++) {
        let row = textureLoad(src, vec2<i32>(0, y), 0);
        let first = from_bytes(row.xy);
        let past = from_bytes(row.zw);
        if (past > first) {
            lo = min(lo, vec2<i32>(first, y));
            hi = max(hi, vec2<i32>(past, y + 1));
        }
    }
    if (i32(p.x) == 0) {
        return vec4<f32>(two_bytes(lo.x), two_bytes(lo.y));
    }
    return vec4<f32>(two_bytes(hi.x), two_bytes(hi.y));
}

// the whole part of n / c, exactly (c a whole number): the quotient set right where the division
// rounded it past a whole number
fn whole_cells(n: f32, c: f32) -> f32 {
    var k = floor(n / c);
    if ((k + 1.0) * c <= n) {
        k += 1.0;
    }
    if (k * c > n) {
        k -= 1.0;
    }
    return k;
}

// pixelate: within the box round what is painted, each pixel shows the pixel at its cell's corner
// (cells a.x a side, laid from the box's corner moved back by the pivot's share of what the cells
// overhang the box by; a corner past the box shows the box's edge)
@fragment
fn fs_pixelate(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let q = vec2<i32>(p.xy);
    let lo_bytes = textureLoad(bounds, vec2<i32>(0, 0), 0);
    let hi_bytes = textureLoad(bounds, vec2<i32>(1, 0), 0);
    let lo = vec2<i32>(from_bytes(lo_bytes.xy), from_bytes(lo_bytes.zw));
    let hi = vec2<i32>(from_bytes(hi_bytes.xy), from_bytes(hi_bytes.zw));
    if (q.x < lo.x || q.y < lo.y || q.x >= hi.x || q.y >= hi.y) {
        return textureLoad(src, q, 0);
    }
    let size = hi - lo;
    let cell = max(i32(fx.a.x), 1);
    let c = f32(cell);
    let over = vec2<f32>(vec2<i32>(cell, cell) - size % vec2<i32>(cell, cell)) * fx.a.yz;
    let n = vec2<f32>(q - lo) + vec2<f32>(0.5, 0.5) + over;
    let corner = vec2<f32>(whole_cells(n.x, c), whole_cells(n.y, c)) * c;
    let shown = clamp(vec2<i32>(corner), vec2<i32>(0, 0), size - vec2<i32>(1, 1));
    return textureLoad(src, lo + shown, 0);
}

// hue (0..1), saturation and brightness of a colour, and back
fn to_hsb(c: vec3<f32>) -> vec3<f32> {
    let e = 1.0e-10;
    var p = vec4<f32>(c.g, c.b, 0.0, -1.0 / 3.0);
    if (c.g < c.b) {
        p = vec4<f32>(c.b, c.g, -1.0, 2.0 / 3.0);
    }
    var q = vec4<f32>(c.r, p.y, p.z, p.x);
    if (c.r < p.x) {
        q = vec4<f32>(p.x, p.y, p.w, c.r);
    }
    let d = q.x - min(q.w, q.y);
    return vec3<f32>(abs(q.z + (q.w - q.y) / (6.0 * d + e)), d / (q.x + e), q.x);
}

fn hsb_part(hsb: vec3<f32>, k: f32) -> f32 {
    // (6 h + k is under 12: its remainder by 6)
    var t = 6.0 * hsb.x + k;
    if (t >= 6.0) {
        t -= 6.0;
    }
    let x = abs(t - 3.0) - 1.0;
    return hsb.z * (1.0 + (clamp(x, 0.0, 1.0) - 1.0) * hsb.y);
}

fn from_hsb(hsb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(hsb_part(hsb, 0.0), hsb_part(hsb, 4.0), hsb_part(hsb, 2.0));
}

// adjustments: the hue turned by a.x (turns), then the saturation (about the luma), brightness
// and contrast (about the middle) changed by a.y, a.z and a.w, on the colour without its alpha
@fragment
fn fs_adjust(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let v = textureLoad(src, vec2<i32>(p.xy), 0);
    let a = v.a;
    var c = v.rgb / max(a, 1.0 / 8388608.0);
    if (fx.a.x != 0.0) {
        let hsb = to_hsb(c);
        c = from_hsb(vec3<f32>(fract(hsb.x + fx.a.x), hsb.y, hsb.z));
    }
    let l = dot(c, vec3<f32>(0.2125, 0.7154, 0.0721));
    c = vec3<f32>(l) + (c - vec3<f32>(l)) * (1.0 + fx.a.y);
    c = clamp(c + vec3<f32>(fx.a.z), vec3<f32>(0.0), vec3<f32>(1.0));
    if (fx.a.w != 0.0) {
        c = (c - vec3<f32>(0.5)) * (1.0 + fx.a.w) + vec3<f32>(0.5);
    }
    // premultiplied, no colour above its alpha; to bytes with halves up, as the processor rounds
    let rgb = clamp(c * a, vec3<f32>(0.0), vec3<f32>(a));
    return floor(vec4<f32>(rgb, a) * 255.0 + vec4<f32>(0.5)) / 255.0;
}
