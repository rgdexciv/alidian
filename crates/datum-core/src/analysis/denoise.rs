//! Denoising: points far from their neighbours become low noise (class 7).
//! Written in Task 3; until then it refuses.

use super::{Cloud, Outcome};

pub fn denoise(_cloud: &dyn Cloud, _k: usize, _sigma: f64, _radius: f64, _progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    Err("Denoising is not built yet.".into())
}
