//! Datum core: everything that does not need a browser.

pub mod camera;
pub mod cloud;
pub mod io;
pub mod math;
pub mod octree;
pub mod scene;
pub mod session;
pub mod synth;

/// Version of the engine, shown in the page corner.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
