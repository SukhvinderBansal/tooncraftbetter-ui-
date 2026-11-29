//! ToonCraft's GPU renderer (wgpu): drawings, layers, compositing and presenting the canvas to a
//! window surface, for what `tooncraft-engine` describes.
//!
//! The core describes a frame as its layers back to front (each a picture with an opacity and
//! perhaps a tint: the onion skin's neighbours are layers too). The renderer keeps a texture per
//! picture, sending only the tiles whose version changed; composites them over the paper into a
//! canvas texture (with smaller copies for zooming out) only when the frame's revision or the
//! composite's area changes; and every time draws that canvas into the target through the view.
//! The composite covers the page and, past its edges, whatever of the layers reaches into the
//! part of the plane the view shows: layers moved or scaled past the page show over the surround,
//! the paper only on the page (or, an infinite paper, everywhere: the screen round the canvas then
//! takes its colour in place of the surround and the grid). While there is a selection, the screen
//! outside it is hatched over everything.
//!
//! Groups are laid together in a scratch texture and then laid on as one: a masked group (a base
//! and the layers clipped to it, its base alone in a second texture, laid on through its alpha) and
//! an isolated one (a row below full opacity or with a mode of its own, the onion skin's
//! neighbours). A layer or group with a blend mode is laid onto a copy of what is under it.

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use tooncraft_engine::brush::BlendMode;
use tooncraft_engine::layered::Layered;
use tooncraft_engine::raster::{Raster, TILE, TILE_BYTES};

pub use wgpu;

/// The format of the layers' and the canvas's textures: premultiplied bytes, blended as they are.
pub const CANVAS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The most bytes of layer textures kept on the GPU at once (the least recently drawn go first).
pub const LAYER_BUDGET: u64 = 256 << 20;

/// A readback asks for at most this many bytes of buffer at once (and never more than the device
/// takes): a bigger rectangle is read in bands of rows.
pub const READBACK_BAND: u64 = 64 << 20;

/// A wait on the GPU is this long at most at a time; between, whether the device was lost is
/// looked at (see [`wait_for`]).
pub const WAIT_SLICE: std::time::Duration = std::time::Duration::from_millis(50);

/// The longest a wait on the GPU goes on before it gives up.
pub const WAIT_LONGEST: std::time::Duration = std::time::Duration::from_secs(10);

/// A device to draw with, and what it has been through.
#[derive(Clone, Debug)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub watch: DeviceWatch,
}

impl Gpu {
    /// A device with no window (tests, exports).
    pub fn headless() -> Result<Gpu, String> {
        Gpu::create(wgpu::Instance::default(), None)
    }

    /// A device that can draw into `surface`, made from `instance`.
    pub fn for_surface(instance: wgpu::Instance, surface: &wgpu::Surface<'_>) -> Result<Gpu, String> {
        Gpu::create(instance, Some(surface))
    }

    fn create(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Gpu, String> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("no GPU: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("tooncraft"),
            required_limits: adapter.limits(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| format!("the GPU's device: {e}"))?;
        log::info!("{}", device_summary(&adapter.get_info(), &device.limits()));
        let watch = DeviceWatch::on(&device);
        Ok(Gpu { instance, adapter, device, queue, watch })
    }
}

/// What a device has been through since it was made: its errors (validation and out of memory)
/// counted, and whether its driver lost it. Clones share what they hold.
#[derive(Clone, Debug, Default)]
pub struct DeviceWatch {
    errors: Arc<AtomicU64>,
    lost: Arc<AtomicBool>,
}

/// How many of a device's errors are written to the log one by one; after them only the
/// 32nd, 64th, 128th and so on, with the count (a device lost fails every frame after).
pub const ERRORS_TOLD: u64 = 16;

impl DeviceWatch {
    /// Watches `device` from now on: an error is written to the log, never panics (wgpu's own
    /// handler panics, and a frame drawn wrong must never take the app down); a loss is written
    /// to the log and kept, for whoever draws to make a new device.
    pub fn on(device: &wgpu::Device) -> DeviceWatch {
        let watch = DeviceWatch::default();
        let errors = Arc::clone(&watch.errors);
        device.on_uncaptured_error(Arc::new(move |e| {
            let n = errors.fetch_add(1, Ordering::Relaxed) + 1;
            if error_told(n) {
                log::error!("GPU error ({n} so far): {e}");
            }
        }));
        let lost = Arc::clone(&watch.lost);
        device.set_device_lost_callback(move |reason, message| {
            lost.store(true, Ordering::Release);
            log::error!("the GPU device was lost ({reason:?}): {message}");
        });
        watch
    }

    /// The errors the device has had.
    pub fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    /// Whether the device has been lost: nothing drawn with it shows any more.
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }
}

/// Whether a device's `n`-th error (from 1) is written to the log (see [`ERRORS_TOLD`]).
pub fn error_told(n: u64) -> bool {
    n <= ERRORS_TOLD || n.is_power_of_two()
}

/// The most times a surface's configure is tried at once while the GPU refuses it for not coming
/// idle (see [`configure_tries`]).
pub const CONFIGURE_TRIES: u32 = 4;

/// How long after a refused configure the next try comes.
const CONFIGURE_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(2);

/// What wgpu's error says where a configure was refused because the GPU didn't come idle in time
/// (other work sent meanwhile, as while a project opens).
const NOT_IDLE: &str = "come idle";

/// Tries `configure` (one configure of a window's surface, giving its error if any) until it
/// works: again at once, [`CONFIGURE_AGAIN_AFTER`] apart and [`CONFIGURE_TRIES`] times at most,
/// while the GPU refuses it for not coming idle; any other error is given at once. How many tries
/// it took, or how many were made and the last error.
pub fn configure_tries(mut configure: impl FnMut() -> Option<String>) -> Result<u32, (u32, String)> {
    let mut tries = 0;
    loop {
        tries += 1;
        let Some(e) = configure() else { return Ok(tries) };
        if tries >= CONFIGURE_TRIES || !e.contains(NOT_IDLE) {
            return Err((tries, e));
        }
        std::thread::sleep(CONFIGURE_AGAIN_AFTER);
    }
}

/// Configures `surface` with `config` on `device` (tried again at once while the GPU is busy, see
/// [`configure_tries`]); whether it took. One refused leaves the surface unconfigured: the caller
/// tries again with the next frame, never draws on it as if it were.
pub fn configure_surface(
    device: &wgpu::Device,
    surface: &wgpu::Surface<'_>,
    config: &wgpu::SurfaceConfiguration,
) -> bool {
    let tried = configure_tries(|| {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(device, config);
        pollster::block_on(scope.pop()).map(|e| e.to_string())
    });
    match tried {
        Err((tries, e)) => {
            log::warn!("the window's surface couldn't be configured yet (tried {tries} times): {e}");
            false
        }
        Ok(tries) => {
            if tries > 1 {
                log::info!("the window's surface configured in {tries} tries (the GPU was busy)");
            }
            log::info!(
                "surface {}×{} {:?} {:?} {:?}",
                config.width,
                config.height,
                config.format,
                config.present_mode,
                config.alpha_mode
            );
            true
        }
    }
}

/// How long to wait before making a device again after `failed` tries in a row failed (none yet:
/// at once): half a second, doubling, five seconds at most. A lost device is made again for as
/// long as the window lives (a driver reset can take a while to end).
pub fn remake_after(failed: u32) -> std::time::Duration {
    if failed == 0 {
        return std::time::Duration::ZERO;
    }
    let ms = (500u64 << failed.saturating_sub(1).min(4)).min(5_000);
    std::time::Duration::from_millis(ms)
}

/// The device in one line for the top of the log: the GPU, its driver and backend, and the limits
/// the canvas is drawn within.
pub fn device_summary(info: &wgpu::AdapterInfo, limits: &wgpu::Limits) -> String {
    format!(
        "GPU: {} ({:?}, {:?}), driver {} {}; textures to {} px, buffers to {} MB, uniform bindings to {} KB",
        info.name,
        info.backend,
        info.device_type,
        info.driver,
        info.driver_info,
        limits.max_texture_dimension_2d,
        limits.max_buffer_size >> 20,
        limits.max_uniform_buffer_binding_size >> 10
    )
}

/// One layer of a frame: a picture, its opacity, its tint (its colour replaced) if any, and where
/// it shows: the map `[a, b, c, d, e, f]` from its pixels to the canvas's,
/// `(a·x + c·y + e, b·x + d·y + f)`.
#[derive(Clone, Copy, Debug)]
pub struct FrameLayer<'a> {
    /// Names the picture's texture: the same id means the same texture, updated tile by tile.
    pub id: u64,
    pub pixels: &'a Raster,
    pub opacity: f32,
    pub tint: Option<[f32; 3]>,
    pub transform: [f32; 6],
    /// Moved, turned or scaled, it takes the nearest pixel at any size (else it blends them until
    /// it is scaled up past [`NEAREST_ABOVE`]).
    pub nearest: bool,
    /// How it meets what is under it.
    pub blend: BlendMode,
}

/// A selection to hatch round: its mask (the coverage in a picture's alpha), the map from the
/// mask's pixels to the canvas's, how strongly the hatching shows (0..1) and the seconds it has
/// moved for.
#[derive(Clone, Copy, Debug)]
pub struct FrameSelection<'a> {
    pub id: u64,
    pub pixels: &'a Raster,
    pub transform: [f32; 6],
    pub strength: f32,
    pub time: f32,
}

/// What a frame shows, back to front: layers, and masked and isolated groups of them.
pub type FrameItem<'a> = Layered<FrameLayer<'a>>;

/// A layer shown where it is.
pub const UNMOVED: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// A layer scaled up more than this many times shows its pixels as they are; less, blended between
/// them.
pub const NEAREST_ABOVE: f32 = 2.0;

/// What a frame of the canvas shows.
#[derive(Clone, Debug)]
pub struct Frame<'a> {
    /// The canvas's size in pixels.
    pub canvas: (u32, u32),
    /// The paper's colour (sRGB, opaque), or none for a clear canvas.
    pub paper: Option<[f32; 3]>,
    /// The paper fills everything, not only the page.
    pub paper_infinite: bool,
    /// Back to front.
    pub layers: Vec<FrameItem<'a>>,
    /// The selection, hatched round over everything.
    pub selection: Option<FrameSelection<'a>>,
    /// Changes whenever anything above does: the same revision reuses the last composite.
    pub revision: u64,
}

impl<'a> Frame<'a> {
    /// Every layer it shows, back to front.
    pub fn leaves(&self) -> Vec<&FrameLayer<'a>> {
        self.layers.iter().flat_map(Layered::leaves).collect()
    }
}

/// The view: the canvas-to-target map `p ↦ (a·x + c·y + e, b·x + d·y + f)` in target pixels.
pub type ViewMap = [f32; 6];

/// A grid drawn round the canvas in place of the plain surround: squares `period` target pixels
/// a side from the target's top left, fixed on the screen, each line the last `width` pixels of
/// its square, in `colour` (as the target encodes it, like the surround).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackgroundGrid {
    pub period: f32,
    pub width: f32,
    pub colour: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GridParams {
    lines: [f32; 4],
    colour: [f32; 4],
}

/// The part of the canvas plane a composite covers, in canvas pixels: the page and what of the
/// layers shows past its edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The view's part of the plane is taken in steps this large (canvas pixels), so small pans and
/// zooms keep the composite.
pub const AREA_STEP: f64 = 256.0;

/// The bounding box `[x0, y0, x1, y1]` of `points`.
fn bounds_of(points: impl IntoIterator<Item = (f64, f64)>) -> Option<[f64; 4]> {
    points.into_iter().fold(None, |acc, (u, v)| {
        Some(match acc {
            None => [u, v, u, v],
            Some([x0, y0, x1, y1]) => [x0.min(u), y0.min(v), x1.max(u), y1.max(v)],
        })
    })
}

/// Where the composite of `frame` reaches: the page (the canvas's size cut to `max_side`), and
/// past it whatever the layers cover within the plane's part that `view` shows in a target of
/// `target` pixels (taken in steps of [`AREA_STEP`]), at most a page's size beyond each edge and
/// `max_side` across.
pub fn composite_area(frame: &Frame<'_>, view: ViewMap, target: (u32, u32), max_side: u32) -> Area {
    let max_side = max_side.max(1);
    let (pw, ph) = (frame.canvas.0.clamp(1, max_side), frame.canvas.1.clamp(1, max_side));
    let page = Area { x: 0, y: 0, width: pw, height: ph };
    let (pw, ph) = (f64::from(pw), f64::from(ph));
    // where the layers reach
    let corners = frame.leaves().into_iter().flat_map(|layer| {
        let b = layer.pixels.tile_bounds();
        let [a, bb, c, d, e, f] = layer.transform.map(f64::from);
        let shows = !b.is_empty() && layer.transform.iter().all(|v| v.is_finite()) && (a * d - bb * c).abs() > 1e-12;
        let corners = if shows { vec![(b.x0, b.y0), (b.x1, b.y0), (b.x1, b.y1), (b.x0, b.y1)] } else { Vec::new() };
        corners.into_iter().map(move |(x, y)| {
            let (x, y) = (f64::from(x), f64::from(y));
            (a * x + c * y + e, bb * x + d * y + f)
        })
    });
    let Some(reach) = bounds_of(corners) else { return page };
    if reach[0] >= 0.0 && reach[1] >= 0.0 && reach[2] <= pw && reach[3] <= ph {
        return page;
    }
    // the part of the plane the target shows
    let [va, vb, vc, vd, ve, vf] = view.map(f64::from);
    let det = va * vd - vb * vc;
    if !view.iter().all(|v| v.is_finite()) || det.abs() < 1e-12 {
        return page;
    }
    let (tw, th) = (f64::from(target.0), f64::from(target.1));
    let back = |(sx, sy): (f64, f64)| {
        let (dx, dy) = (sx - ve, sy - vf);
        ((vd * dx - vc * dy) / det, (va * dy - vb * dx) / det)
    };
    let Some(shown) = bounds_of([(0.0, 0.0), (tw, 0.0), (tw, th), (0.0, th)].map(back)) else { return page };
    let down = |v: f64| (v / AREA_STEP).floor() * AREA_STEP;
    let up = |v: f64| (v / AREA_STEP).ceil() * AREA_STEP;
    let x0 = reach[0].max(down(shown[0])).max(-pw).min(0.0).floor();
    let y0 = reach[1].max(down(shown[1])).max(-ph).min(0.0).floor();
    let x1 = reach[2].min(up(shown[2])).min(2.0 * pw).max(pw).ceil();
    let y1 = reach[3].min(up(shown[3])).min(2.0 * ph).max(ph).ceil();
    // cut to the largest texture, sharing what is left between the two sides
    let fit = |before: f64, after: f64, side: f64| -> (f64, f64) {
        let room = f64::from(max_side) - side;
        if before + after <= room {
            return (before, after);
        }
        let b = (before * room / (before + after)).floor();
        (b, (room - b).max(0.0))
    };
    let (left, right) = fit(-x0, x1 - pw, pw);
    let (top, bottom) = fit(-y0, y1 - ph, ph);
    Area { x: -(left as i32), y: -(top as i32), width: (pw + left + right) as u32, height: (ph + top + bottom) as u32 }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LayerParams {
    tint: [f32; 4],
    /// The opacity, 1 to draw the paper in place of a layer (and 1 when it fills everything), and (a
    /// group) 1 to keep it where its mask isn't and 1 when it has a mask.
    opacity: [f32; 4],
    /// The map back from the canvas into the layer's pixels (a, b, c, d) and (e, f, moved,
    /// nearest).
    back: [f32; 4],
    back_move: [f32; 4],
    /// The composite's corner on the canvas, and the page's width and height.
    area: [f32; 4],
    /// The blend mode's number.
    mode: [f32; 4],
}

/// The parameters' map back for `transform`: none (unmoved), or its inverse and whether to take
/// the nearest pixel (always with `nearest`, else when scaled up past [`NEAREST_ABOVE`]).
fn back_params(transform: [f32; 6], nearest: bool) -> ([f32; 4], [f32; 4]) {
    let [a, b, c, d, e, f] = transform;
    let close = |x: f32, y: f32| (x - y).abs() < 1e-6;
    let unmoved = close(a, 1.0) && close(b, 0.0) && close(c, 0.0) && close(d, 1.0) && e.abs() < 1e-4 && f.abs() < 1e-4;
    let det = a * d - b * c;
    if unmoved || !transform.iter().all(|v| v.is_finite()) {
        return ([1.0, 0.0, 0.0, 1.0], [0.0; 4]);
    }
    if det.abs() < 1e-12 {
        // folded away: nothing of it shows
        return ([0.0; 4], [-1.0e9, -1.0e9, 1.0, 1.0]);
    }
    let inv = 1.0 / det;
    let (ia, ib, ic, id) = (d * inv, -b * inv, -c * inv, a * inv);
    let (ie, iff) = (-(ia * e + ic * f), -(ib * e + id * f));
    let nearest = if nearest || det.abs().sqrt() > NEAREST_ABOVE { 1.0 } else { 0.0 };
    ([ia, ib, ic, id], [ie, iff, 1.0, nearest])
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DisplayParams {
    m: [f32; 4],
    /// The view's move, and the composite's corner on the canvas.
    t: [f32; 4],
    /// The composite's width and height, and how far across its texture they reach.
    size: [f32; 4],
    screen: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HatchParams {
    back: [f32; 4],
    back_t: [f32; 4],
    size: [f32; 4],
    screen: [f32; 4],
    surround: [f32; 4],
    mask: [f32; 4],
    mask_t: [f32; 4],
}

/// The inverse of map `[a, b, c, d, e, f]`, none when it folds the plane flat.
fn inverse(m: [f32; 6]) -> Option<[f32; 6]> {
    let [a, b, c, d, e, f] = m;
    let det = a * d - b * c;
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let k = 1.0 / det;
    let (ia, ib, ic, id) = (d * k, -b * k, -c * k, a * k);
    Some([ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)])
}

/// Each layer's parameters sit this far apart in their buffer (the dynamic offset's alignment).
const PARAMS_STRIDE: u64 = 256;

struct LayerTex {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    /// Each tile's version as sent (0: clear).
    versions: Vec<u64>,
    /// The render that last drew it.
    used: u64,
}

/// A texture the size of the canvas's, to lay a group or its mask in, or a copy of a target under a
/// blend mode.
struct Scratch {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// A frame's items with their parameters' slots: a layer (its picture's id and mode), or a group at
/// a depth (a masked group's base and whether that shows, its members) and its mode.
enum Planned {
    Layer {
        slot: usize,
        id: u64,
        blend: BlendMode,
    },
    Group {
        slot: usize,
        depth: usize,
        base: Option<Vec<Planned>>,
        show_base: bool,
        members: Vec<Planned>,
        blend: BlendMode,
    },
}

fn mode_param(blend: BlendMode) -> [f32; 4] {
    [blend.raw() as f32, 0.0, 0.0, 0.0]
}

fn tint_param(tint: Option<[f32; 3]>) -> [f32; 4] {
    tint.map_or([0.0; 4], |[r, g, b]| [r, g, b, 1.0])
}

fn opacity_param(o: f32) -> f32 {
    if o.is_finite() { o.clamp(0.0, 1.0) } else { 0.0 }
}

/// Gives `items` (in groups `depth` deep) their parameters, in order after those in `params`.
fn plan(items: &[FrameItem<'_>], depth: usize, area: [f32; 4], params: &mut Vec<LayerParams>) -> Vec<Planned> {
    let (still, still_move) = back_params(UNMOVED, false);
    items
        .iter()
        .map(|item| match item {
            Layered::One(layer) => {
                let (back, back_move) = back_params(layer.transform, layer.nearest);
                params.push(LayerParams {
                    tint: tint_param(layer.tint),
                    opacity: [opacity_param(layer.opacity), 0.0, 0.0, 0.0],
                    back,
                    back_move,
                    area,
                    mode: mode_param(layer.blend),
                });
                Planned::Layer { slot: params.len() - 1, id: layer.id, blend: layer.blend }
            }
            Layered::Masked { base, show_base, inverted, members, blend } => {
                let inverted = if *inverted { 1.0 } else { 0.0 };
                params.push(LayerParams {
                    tint: [0.0; 4],
                    opacity: [1.0, 0.0, inverted, 1.0],
                    back: still,
                    back_move: still_move,
                    area,
                    mode: mode_param(*blend),
                });
                let slot = params.len() - 1;
                let base = plan(base, depth + 1, area, params);
                let members = plan(members, depth + 1, area, params);
                Planned::Group { slot, depth, base: Some(base), show_base: *show_base, members, blend: *blend }
            }
            Layered::Group { items, opacity, blend, tint } => {
                params.push(LayerParams {
                    tint: tint_param(*tint),
                    opacity: [opacity_param(*opacity), 0.0, 0.0, 0.0],
                    back: still,
                    back_move: still_move,
                    area,
                    mode: mode_param(*blend),
                });
                let slot = params.len() - 1;
                let members = plan(items, depth + 1, area, params);
                Planned::Group { slot, depth, base: None, show_base: false, members, blend: *blend }
            }
        })
        .collect()
}

/// How many groups deep `items` go.
fn depth_of(items: &[Planned]) -> usize {
    items
        .iter()
        .map(|p| match p {
            Planned::Layer { .. } => 0,
            Planned::Group { base, members, .. } => 1 + base.as_deref().map_or(0, depth_of).max(depth_of(members)),
        })
        .max()
        .unwrap_or(0)
}

/// Whether anything in `items` is laid with a mode other than Normal.
fn blends(items: &[Planned]) -> bool {
    items.iter().any(|p| match p {
        Planned::Layer { blend, .. } => *blend != BlendMode::Normal,
        Planned::Group { base, members, blend, .. } => {
            *blend != BlendMode::Normal || base.as_deref().is_some_and(blends) || blends(members)
        }
    })
}

/// A target being drawn into: its texture (to copy from) and its view.
#[derive(Clone, Copy)]
struct Target<'t> {
    texture: &'t wgpu::Texture,
    view: &'t wgpu::TextureView,
}

/// What a pass draws: a slot laid over (a layer, a group's composite) or written in place (blended,
/// a base made opaque), and through which pipeline.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Draw {
    Layer,
    LayerBlend,
    Group,
    GroupBlend,
    Opaque,
}

/// The bindings of a frame's slots, and of the passes making shown bases opaque (by their group's
/// slot).
struct Binds {
    slots: Vec<Option<wgpu::BindGroup>>,
    opaque: HashMap<usize, wgpu::BindGroup>,
}

struct CanvasTex {
    texture: wgpu::Texture,
    /// The texture's size: at least the area's.
    size: (u32, u32),
    /// The part of the plane it holds, from its top left corner.
    area: Area,
    /// The page's size.
    page: (u32, u32),
    /// One view per mip level, and one of them all.
    levels: Vec<wgpu::TextureView>,
    all: wgpu::TextureView,
}

/// Draws frames of one canvas into targets of one format.
pub struct Renderer {
    format: wgpu::TextureFormat,
    layer_pipeline: wgpu::RenderPipeline,
    layer_blend_pipeline: wgpu::RenderPipeline,
    group_pipeline: wgpu::RenderPipeline,
    group_blend_pipeline: wgpu::RenderPipeline,
    opaque_pipeline: wgpu::RenderPipeline,
    layer_bgl: wgpu::BindGroupLayout,
    layer_params: wgpu::Buffer,
    params_capacity: u64,
    down_pipeline: wgpu::RenderPipeline,
    down_bgl: wgpu::BindGroupLayout,
    display_pipeline: wgpu::RenderPipeline,
    display_bgl: wgpu::BindGroupLayout,
    display_params: wgpu::Buffer,
    hatch_pipeline: wgpu::RenderPipeline,
    hatch_bgl: wgpu::BindGroupLayout,
    hatch_params: wgpu::Buffer,
    grid_pipeline: wgpu::RenderPipeline,
    grid_bgl: wgpu::BindGroupLayout,
    grid_params: wgpu::Buffer,
    /// The background grid drawn round the canvas, if it shows.
    grid: Option<BackgroundGrid>,
    sampler: wgpu::Sampler,
    /// Bound in place of a picture where none is read (the paper).
    blank: wgpu::TextureView,
    canvas: Option<CanvasTex>,
    /// Two a level of groups: the group's, then its mask's.
    scratch: Vec<Scratch>,
    /// A copy of the target under a layer or group with a blend mode.
    backdrop: Option<Scratch>,
    composed: Option<u64>,
    layers: HashMap<u64, LayerTex>,
    renders: u64,
    /// A run of tiles laid side by side to be sent as one write (kept between writes).
    strip: Vec<u8>,
    /// The texture writes the last render sent.
    writes: usize,
}

const PREMULTIPLIED_OVER: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages, dynamic: bool, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: NonZeroU64::new(size),
        },
        count: None,
    }
}

fn pipeline(
    device: &wgpu::Device,
    label: &str,
    source: &str,
    bgl: &wgpu::BindGroupLayout,
    (vs, fs): (&str, &str),
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    topology: wgpu::PrimitiveTopology,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(bgl)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some(vs),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState { topology, ..Default::default() },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Begins a pass drawing into `view`.
fn begin<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

static ZEROS: [u8; TILE_BYTES] = [0; TILE_BYTES];

impl Renderer {
    /// A renderer drawing into targets of `format`.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Renderer {
        let frag = wgpu::ShaderStages::FRAGMENT;
        let layer_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("layer"),
            entries: &[
                texture_entry(0),
                uniform_entry(1, frag, true, size_of::<LayerParams>() as u64),
                texture_entry(2),
                texture_entry(3),
            ],
        });
        let down_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("down"),
            entries: &[texture_entry(0)],
        });
        let display_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("display"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: frag,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform_entry(2, wgpu::ShaderStages::VERTEX, false, size_of::<DisplayParams>() as u64),
            ],
        });
        let hatch_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hatch"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: frag,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(2),
                uniform_entry(3, frag, false, size_of::<HatchParams>() as u64),
            ],
        });
        let list = wgpu::PrimitiveTopology::TriangleList;
        let layer_source = concat!(include_str!("shaders/blend.wgsl"), include_str!("shaders/layer.wgsl"));
        let group_source = concat!(include_str!("shaders/blend.wgsl"), include_str!("shaders/group.wgsl"));
        let canvas_pipeline = |label, source, entry, blend| {
            pipeline(device, label, source, &layer_bgl, ("vs_full", entry), CANVAS_FORMAT, blend, list)
        };
        let layer_pipeline = canvas_pipeline("layer", layer_source, "fs_layer", Some(PREMULTIPLIED_OVER));
        let layer_blend_pipeline = canvas_pipeline("layer blend", layer_source, "fs_layer_blend", None);
        let group_pipeline = canvas_pipeline("group", group_source, "fs_group", Some(PREMULTIPLIED_OVER));
        let group_blend_pipeline = canvas_pipeline("group blend", group_source, "fs_group_blend", None);
        let opaque_pipeline = canvas_pipeline("opaque base", group_source, "fs_opaque", None);
        let down_pipeline = pipeline(
            device,
            "down",
            include_str!("shaders/down.wgsl"),
            &down_bgl,
            ("vs_full", "fs_down"),
            CANVAS_FORMAT,
            None,
            list,
        );
        let display_pipeline = pipeline(
            device,
            "display",
            include_str!("shaders/display.wgsl"),
            &display_bgl,
            ("vs_display", "fs_display"),
            format,
            Some(PREMULTIPLIED_OVER),
            wgpu::PrimitiveTopology::TriangleStrip,
        );
        let hatch_pipeline = pipeline(
            device,
            "hatch",
            include_str!("shaders/hatch.wgsl"),
            &hatch_bgl,
            ("vs_full", "fs_hatch"),
            format,
            Some(PREMULTIPLIED_OVER),
            list,
        );
        let hatch_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hatch"),
            size: size_of::<HatchParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let grid_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grid"),
            entries: &[uniform_entry(0, frag, false, size_of::<GridParams>() as u64)],
        });
        let grid_pipeline = pipeline(
            device,
            "grid",
            include_str!("shaders/grid.wgsl"),
            &grid_bgl,
            ("vs_full", "fs_grid"),
            format,
            None,
            list,
        );
        let grid_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grid"),
            size: size_of::<GridParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let params_capacity = 16;
        let layer_params = params_buffer(device, params_capacity);
        let display_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("display"),
            size: size_of::<DisplayParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("canvas"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let blank = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("blank"),
                size: extent(1, 1),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: CANVAS_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        Renderer {
            format,
            layer_pipeline,
            layer_blend_pipeline,
            group_pipeline,
            group_blend_pipeline,
            opaque_pipeline,
            layer_bgl,
            layer_params,
            params_capacity,
            down_pipeline,
            down_bgl,
            display_pipeline,
            display_bgl,
            display_params,
            hatch_pipeline,
            hatch_bgl,
            hatch_params,
            grid_pipeline,
            grid_bgl,
            grid_params,
            grid: None,
            sampler,
            blank,
            canvas: None,
            scratch: Vec::new(),
            backdrop: None,
            composed: None,
            layers: HashMap::new(),
            renders: 0,
            strip: Vec::new(),
            writes: 0,
        }
    }

    /// The format of the targets it draws into.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// How many layer textures it keeps.
    pub fn kept_layers(&self) -> usize {
        self.layers.len()
    }

    /// Forgets the composite, so the next render makes it again.
    pub fn invalidate(&mut self) {
        self.composed = None;
    }

    /// The background grid round the canvas from the next frame on (none: the plain surround).
    pub fn set_background_grid(&mut self, grid: Option<BackgroundGrid>) {
        self.grid = grid;
    }

    /// Draws `frame` into `target` (`target_size` pixels) through `view`, over `surround` (the
    /// target's colour around the canvas, as the target encodes it). The commands are returned to
    /// be submitted before anything drawn over them.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame<'_>,
        target: &wgpu::TextureView,
        target_size: (u32, u32),
        view: ViewMap,
        surround: [f32; 4],
    ) -> wgpu::CommandBuffer {
        self.renders += 1;
        self.writes = 0;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("canvas") });
        let max_side = device.limits().max_texture_dimension_2d;
        let area = composite_area(frame, view, target_size, max_side);
        // an infinite paper takes the place of the surround and the grid round the canvas
        let (surround, grid) = match frame.paper {
            Some([r, g, b]) if frame.paper_infinite => ([r, g, b, 1.0], false),
            _ => (surround, true),
        };
        let page = (frame.canvas.0.clamp(1, max_side), frame.canvas.1.clamp(1, max_side));
        let wanted = texture_size(area, page, max_side);
        let fits = |c: &CanvasTex| {
            c.size.0 >= area.width
                && c.size.1 >= area.height
                && c.size.0 <= wanted.0 + 512
                && c.size.1 <= wanted.1 + 512
        };
        if self.canvas.as_ref().is_none_or(|c| !fits(c)) {
            self.canvas = Some(canvas_texture(device, wanted, area, page));
            self.composed = None;
        }
        if let Some(c) = self.canvas.as_mut()
            && (c.area, c.page) != (area, page)
        {
            (c.area, c.page) = (area, page);
            self.composed = None;
        }
        let mut uploaded = false;
        for layer in frame.leaves() {
            uploaded |= self.sync_layer(device, queue, layer.id, layer.pixels);
        }
        if let Some(sel) = frame.selection {
            self.sync_layer(device, queue, sel.id, sel.pixels);
        }
        self.evict();
        if uploaded || self.composed != Some(frame.revision) {
            self.compose(device, queue, &mut encoder, frame);
            self.composed = Some(frame.revision);
        }
        self.display(device, queue, &mut encoder, target, target_size, view, surround, grid);
        if let Some(sel) = frame.selection {
            self.hatch(device, queue, &mut encoder, target, target_size, view, surround, sel);
        }
        encoder.finish()
    }

    /// Brings the texture of picture `id` up to date with `pixels`; true when anything was sent.
    fn sync_layer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64, pixels: &Raster) -> bool {
        let size = (pixels.width(), pixels.height());
        let (cols, rows) = pixels.grid();
        let renders = self.renders;
        let tex = match self.layers.get_mut(&id) {
            Some(t) if t.size == size => t,
            _ => {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("layer"),
                    size: extent(size.0, size.1),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: CANVAS_FORMAT,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let versions = vec![0; (cols * rows) as usize];
                self.layers.entry(id).insert_entry(LayerTex { texture, view, size, versions, used: renders }).into_mut()
            }
        };
        tex.used = renders;
        let mut sent = false;
        let row_bytes = (TILE * 4) as usize;
        for ty in 0..rows {
            let y = ty * TILE;
            let mut tx = 0;
            while tx < cols {
                // a run of changed tiles along the row: one write for all of it
                let start = tx;
                while tx < cols {
                    let Some(kept) = tex.versions.get_mut((ty * cols + tx) as usize) else { break };
                    let version = pixels.tile_version(tx, ty);
                    if *kept == version {
                        break;
                    }
                    *kept = version;
                    tx += 1;
                }
                if tx == start {
                    tx += 1;
                    continue;
                }
                sent = true;
                let run = (tx - start) as usize;
                let tile = |t: u32| pixels.tile(t, ty).map_or(&ZEROS[..], |t| &t.px[..]);
                let data: &[u8] = if run == 1 {
                    tile(start)
                } else {
                    // the run's rows side by side: row r of each tile, then row r + 1
                    self.strip.clear();
                    self.strip.reserve(run * TILE_BYTES);
                    for r in 0..TILE as usize {
                        for t in start..tx {
                            let px = tile(t);
                            let row = px.get(r * row_bytes..(r + 1) * row_bytes).or_else(|| ZEROS.get(..row_bytes));
                            self.strip.extend_from_slice(row.unwrap_or(&[]));
                        }
                    }
                    &self.strip
                };
                let x = start * TILE;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &tex.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(TILE * 4 * run as u32),
                        rows_per_image: Some(TILE),
                    },
                    extent((TILE * run as u32).min(size.0 - x), TILE.min(size.1 - y)),
                );
                self.writes += 1;
            }
        }
        sent
    }

    /// How many texture writes the last render sent (each run of changed tiles along a row is one).
    pub fn writes(&self) -> usize {
        self.writes
    }

    /// Lets go of the least recently drawn layer textures past the budget (never this render's).
    fn evict(&mut self) {
        let bytes = |t: &LayerTex| u64::from(t.size.0) * u64::from(t.size.1) * 4;
        let mut total: u64 = self.layers.values().map(bytes).sum();
        while total > LAYER_BUDGET {
            let oldest = self.layers.iter().filter(|(_, t)| t.used < self.renders).min_by_key(|(_, t)| t.used);
            let Some((&id, t)) = oldest else { break };
            total -= bytes(t);
            self.layers.remove(&id);
        }
    }

    fn compose(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame<'_>,
    ) {
        let Some((area, size)) = self
            .canvas
            .as_ref()
            .map(|c| ([c.area.x as f32, c.area.y as f32, c.page.0 as f32, c.page.1 as f32], c.size))
        else {
            return;
        };
        // the paper in slot 0, then each layer and masked group in order
        let (back, back_move) = back_params(UNMOVED, false);
        let tint = frame.paper.map_or([0.0; 4], |[r, g, b]| [r, g, b, 1.0]);
        let everywhere = if frame.paper_infinite { 1.0 } else { 0.0 };
        let mut params =
            vec![LayerParams { tint, opacity: [1.0, 1.0, everywhere, 0.0], back, back_move, area, mode: [0.0; 4] }];
        let planned = plan(&frame.layers, 0, area, &mut params);
        let count = params.len() as u64;
        if count > self.params_capacity {
            self.params_capacity = count.next_power_of_two();
            self.layer_params = params_buffer(device, self.params_capacity);
        }
        let mut bytes = vec![0u8; (PARAMS_STRIDE * count) as usize];
        for (slot, p) in params.iter().enumerate() {
            let at = slot * PARAMS_STRIDE as usize;
            if let Some(s) = bytes.get_mut(at..at + size_of::<LayerParams>()) {
                s.copy_from_slice(bytemuck::bytes_of(p));
            }
        }
        queue.write_buffer(&self.layer_params, 0, &bytes);
        // two scratch textures a level of groups, the canvas's size
        let wanted = 2 * depth_of(&planned);
        if self.scratch.first().is_some_and(|s| (s.texture.width(), s.texture.height()) != size) {
            self.scratch.clear();
        }
        self.scratch.truncate(wanted);
        while self.scratch.len() < wanted {
            self.scratch.push(scratch_texture(device, size, false));
        }
        // the copy under a blend mode
        if !blends(&planned) || self.backdrop.as_ref().is_some_and(|b| (b.texture.width(), b.texture.height()) != size)
        {
            self.backdrop = None;
        }
        if blends(&planned) && self.backdrop.is_none() {
            self.backdrop = Some(scratch_texture(device, size, true));
        }
        let backdrop = self.backdrop.as_ref().map_or(&self.blank, |b| &b.view);
        let bind = |view: &wgpu::TextureView, mask: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("layer"),
                layout: &self.layer_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.layer_params,
                            offset: 0,
                            size: NonZeroU64::new(size_of::<LayerParams>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(mask) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(backdrop) },
                ],
            })
        };
        let mut binds = Binds { slots: (0..count).map(|_| None).collect(), opaque: HashMap::new() };
        if let Some(b) = binds.slots.first_mut() {
            *b = frame.paper.map(|_| bind(&self.blank, &self.blank));
        }
        self.bind_all(&planned, &mut binds, &bind);
        let Some(canvas) = self.canvas.as_ref() else { return };
        if let Some(level0) = canvas.levels.first() {
            let target = Target { texture: &canvas.texture, view: level0 };
            self.draw_list(encoder, &planned, &binds, target, true, Some(0));
        }
        // the smaller copies, each from the one before
        for pair in canvas.levels.windows(2) {
            let [from, to] = pair else { continue };
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("down"),
                layout: &self.down_bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(from) }],
            });
            let mut pass = begin(encoder, "down", to, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(&self.down_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Makes the bindings of each of `items`: a layer's picture, or a group's scratch textures (and,
    /// for a shown base, the one making it opaque).
    fn bind_all(
        &self,
        items: &[Planned],
        binds: &mut Binds,
        bind: &impl Fn(&wgpu::TextureView, &wgpu::TextureView) -> wgpu::BindGroup,
    ) {
        for item in items {
            match item {
                Planned::Layer { slot, id, .. } => {
                    if let (Some(b), Some(tex)) = (binds.slots.get_mut(*slot), self.layers.get(id)) {
                        *b = Some(bind(&tex.view, &self.blank));
                    }
                }
                Planned::Group { slot, depth, base, show_base, members, .. } => {
                    if let (Some(b), Some(group), Some(mask)) =
                        (binds.slots.get_mut(*slot), self.scratch.get(2 * depth), self.scratch.get(2 * depth + 1))
                    {
                        *b = Some(bind(&group.view, &mask.view));
                        if *show_base {
                            binds.opaque.insert(*slot, bind(&mask.view, &self.blank));
                        }
                    }
                    if let Some(base) = base {
                        self.bind_all(base, binds, bind);
                    }
                    self.bind_all(members, binds, bind);
                }
            }
        }
    }

    /// Draws `items` into `target` (cleared first with `clear`), after slot `first` (the paper):
    /// each group laid together in its level's scratch texture (a masked group's base alone in the
    /// other) and then laid on; anything with a blend mode laid onto a copy of the target.
    fn draw_list(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        items: &[Planned],
        binds: &Binds,
        target: Target<'_>,
        clear: bool,
        first: Option<usize>,
    ) {
        let mut pending: Vec<(usize, Draw)> = first.into_iter().map(|slot| (slot, Draw::Layer)).collect();
        let mut cleared = !clear;
        for item in items {
            match item {
                Planned::Layer { slot, blend, .. } if *blend == BlendMode::Normal => pending.push((*slot, Draw::Layer)),
                Planned::Layer { slot, .. } => {
                    self.flush(encoder, &mut pending, binds, target, &mut cleared);
                    self.copy_backdrop(encoder, target);
                    pending.push((*slot, Draw::LayerBlend));
                    self.flush(encoder, &mut pending, binds, target, &mut cleared);
                }
                Planned::Group { slot, depth, base, show_base, members, blend } => {
                    self.flush(encoder, &mut pending, binds, target, &mut cleared);
                    if let (Some(group), Some(mask)) = (self.scratch.get(2 * depth), self.scratch.get(2 * depth + 1)) {
                        let group = Target { texture: &group.texture, view: &group.view };
                        let mask = Target { texture: &mask.texture, view: &mask.view };
                        let mut group_clear = true;
                        if let Some(base) = base {
                            self.draw_list(encoder, base, binds, mask, true, None);
                            if *show_base {
                                // the base's colours, opaque, under its run
                                let mut opaque = vec![(*slot, Draw::Opaque)];
                                let mut fresh = false;
                                self.flush(encoder, &mut opaque, binds, group, &mut fresh);
                                group_clear = false;
                            }
                        }
                        self.draw_list(encoder, members, binds, group, group_clear, None);
                    }
                    if *blend == BlendMode::Normal {
                        pending.push((*slot, Draw::Group));
                    } else {
                        self.copy_backdrop(encoder, target);
                        pending.push((*slot, Draw::GroupBlend));
                        self.flush(encoder, &mut pending, binds, target, &mut cleared);
                    }
                }
            }
        }
        self.flush(encoder, &mut pending, binds, target, &mut cleared);
    }

    /// Copies `target` as it is now into the backdrop, for what is laid on it with a blend mode.
    fn copy_backdrop(&self, encoder: &mut wgpu::CommandEncoder, target: Target<'_>) {
        let Some(backdrop) = self.backdrop.as_ref() else { return };
        let (w, h) = (backdrop.texture.width(), backdrop.texture.height());
        if (target.texture.width(), target.texture.height()) != (w, h) {
            return;
        }
        let at = |texture| wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        };
        encoder.copy_texture_to_texture(at(target.texture), at(&backdrop.texture), extent(w, h));
    }

    /// Draws the slots waiting into `target` in one pass, clearing it first if it isn't yet.
    fn flush(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pending: &mut Vec<(usize, Draw)>,
        binds: &Binds,
        target: Target<'_>,
        cleared: &mut bool,
    ) {
        if *cleared && pending.is_empty() {
            return;
        }
        let load = if *cleared { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) };
        let mut pass = begin(encoder, "compose", target.view, load);
        for (slot, draw) in pending.drain(..) {
            let bind = match draw {
                Draw::Opaque => binds.opaque.get(&slot),
                _ => binds.slots.get(slot).and_then(Option::as_ref),
            };
            let Some(bind) = bind else { continue };
            pass.set_pipeline(match draw {
                Draw::Layer => &self.layer_pipeline,
                Draw::LayerBlend => &self.layer_blend_pipeline,
                Draw::Group => &self.group_pipeline,
                Draw::GroupBlend => &self.group_blend_pipeline,
                Draw::Opaque => &self.opaque_pipeline,
            });
            pass.set_bind_group(0, bind, &[(slot as u64 * PARAMS_STRIDE) as u32]);
            pass.draw(0..3, 0..1);
        }
        *cleared = true;
    }

    fn display(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        target_size: (u32, u32),
        view: ViewMap,
        surround: [f32; 4],
        with_grid: bool,
    ) {
        let [r, g, b, a] = surround.map(f64::from);
        let mut pass = begin(encoder, "display", target, wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }));
        if let Some(grid) = self.grid.filter(|g| with_grid && g.period.is_finite() && g.period >= 1.0) {
            let p = GridParams { lines: [grid.period, grid.width.max(0.0), 0.0, 0.0], colour: grid.colour };
            queue.write_buffer(&self.grid_params, 0, bytemuck::bytes_of(&p));
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("grid"),
                layout: &self.grid_bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: self.grid_params.as_entire_binding() }],
            });
            pass.set_pipeline(&self.grid_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        let Some(canvas) = self.canvas.as_ref() else { return };
        if !view.iter().all(|v| v.is_finite()) {
            return;
        }
        let [va, vb, vc, vd, ve, vf] = view;
        let a = canvas.area;
        let (w, h) = (a.width as f32, a.height as f32);
        let p = DisplayParams {
            m: [va, vb, vc, vd],
            t: [ve, vf, a.x as f32, a.y as f32],
            size: [w, h, w / canvas.size.0.max(1) as f32, h / canvas.size.1.max(1) as f32],
            screen: [target_size.0.max(1) as f32, target_size.1.max(1) as f32, 0.0, 0.0],
        };
        queue.write_buffer(&self.display_params, 0, bytemuck::bytes_of(&p));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("display"),
            layout: &self.display_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&canvas.all) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: self.display_params.as_entire_binding() },
            ],
        });
        pass.set_pipeline(&self.display_pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..4, 0..1);
    }

    /// Hatches the screen outside the selection `sel`, over what `display` drew.
    fn hatch(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        target_size: (u32, u32),
        view: ViewMap,
        surround: [f32; 4],
        sel: FrameSelection<'_>,
    ) {
        let (Some(canvas), Some(mask)) = (self.canvas.as_ref(), self.layers.get(&sel.id)) else { return };
        let (Some(back), Some(into_mask)) = (inverse(view), inverse(sel.transform)) else { return };
        let a = canvas.area;
        let (w, h) = (a.width as f32, a.height as f32);
        let strength = if sel.strength.is_finite() { sel.strength.clamp(0.0, 1.0) } else { 1.0 };
        let p = HatchParams {
            back: [back[0], back[1], back[2], back[3]],
            back_t: [back[4], back[5], a.x as f32, a.y as f32],
            size: [w, h, w / canvas.size.0.max(1) as f32, h / canvas.size.1.max(1) as f32],
            screen: [target_size.0.max(1) as f32, target_size.1.max(1) as f32, sel.time, strength],
            surround,
            mask: [into_mask[0], into_mask[1], into_mask[2], into_mask[3]],
            mask_t: [into_mask[4], into_mask[5], 0.0, 0.0],
        };
        queue.write_buffer(&self.hatch_params, 0, bytemuck::bytes_of(&p));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hatch"),
            layout: &self.hatch_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&canvas.all) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&mask.view) },
                wgpu::BindGroupEntry { binding: 3, resource: self.hatch_params.as_entire_binding() },
            ],
        });
        let mut pass = begin(encoder, "hatch", target, wgpu::LoadOp::Load);
        pass.set_pipeline(&self.hatch_pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// The page's pixels in the composite (premultiplied, row by row), as the last render made it.
    pub fn read_canvas(&self, gpu: &Gpu) -> Result<Vec<u8>, String> {
        let canvas = self.canvas.as_ref().ok_or("nothing rendered yet")?;
        let origin = (canvas.area.x.unsigned_abs(), canvas.area.y.unsigned_abs());
        read_texture_rect(gpu, &canvas.texture, origin, canvas.page)
    }

    /// The whole composite (premultiplied, row by row) and the part of the plane it covers.
    pub fn read_composite(&self, gpu: &Gpu) -> Result<(Area, Vec<u8>), String> {
        let canvas = self.canvas.as_ref().ok_or("nothing rendered yet")?;
        let a = canvas.area;
        Ok((a, read_texture_rect(gpu, &canvas.texture, (0, 0), (a.width, a.height))?))
    }
}

/// The size of the composite's texture for `area`: the page's own when it is only the page, else
/// the area's rounded up (so small changes keep the texture).
fn texture_size(area: Area, page: (u32, u32), max_side: u32) -> (u32, u32) {
    if (area.x, area.y, area.width, area.height) == (0, 0, page.0, page.1) {
        return page;
    }
    let up = |v: u32| v.div_ceil(256).saturating_mul(256).min(max_side.max(v));
    (up(area.width), up(area.height))
}

fn params_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("layer params"),
        size: PARAMS_STRIDE * capacity.max(1),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// A texture the canvas's size: to draw a group into (and copy from), or (`backdrop`) to copy into.
fn scratch_texture(device: &wgpu::Device, size: (u32, u32), backdrop: bool) -> Scratch {
    let usage = if backdrop {
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST
    } else {
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(if backdrop { "backdrop" } else { "group" }),
        size: extent(size.0, size.1),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: CANVAS_FORMAT,
        usage,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Scratch { texture, view }
}

fn canvas_texture(device: &wgpu::Device, size: (u32, u32), area: Area, page: (u32, u32)) -> CanvasTex {
    let mips = size.0.max(size.1).max(1).ilog2() + 1;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("canvas"),
        size: extent(size.0, size.1),
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: CANVAS_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let levels = (0..mips)
        .map(|level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("canvas level"),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        })
        .collect();
    let all = texture.create_view(&wgpu::TextureViewDescriptor::default());
    CanvasTex { texture, size, area, page, levels, all }
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 }
}

/// Reads a texture's first level back: 4 bytes a pixel, rows top to bottom without padding.
pub fn read_texture(gpu: &Gpu, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<u8>, String> {
    read_texture_rect(gpu, texture, (0, 0), (width, height))
}

/// Reads `size` pixels of a texture's first level from `origin`, as [`read_texture`] does: in bands
/// of rows within [`READBACK_BAND`] and the device's `max_buffer_size`, each waited for in slices
/// (see [`wait_for`]).
pub fn read_texture_rect(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    origin: (u32, u32),
    size: (u32, u32),
) -> Result<Vec<u8>, String> {
    let band = READBACK_BAND.min(gpu.device.limits().max_buffer_size);
    read_texture_in_bands(gpu, texture, origin, size, band).map(|(px, _)| px)
}

/// [`read_texture_rect`] with each band's buffer at most `band` bytes: the pixels, and how many
/// bands they were read in. Refused when one row is more than a band holds, and when the GPU
/// doesn't finish (lost, or past [`WAIT_LONGEST`]).
pub fn read_texture_in_bands(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    origin: (u32, u32),
    (width, height): (u32, u32),
    band: u64,
) -> Result<(Vec<u8>, u32), String> {
    let row = width as usize * 4;
    let padded = row.div_ceil(256) * 256;
    let rows = (band / padded.max(1) as u64).min(u64::from(height.max(1))) as u32;
    if rows == 0 {
        return Err(format!("a row of {width} pixels needs more than a readback of {band} bytes holds"));
    }
    let mut out = Vec::with_capacity(row * height as usize);
    let mut bands = 0;
    let mut y = 0;
    while y < height {
        let h = rows.min(height - y);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (padded * h as usize) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: origin.0, y: origin.1 + y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded as u32),
                    rows_per_image: Some(h),
                },
            },
            extent(width, h),
        );
        let done = gpu.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        wait_for(&gpu.device, done, WAIT_LONGEST, || gpu.watch.is_lost())?;
        rx.recv_timeout(WAIT_SLICE).map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let view = buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        for chunk in view.chunks(padded.max(1)) {
            out.extend_from_slice(chunk.get(..row).unwrap_or(chunk));
        }
        drop(view);
        buffer.unmap();
        bands += 1;
        y += h;
    }
    Ok((out, bands))
}

/// Waits for the GPU to finish submission `done`, [`WAIT_SLICE`] at a time, looking between slices
/// whether the device was `lost`; gives up past `longest` or when it was. A device lost in the
/// middle of a wait (which wgpu may answer with a panic) is an error, never a panic. How many
/// slices it took.
pub fn wait_for(
    device: &wgpu::Device,
    done: wgpu::SubmissionIndex,
    longest: std::time::Duration,
    lost: impl Fn() -> bool,
) -> Result<u32, String> {
    let started = std::time::Instant::now();
    let mut slices = 0;
    loop {
        slices += 1;
        let poll = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            device.poll(wgpu::PollType::Wait { submission_index: Some(done.clone()), timeout: Some(WAIT_SLICE) })
        }));
        match poll {
            Ok(Ok(_)) => return Ok(slices),
            Ok(Err(wgpu::PollError::Timeout)) => {}
            Ok(Err(e)) => return Err(e.to_string()),
            Err(_) => return Err("the GPU device was lost while it was waited for".into()),
        }
        if lost() {
            return Err("the GPU device was lost".into());
        }
        if started.elapsed() >= longest {
            return Err(format!("the GPU didn't finish within {} ms", longest.as_millis()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn painted(w: u32, h: u32, x: u32, y: u32) -> Raster {
        let mut r = Raster::new(w, h);
        if let Some(t) = r.tile_mut(x / TILE, y / TILE) {
            t.px[0..4].copy_from_slice(&[0, 0, 0, 255]);
        }
        r
    }

    fn frame<'a>(canvas: (u32, u32), layers: &[(&'a Raster, [f32; 6])]) -> Frame<'a> {
        Frame {
            canvas,
            paper: Some([1.0; 3]),
            paper_infinite: false,
            layers: layers
                .iter()
                .enumerate()
                .map(|(i, &(pixels, transform))| {
                    Layered::One(FrameLayer {
                        id: i as u64,
                        pixels,
                        opacity: 1.0,
                        tint: None,
                        transform,
                        nearest: false,
                        blend: BlendMode::Normal,
                    })
                })
                .collect(),
            selection: None,
            revision: 1,
        }
    }

    /// The whole page and plenty round it in a 1000 × 1000 target.
    const FAR: ViewMap = [0.1, 0.0, 0.0, 0.1, 400.0, 400.0];

    #[test]
    fn the_area_is_the_page_while_everything_stays_on_it() {
        let ink = painted(1000, 600, 500, 300);
        let f = frame((1000, 600), &[(&ink, UNMOVED), (&ink, [1.0, 0.0, 0.0, 1.0, 10.0, 0.0])]);
        assert_eq!(composite_area(&f, FAR, (1000, 1000), 8192), Area { x: 0, y: 0, width: 1000, height: 600 });
        // nothing painted reaches nowhere, however far it is moved
        let empty = Raster::new(1000, 600);
        let f = frame((1000, 600), &[(&empty, [1.0, 0.0, 0.0, 1.0, 5000.0, 0.0])]);
        assert_eq!(composite_area(&f, FAR, (1000, 1000), 8192), Area { x: 0, y: 0, width: 1000, height: 600 });
    }

    #[test]
    fn a_layer_moved_past_the_page_widens_the_area_by_its_painted_tiles() {
        // a dot in the tile at (0..64, 0..64), moved 100 left and 30 up
        let ink = painted(1000, 600, 0, 0);
        let f = frame((1000, 600), &[(&ink, [1.0, 0.0, 0.0, 1.0, -100.0, -30.0])]);
        assert_eq!(composite_area(&f, FAR, (1000, 1000), 8192), Area { x: -100, y: -30, width: 1100, height: 630 });
        // turned a quarter about the origin: x' = -y, y' = x; the tile lands at (-64..0, 0..64)
        let f = frame((1000, 600), &[(&ink, [0.0, 1.0, -1.0, 0.0, 0.0, 0.0])]);
        assert_eq!(composite_area(&f, FAR, (1000, 1000), 8192), Area { x: -64, y: 0, width: 1064, height: 600 });
    }

    #[test]
    fn the_area_reaches_no_further_than_a_page_beyond_or_the_view_shows() {
        let ink = painted(1000, 600, 999, 599);
        // moved far right and down: a page's size past the edges at most
        let f = frame((1000, 600), &[(&ink, [1.0, 0.0, 0.0, 1.0, 5000.0, 5000.0])]);
        assert_eq!(composite_area(&f, FAR, (1000, 1000), 8192), Area { x: 0, y: 0, width: 2000, height: 1200 });
        // a view showing only x up to (1000 - 400) / 0.1 = 6000, y up to 6000: so far, in steps
        let f = frame((1000, 600), &[(&ink, [1.0, 0.0, 0.0, 1.0, 300.0, 0.0])]);
        assert_eq!(composite_area(&f, FAR, (1000, 1000), 8192), Area { x: 0, y: 0, width: 1300, height: 600 });
        // zoomed in on the page's middle: what lies past the edge isn't shown, so not composited
        let close = [4.0, 0.0, 0.0, 4.0, -1500.0, -1000.0];
        assert_eq!(composite_area(&f, close, (1000, 1000), 8192), Area { x: 0, y: 0, width: 1000, height: 600 });
        // a view reaching 156 past the right edge takes the plane up to its next step, 1280
        let edge = [1.0, 0.0, 0.0, 1.0, -156.0, 0.0];
        assert_eq!(composite_area(&f, edge, (1000, 600), 8192), Area { x: 0, y: 0, width: 1280, height: 600 });
    }

    #[test]
    fn the_area_fits_the_largest_texture_sharing_the_room_between_its_sides() {
        let ink = Raster::new(1000, 600);
        let mut ink = ink;
        for (x, y) in [(0, 0), (999, 599)] {
            if let Some(t) = ink.tile_mut(x / TILE, y / TILE) {
                t.px[0..4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
        // scaled 3 times about the page's middle: reaching a page past each side
        let f = frame((1000, 600), &[(&ink, [3.0, 0.0, 0.0, 3.0, -1000.0, -600.0])]);
        assert_eq!(composite_area(&f, FAR, (1000, 1000), 8192), Area { x: -1000, y: -600, width: 3000, height: 1800 });
        assert_eq!(composite_area(&f, FAR, (1000, 1000), 2000), Area { x: -500, y: -600, width: 2000, height: 1800 });
    }

    /// As a tablet's log had it: a configure refused for the GPU not coming idle is tried again at
    /// once and takes as soon as one works; refused every time it gives up after a few tries, a few
    /// milliseconds in all (the next frame tries again); any other error isn't tried again.
    #[test]
    fn a_configure_refused_while_the_gpu_is_busy_is_tried_again_at_once() {
        let busy = "Validation Error\n\nCaused by:\n  In Surface::configure\n    Failed to wait for GPU to come \
                    idle before reconfiguring the Surface";
        let mut refused = 2;
        let started = std::time::Instant::now();
        let tried = configure_tries(|| {
            (refused > 0).then(|| {
                refused -= 1;
                busy.to_owned()
            })
        });
        assert_eq!(tried, Ok(3));
        let mut calls = 0;
        let given_up = configure_tries(|| {
            calls += 1;
            Some(busy.to_owned())
        });
        let took = started.elapsed();
        assert_eq!(given_up, Err((CONFIGURE_TRIES, busy.to_owned())));
        assert_eq!(calls, CONFIGURE_TRIES);
        println!("refused twice then configured, and refused {calls} times, in {} ms", took.as_millis());
        assert!(took < std::time::Duration::from_millis(200), "{took:?}");
        let mut calls = 0;
        let other = configure_tries(|| {
            calls += 1;
            Some("Requested format Rgba16Float is not in list of supported formats".to_owned())
        });
        assert!(matches!(other, Err((1, _))));
        assert_eq!(calls, 1);
        assert_eq!(configure_tries(|| None), Ok(1));
    }

    #[test]
    fn a_lost_device_is_made_again_at_once_then_less_and_less_often() {
        let ms: Vec<u128> = (0..8).map(|n| remake_after(n).as_millis()).collect();
        assert_eq!(ms, [0, 500, 1000, 2000, 4000, 5000, 5000, 5000]);
        assert_eq!(remake_after(u32::MAX).as_millis(), 5000);
    }

    #[test]
    fn the_texture_is_the_page_s_size_or_the_area_s_rounded_up() {
        assert_eq!(texture_size(Area { x: 0, y: 0, width: 1000, height: 600 }, (1000, 600), 8192), (1000, 600));
        assert_eq!(texture_size(Area { x: -10, y: 0, width: 1010, height: 600 }, (1000, 600), 8192), (1024, 768));
        assert_eq!(texture_size(Area { x: -10, y: 0, width: 1010, height: 600 }, (1000, 600), 1010), (1010, 768));
    }
}
