//! ToonCraft's animation and drawing engine: the document model, strokes and timing. No GPU and no
//! platform code: `tooncraft-gpu` draws what this crate describes, and `tooncraft-core` drives it.

pub mod applz4;
pub mod blending;
pub mod brush;
pub mod colour;
pub mod distort;
pub mod easing;
pub mod effects;
pub mod export;
pub mod fill;
pub mod flatten;
pub mod geom;
pub mod group_loop;
pub mod groups;
pub mod history;
pub mod keyframes;
pub mod layered;
pub mod lift;
pub mod mask;
pub mod moves;
pub mod onion;
pub mod paint;
pub mod palette;
pub mod playback;
pub mod project;
pub mod projfile;
pub mod raster;
pub mod selection;
pub mod smudge;
pub mod symbol;
pub mod texture;
pub mod thumbnail;
pub mod timeline;
pub mod transform;
pub mod vector;
pub mod view;
