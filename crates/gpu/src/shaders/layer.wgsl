// One layer composited onto the canvas: its texture, pixel for pixel, at an opacity, optionally
// tinted (its colour replaced, its coverage kept). Premultiplied in and out.

struct LayerParams {
    // rgb: the tint; a: 1 to tint
    tint: vec4<f32>,
    // x: opacity
    opacity: vec4<f32>,
};

@group(0) @binding(0) var layer_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: LayerParams;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_layer(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    var c = textureLoad(layer_tex, vec2<i32>(p.xy), 0);
    if (params.tint.a > 0.5) {
        c = vec4<f32>(params.tint.rgb * c.a, c.a);
    }
    return c * params.opacity.x;
}
