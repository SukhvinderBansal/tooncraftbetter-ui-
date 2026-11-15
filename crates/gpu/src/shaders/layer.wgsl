// One layer composited onto the canvas: its texture at an opacity, optionally tinted (its colour
// replaced, its coverage kept). Premultiplied in and out. Unmoved, pixel for pixel; moved, turned
// or scaled, each canvas pixel looks back into the layer through the inverse map and blends the
// four pixels nearest (or takes the one under it when the layer is scaled up a lot).

struct LayerParams {
    // rgb: the tint; a: 1 to tint
    tint: vec4<f32>,
    // x: opacity
    opacity: vec4<f32>,
    // the map back from the canvas into the layer: (a, b, c, d) and (e, f, moved, nearest)
    back: vec4<f32>,
    back_move: vec4<f32>,
};

@group(0) @binding(0) var layer_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: LayerParams;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// The layer's pixel at q, clear off the picture.
fn fetch(q: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(layer_tex));
    if (q.x < 0 || q.y < 0 || q.x >= size.x || q.y >= size.y) {
        return vec4<f32>(0.0);
    }
    return textureLoad(layer_tex, q, 0);
}

@fragment
fn fs_layer(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    var c: vec4<f32>;
    if (params.back_move.z < 0.5) {
        c = fetch(vec2<i32>(p.xy));
    } else {
        let m = params.back;
        let q = vec2<f32>(m.x * p.x + m.z * p.y + params.back_move.x, m.y * p.x + m.w * p.y + params.back_move.y);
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
    if (params.tint.a > 0.5) {
        c = vec4<f32>(params.tint.rgb * c.a, c.a);
    }
    return c * params.opacity.x;
}
