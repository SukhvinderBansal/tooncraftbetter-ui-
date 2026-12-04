//! Effects carried with a symbol's frame and run on the GPU (see `tooncraft_gpu`'s `effects`)
//! against the processor's effects over the frame drawn: the same picture within a level.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use tooncraft_engine::effects::{ADJUSTMENTS, Effect, EffectCache, EffectKind, PIXELATE, render};
use tooncraft_engine::geom::Vec2;
use tooncraft_engine::layered::Layered;
use tooncraft_engine::project::{DrawingLayer, Id, Project};
use tooncraft_engine::raster::Raster;
use tooncraft_engine::symbol::SymbolPictures;
use tooncraft_gpu::{Frame, FrameLayer, Gpu, Renderer, wgpu};

fn gpu() -> Option<Gpu> {
    match Gpu::headless() {
        Ok(g) => {
            g.device.on_uncaptured_error(Arc::new(|e| panic!("GPU error: {e}")));
            Some(g)
        }
        Err(e) => {
            eprintln!("skipped: {e}");
            None
        }
    }
}

/// A picture `w` × `h`: soft round blobs of many colours, strong and faint, within a margin of
/// clear pixels (so the box round what is painted isn't the picture's).
fn painted(w: u32, h: u32, seed: u32) -> Raster {
    let mut s = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    let mut next = move || {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        s >> 8
    };
    let blobs: Vec<(f32, f32, f32, [f32; 4])> = (0..9)
        .map(|_| {
            let (x, y) = ((next() % (w - 60) + 30) as f32, (next() % (h - 60) + 30) as f32);
            let radius = (next() % 24 + 5) as f32;
            let a = 0.3 + (next() % 70) as f32 / 100.0;
            let c = [(next() % 256) as f32 / 255.0, (next() % 256) as f32 / 255.0, (next() % 256) as f32 / 255.0, a];
            (x, y, radius, c)
        })
        .collect();
    let mut bytes = vec![0u8; (w * h * 4) as usize];
    for (i, p) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
        let mut c = [0.0f32; 4];
        for (bx, by, radius, colour) in &blobs {
            let d = ((x - bx).powi(2) + (y - by).powi(2)).sqrt();
            let cover = ((radius - d) / 3.0).clamp(0.0, 1.0) * colour[3];
            for k in 0..3 {
                c[k] = colour[k] * cover + c[k] * (1.0 - cover);
            }
            c[3] = cover + c[3] * (1.0 - cover);
        }
        *p = c.map(|v| (v * 255.0).round() as u8);
        // (premultiplied: no colour above its alpha)
        for k in 0..3 {
            p[k] = p[k].min(p[3]);
        }
    }
    let mut r = Raster::new(w, h);
    r.paste(0, 0, w, h, &bytes);
    r
}

fn effect(p: &mut Project, name: i64, kind: EffectKind) -> Effect {
    let mut e = Effect::new(p.new_id(), name);
    e.kind = kind;
    e
}

fn adjustments(p: &mut Project, hue: f32, saturation: f32, brightness: f32, contrast: f32) -> Effect {
    effect(p, ADJUSTMENTS, EffectKind::Adjustments { hue, saturation, brightness, contrast })
}

fn pixelate(p: &mut Project, cell_size: i64, pivot: (f32, f32)) -> Effect {
    effect(p, PIXELATE, EffectKind::Pixelate { cell_size, pivot: Vec2::new(pivot.0, pivot.1) })
}

/// A symbol clip of `size` with one row whose only drawing holds `layers` (top first).
fn symbol(p: &mut Project, size: (u32, u32), layers: Vec<DrawingLayer>) -> Id {
    let mut row = p.new_animation_layer("Row");
    let mut d = p.new_drawing(1, 2);
    d.layers = layers;
    d.settle_groups();
    row.drawings = vec![d];
    p.new_symbol("Clip", size, 24, vec![row])
}

fn pixel_layer(p: &mut Project, pixels: Raster) -> DrawingLayer {
    let mut l = p.new_drawing_layer("L");
    l.pixels = pixels;
    l
}

/// The scene's canvas composited at frame 1 as the canvas does, effects shown: with `on_gpu` its
/// symbol layers laid out for the GPU and the effects carried with their frames (how many frames
/// carry effects told, and that no picture of theirs was made on the processor), else everything
/// drawn and worked on by the processor. Read back.
fn composite(gpu: &Gpu, p: &Project, on_gpu: bool) -> (Vec<u8>, usize) {
    let mut p = p.clone();
    let mut pictures = SymbolPictures::of(&p.file).with_gpu(on_gpu);
    p.show_symbols(0, None, 1, &mut pictures);
    let clip = &p.scenes[0];
    let mut fx = EffectCache::default();
    fx.update(clip, 1, render::cap(render::DEFAULT_QUALITY), &p.file);
    let d = &clip.layers[0].drawings[0];
    let carried = d.layers.iter().filter(|l| fx.nested(l.id).is_some()).count();
    let layers: Vec<Layered<FrameLayer<'_>>> = tooncraft_engine::layered::drawing_items(d, 0, |l| {
        let m = l.matrix_at(0, clip.fps, true);
        let effected = fx.get(l.id);
        let own = l.symbol.as_ref().and_then(|u| u.nested.as_ref()).filter(|_| effected.is_none());
        let nested = fx.nested(l.id).or(own);
        vec![Layered::One(FrameLayer {
            id: l.id,
            pixels: effected.unwrap_or(&l.pixels),
            opacity: l.opacity,
            tint: None,
            transform: [m.a, m.b, m.c, m.d, m.e, m.f],
            nearest: false,
            blend: l.blend.mode(),
            nested,
        })]
    });
    let frame =
        Frame { canvas: (p.width, p.height), paper: None, paper_infinite: false, layers, selection: None, revision: 1 };
    let (w, h) = (p.width, p.height);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test target"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut r = Renderer::new(&gpu.device, wgpu::TextureFormat::Rgba8Unorm);
    let commands = r.render(&gpu.device, &gpu.queue, &frame, &view, (w, h), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [0.0; 4]);
    gpu.queue.submit([commands]);
    let shown = r.read_canvas(gpu).unwrap();
    if on_gpu {
        // nothing of the frames carrying effects was made on the processor
        for l in d.layers.iter().filter(|l| fx.nested(l.id).is_some()) {
            assert!(fx.get(l.id).is_some_and(Raster::is_undrawn), "its effects' picture was read");
            assert!(l.pixels.is_undrawn(), "its frame was drawn on the processor");
        }
    }
    (shown, carried)
}

/// The largest difference of any channel between `a` and `b`, and how many channels differ.
fn differences(a: &[u8], b: &[u8]) -> (u8, usize) {
    a.iter().zip(b).fold((0, 0), |(most, n), (x, y)| (most.max(x.abs_diff(*y)), n + usize::from(x != y)))
}

/// A scene showing a symbol (one picture, as it is: its composite is the picture's own bytes)
/// under `effects`.
fn one_picture_under(effects: impl Fn(&mut Project) -> Vec<Effect>) -> Project {
    let mut p = Project::new("fx", 300, 220, 24);
    let picture = pixel_layer(&mut p, painted(300, 220, 7));
    let clip = symbol(&mut p, (300, 220), vec![picture]);
    let mut shown = p.new_symbol_layer("Shown", clip, Vec2::ZERO);
    shown.effects = effects(&mut p);
    p.scenes[0].layers[0].drawings[0].layers = vec![shown];
    p
}

/// Adjustments and Pixelate on a symbol layer are carried with its frame and run on the GPU: the
/// canvas shows what the processor's effects make of the frame drawn, each channel within a level
/// (the frame's composite here is its one picture's bytes, so only the effects' own sums differ),
/// nearly all the same; and neither the frame nor its effects' picture is made on the processor.
#[test]
fn adjustments_and_pixelate_on_the_gpu_are_the_processors_within_a_level() {
    let Some(gpu) = gpu() else { return };
    type Chain = fn(&mut Project) -> Vec<Effect>;
    let chains: [(&str, Chain); 6] = [
        ("hue", |p| vec![adjustments(p, 0.37, 0.0, 0.0, 0.0)]),
        ("all four", |p| vec![adjustments(p, -0.21, 0.4, 0.12, -0.3)]),
        ("contrast up, darker", |p| vec![adjustments(p, 0.0, -0.6, -0.2, 0.8)]),
        ("pixelate", |p| vec![pixelate(p, 20, (0.5, 0.5))]),
        ("pixelate off centre", |p| vec![pixelate(p, 7, (0.25, 1.0))]),
        ("pixelate then adjustments", |p| vec![pixelate(p, 12, (0.5, 0.5)), adjustments(p, 0.5, 0.3, 0.05, 0.25)]),
    ];
    for (name, chain) in chains {
        let p = one_picture_under(chain);
        let (want, none) = composite(&gpu, &p, false);
        let (got, carried) = composite(&gpu, &p, true);
        assert_eq!((none, carried), (0, 1), "{name}");
        let plain = composite(&gpu, &one_picture_under(|_| Vec::new()), false).0;
        assert_ne!(want, plain, "{name}: the effects change the picture");
        let (most, differing) = differences(&got, &want);
        eprintln!("{name}: the largest difference {most}, {differing} of {} channels differ", want.len());
        assert!(most <= 1, "{name}: a channel differs by {most}");
        assert!(differing * 100 <= want.len(), "{name}: {differing} channels differ");
    }
}

/// Effects on a symbol inside another symbol, and on a symbol moved between pixels and turned:
/// carried with the frames laid out inside the outer frame too. The frames' composites are the
/// processor's within a level, which the effects' sums can widen (a contrast doubles it): within
/// four levels, nearly all within one.
#[test]
fn effects_inside_a_symbol_and_on_a_moved_one_stay_close_to_the_processors() {
    let Some(gpu) = gpu() else { return };
    let mut p = Project::new("fx", 320, 240, 24);
    let a = pixel_layer(&mut p, painted(200, 160, 3));
    let mut b = pixel_layer(&mut p, painted(200, 160, 4));
    b.transform.position = Vec2::new(12.0, -7.0);
    b.opacity = 0.7;
    let inner = symbol(&mut p, (200, 160), vec![b, a]);
    // the inner symbol twice in the outer one: under a pixelate and adjustments, and moved between
    // pixels under adjustments
    let mut first = p.new_symbol_layer("First", inner, Vec2::ZERO);
    first.effects = vec![pixelate(&mut p, 9, (0.5, 0.5)), adjustments(&mut p, 0.3, 0.2, 0.0, 0.2)];
    let mut second = p.new_symbol_layer("Second", inner, Vec2::new(100.0, 80.0));
    second.transform.position = Vec2::new(190.5, 150.25);
    second.transform.rotation = 0.3;
    second.effects = vec![adjustments(&mut p, -0.4, 0.0, 0.1, 0.0)];
    let outer = symbol(&mut p, (320, 240), vec![second, first]);
    let mut shown = p.new_symbol_layer("Shown", outer, Vec2::ZERO);
    shown.effects = vec![adjustments(&mut p, 0.1, -0.3, 0.0, 0.3)];
    p.scenes[0].layers[0].drawings[0].layers = vec![shown];
    let (want, _) = composite(&gpu, &p, false);
    let (got, carried) = composite(&gpu, &p, true);
    assert_eq!(carried, 1);
    let (most, differing) = differences(&got, &want);
    let far = got.iter().zip(&want).filter(|(x, y)| x.abs_diff(**y) > 1).count();
    eprintln!(
        "the largest difference {most}, {differing} of {} channels differ, {far} by more than a level",
        want.len()
    );
    assert!(most <= 4, "a channel differs by {most}");
    assert!(far * 200 <= want.len(), "{far} channels differ by more than a level");
    assert!(differing * 10 <= want.len(), "{differing} channels differ");
}
