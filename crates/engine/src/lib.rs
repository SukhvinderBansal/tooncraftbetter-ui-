//! ToonCraft's animation and drawing engine: the document model, strokes and timing. No GPU and no
//! platform code: `tooncraft-gpu` draws what this crate describes, and `tooncraft-core` drives it.

pub mod brush;
pub mod colour;
pub mod geom;
pub mod history;
pub mod onion;
pub mod paint;
pub mod playback;
pub mod project;
pub mod raster;
pub mod thumbnail;
pub mod timeline;
pub mod view;
