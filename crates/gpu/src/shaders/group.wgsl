// A group laid onto the canvas: the group as its layers made it (a texture the canvas's size, pixel
// for pixel), kept where its mask covers (a masked group: its base alone; or where it doesn't, turned
// inside out), at its opacity, coloured by its tint if any; laid over what is under it (`fs_group`)
// or, with a blend mode, onto a copy of it (`fs_group_blend`). `fs_opaque` writes a picture's colours
// opaque (black where it has none): a shown base under its run. Premultiplied in and out.

struct LayerParams {
    // rgb: the tint; a: 1 to tint
    tint: vec4<f32>,
    // x: the group's opacity; z: 1 to keep it where its mask isn't; w: 1 when it has a mask
    opacity: vec4<f32>,
    back: vec4<f32>,
    back_move: vec4<f32>,
    area: vec4<f32>,
    // x: the blend mode's number; w: 1 for the processor's sums (the group's colour rounded to
    // bytes before it is laid), 2 for them inside another group
    mode: vec4<f32>,
    clip: vec4<f32>,
};

@group(0) @binding(0) var group_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: LayerParams;
@group(0) @binding(2) var mask_tex: texture_2d<f32>;
@group(0) @binding(3) var backdrop_tex: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// The group's colour at target pixel `q`, masked, tinted and at its opacity.
fn group_colour(q: vec2<i32>) -> vec4<f32> {
    var c = textureLoad(group_tex, q, 0);
    if (params.opacity.w > 0.5) {
        let m = textureLoad(mask_tex, q, 0).a;
        c = c * select(m, 1.0 - m, params.opacity.z > 0.5);
    }
    if (params.tint.a > 0.5) {
        c = vec4<f32>(params.tint.rgb * c.a, c.a);
    }
    c = c * params.opacity.x;
    if (params.mode.w > 0.5) {
        c = floor(c * 255.0 + 0.5) / 255.0;
        if (params.mode.w < 1.5 && c.a <= 0.0) {
            return vec4<f32>(0.0);
        }
    }
    return c;
}

@fragment
fn fs_group(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return group_colour(vec2<i32>(floor(p.xy)));
}

@fragment
fn fs_group_blend(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let q = vec2<i32>(floor(p.xy));
    return blend_onto(textureLoad(backdrop_tex, q, 0), group_colour(q), u32(params.mode.x));
}

@fragment
fn fs_opaque(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(group_tex, vec2<i32>(floor(p.xy)), 0);
    if (c.a > 0.0) {
        return vec4<f32>(c.rgb / c.a, 1.0);
    }
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}
