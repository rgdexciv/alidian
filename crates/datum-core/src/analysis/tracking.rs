//! Tracking in the session: its commands.

use super::Job;
use crate::session::Session;
use serde_json::Value;

impl Session {
    pub(crate) fn tracking_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "analysis.progress" => (|| {
                let zones: Vec<(String, Vec<[f64; 2]>)> = self.chosen_polygons(args)?.into_iter().take(100).map(|(name, ring)| (name, ring.iter().map(|p| [p[0], p[1]]).collect())).collect();
                let surface = self.named_grid(args)?;
                let label = self.grid_label(args);
                let tolerance = args.get("tolerance").and_then(Value::as_f64).unwrap_or(0.05);
                let scene = self.analysis_scene(args)?;
                self.analysis_queue(scene, Job::Progress { zones, tolerance, surface: Some(surface), label })?;
                self.touch("analysis");
                Ok(())
            })(),
            _ => return None,
        };
        Some(result)
    }
}
