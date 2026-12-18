//! Alidian core: everything that does not need a browser.

pub mod agent;
pub mod analysis;
pub mod camera;
pub mod clip;
pub mod cloud;
pub mod color;
pub mod command;
pub mod command_docs;
pub mod crs;
pub mod annotate;
pub mod draw;
pub mod export;
pub mod frames;
pub mod gizmo;
pub mod glyph;
pub mod io;
pub mod keymap;
pub mod layout;
pub mod math;
pub mod measure;
pub mod nav;
pub mod octree;
pub mod panel;
pub mod pick;
pub mod ramp;
pub mod scene;
pub mod sequence;
pub mod session;
pub mod settings;
pub mod show;
pub mod synth;
pub mod tool;
pub mod toolbar;
pub mod ui;
pub mod views;
pub mod workflow;
pub mod workspace;
pub mod zip;

/// Version of the engine, shown in the page corner.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
