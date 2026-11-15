// A masked group laid onto the canvas: the group as its layers made it, kept where its mask (its
// base alone) covers, or where it doesn't when the mask is turned inside out. Both are textures of
// the canvas's size, pixel for pixel; premultiplied in and out.

struct LayerParams {
    tint: vec4<f32>,
    // z: 1 to keep the group where its mask isn't
    opacity: vec4<f32>,
    back: vec4<f32>,
    back_move: vec4<f32>,
    area: vec4<f32>,
};

@group(0) @binding(0) var group_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: LayerParams;
@group(0) @binding(2) var mask_tex: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_group(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let q = vec2<i32>(floor(p.xy));
    let c = textureLoad(group_tex, q, 0);
    let m = textureLoad(mask_tex, q, 0).a;
    return c * select(m, 1.0 - m, params.opacity.z > 0.5);
}
