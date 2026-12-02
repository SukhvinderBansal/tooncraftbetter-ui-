//! The effects' blurs (the Gaussian Blur effect's and the drop shadow's) run on the GPU the canvas
//! draws with, where it can: the processor's pixels within a level, many times quicker on large
//! pictures (a row's keyed blur is made again on every frame it plays).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tooncraft_engine::effects::render::{Img, set_blurrer};
use tooncraft_gpu::Gpu;
use tooncraft_gpu::blur::Blur;

/// A blur the GPU refused was told to the log.
static TOLD: AtomicBool = AtomicBool::new(false);

/// The effects' blurs run on `gpu` from now on (on the processor when it has no compute shaders,
/// and for any blur it can't run).
pub fn blur_effects_on(gpu: &Gpu) {
    let Some(blur) = Blur::new(gpu) else {
        set_blurrer(None);
        log::info!("the effects' blurs on the processor (the GPU has no compute shaders)");
        return;
    };
    let blur = Arc::new(blur);
    set_blurrer(Some(Arc::new(move |img: &mut Img, weights: &[f32], times: u32| {
        match blur.run(&mut img.px, (img.w, img.h), weights, times) {
            Ok(()) => true,
            Err(e) => {
                if !TOLD.swap(true, Ordering::Relaxed) {
                    log::warn!("an effect's blur on the processor instead of the GPU: {e}");
                }
                false
            }
        }
    })));
}

/// The effects' blurs back on the processor (the GPU lost or gone).
pub fn blur_effects_off() {
    set_blurrer(None);
}
