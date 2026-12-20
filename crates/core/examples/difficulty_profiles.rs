//! Regenerate the difficulty profiles stored in the built-in exercise
//! manifest (issue #498).
//!
//! Run from the repository root:
//!
//! ```text
//! cargo run -p rudiment-core --example difficulty_profiles > /tmp/profiles.json
//! ```
//!
//! The output maps each stable exercise id to its computed
//! [`DifficultyProfile`]. A maintainer merges that map into
//! `web/public/exercises/rudiments/manifest.json` under `metadata.difficulty`;
//! the calibration test (`web/tests/difficulty_calibration.rs`) verifies that
//! the stored profiles still match the MIDI assets and compares them with the
//! hand bands and PAS learning order.

use rudiment_core::{difficulty, parse_midi};
use std::collections::BTreeMap;
use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest_path = root.join("web/public/exercises/rudiments/manifest.json");
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&manifest_path).expect("manifest is readable"),
    )
    .expect("manifest is valid JSON");
    let exercises = manifest["exercises"]
        .as_array()
        .expect("manifest has exercises");
    let mut profiles = BTreeMap::new();
    for entry in exercises {
        let id = entry["id"].as_str().expect("exercise id");
        let asset = entry["asset_path"].as_str().expect("asset path");
        let file = asset.rsplit('/').next().expect("asset file name");
        let bytes = std::fs::read(root.join("web/public/exercises/rudiments").join(file))
            .expect("MIDI asset is present");
        let exercise = parse_midi(&bytes, id, None).expect("MIDI asset parses");
        profiles.insert(id.to_string(), difficulty::compute_default(&exercise));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&profiles).expect("profiles serialise")
    );
}
