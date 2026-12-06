//! motion_core — engine motion graphics: model, keyframe, efek, render, export.
//! Tidak bergantung pada UI/OS (kecuali `export::FfmpegSink`) sehingga bisa dikompilasi ke WASM.
pub mod animated;
pub mod easing;
pub mod effects;
pub mod engine;
pub mod export;
pub mod frame;
pub mod math;
pub mod model;
pub mod raster;
pub mod render;
