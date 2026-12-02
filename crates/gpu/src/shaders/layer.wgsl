// One layer composited onto the canvas: its texture at an opacity, optionally tinted (its colour
// replaced, its coverage kept). Premultiplied in and out. Unmoved, pixel for pixel; moved, turned
// or scaled, each canvas pixel looks back into the layer through the inverse map and blends the
// four pixels nearest (or takes the one under it when the layer is scaled up a lot). The
// composite may reach past the page: its pixels are the canvas's from the area's corner on. The
// paper is drawn the same way, on the page only (or everywhere). A layer with a blend mode is laid by `fs_layer_blend`
// onto a copy of what is under it (the backdrop), writing the result in place. In a symbol's frame
// the processor's sums are done: each pixel's colour rounded to bytes before it is laid, laid only
// where placing the picture reaches.

struct LayerParams {
    // rgb: the tint (the paper's colour for the paper); a: 1 to tint
    tint: vec4<f32>,
    // x: opacity; y: 1 for the paper; z: 1 for a paper that fills everything
    opacity: vec4<f32>,
    // the map back from the canvas into the layer: (a, b, c, d) and (e, f, moved, nearest)
    back: vec4<f32>,
    back_move: vec4<f32>,
    // the composite's corner on the canvas, and the page's width and height
    area: vec4<f32>,
    // x: the blend mode's number; y, z: the layer's texture's corner in its pixels (it covers
    // only its painted tiles); w: 1 for the processor's sums (a symbol's frame: the four nearest
    // pixels blended however far it is scaled, the colour rounded to bytes, laid only within
    // `clip`), 2 for them inside a group
    mode: vec4<f32>,
    // where it lays anything with the processor's sums: its painted tiles where they are placed
    clip: vec4<f32>,
};

@group(0) @binding(0) var layer_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: LayerParams;
@group(0) @binding(3) var backdrop_tex: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// The layer's pixel at q (its pixels), clear off its texture.
fn fetch(q: vec2<i32>) -> vec4<f32> {
    let t = q - vec2<i32>(i32(params.mode.y), i32(params.mode.z));
    let size = vec2<i32>(textureDimensions(layer_tex));
    if (t.x < 0 || t.y < 0 || t.x >= size.x || t.y >= size.y) {
        return vec4<f32>(0.0);
    }
    return textureLoad(layer_tex, t, 0);
}

@fragment
fn fs_layer(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return layer_colour(p);
}

@fragment
fn fs_layer_blend(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let under = textureLoad(backdrop_tex, vec2<i32>(floor(p.xy)), 0);
    return blend_onto(under, layer_colour(p), u32(params.mode.x));
}

// The layer's colour at target pixel `p`, at its opacity (premultiplied).
fn layer_colour(p: vec4<f32>) -> vec4<f32> {
    // where this pixel sits on the canvas
    let at = p.xy + params.area.xy;
    if (params.opacity.y > 0.5) {
        let page = at.x >= 0.0 && at.y >= 0.0 && at.x < params.area.z && at.y < params.area.w;
        return select(vec4<f32>(0.0), vec4<f32>(params.tint.rgb, 1.0), page || params.opacity.z > 0.5);
    }
    let sums = params.mode.w > 0.5;
    if (sums && (at.x < params.clip.x || at.y < params.clip.y || at.x >= params.clip.z || at.y >= params.clip.w)) {
        return vec4<f32>(0.0);
    }
    var c: vec4<f32>;
    if (params.back_move.z < 0.5) {
        c = fetch(vec2<i32>(floor(at)));
    } else {
        let m = params.back;
        let q = vec2<f32>(m.x * at.x + m.z * at.y + params.back_move.x, m.y * at.x + m.w * at.y + params.back_move.y);
        if (params.back_move.w > 0.5) {
            c = fetch(vec2<i32>(floor(q)));
        } else {
            let f = q - vec2<f32>(0.5);
            let i = vec2<i32>(floor(f));
            let t = f - floor(f);
            let top = mix(fetch(i), fetch(i + vec2<i32>(1, 0)), t.x);
            let bottom = mix(fetch(i + vec2<i32>(0, 1)), fetch(i + vec2<i32>(1, 1)), t.x);
            c = mix(top, bottom, t.y);
        }
    }
    if (sums) {
        c = floor(c * 255.0 + 0.5) / 255.0;
        // (rounded to no coverage: nothing laid on the frame itself, its colour still in a group)
        if (params.mode.w < 1.5 && c.a <= 0.0) {
            return vec4<f32>(0.0);
        }
    }
    if (params.tint.a > 0.5) {
        c = vec4<f32>(params.tint.rgb * c.a, c.a);
    }
    return c * params.opacity.x;
}
