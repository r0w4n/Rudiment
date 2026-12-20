//! Print the difficulty calibration report for the built-in exercise pool
//! (issue #498).
//!
//! ```text
//! cargo run -p rudiment-core --example difficulty_report
//! ```
//!
//! The report compares the derived ordering with the existing hand-assigned
//! bands and the PAS learning order. Disagreements are listed for review; no
//! exercise is re-banded. It also shows the strongest contributing features
//! behind each exercise's dominant skill composite.

use rudiment_core::difficulty::{CalibrationSample, calibrate, compute_default};
use rudiment_core::metadata::SkillTag;
use rudiment_core::parse_midi;
use std::collections::BTreeMap;
use std::path::Path;

fn band(label: &str) -> u8 {
    match label {
        "Beginner" => 1,
        "Intermediate" => 2,
        "Advanced" => 3,
        _ => 0,
    }
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("web/public/exercises/rudiments/manifest.json"))
            .expect("manifest is readable"),
    )
    .expect("manifest is valid JSON");
    let mut samples = Vec::new();
    let mut ids = Vec::new();
    for entry in manifest["exercises"].as_array().expect("exercises") {
        let id = entry["id"].as_str().expect("id").to_string();
        let asset = entry["asset_path"].as_str().expect("asset");
        let file = asset.rsplit('/').next().expect("file name");
        let bytes = std::fs::read(root.join("web/public/exercises/rudiments").join(file))
            .expect("MIDI asset is present");
        let exercise = parse_midi(&bytes, &id, None).expect("MIDI asset parses");
        samples.push(CalibrationSample {
            stable_id: id.clone(),
            hand_band: band(entry["difficulty"].as_str().unwrap_or_default()),
            pas_learning_order: entry["pas_learning_order"]
                .as_u64()
                .map(|value| value as u32),
            profile: compute_default(&exercise),
        });
        ids.push(id);
    }
    let report = calibrate(&samples);
    println!("# Difficulty calibration (issue #498)\n");
    println!(
        "{} exercises compared at a 120 BPM reference tempo. Hand bands are unchanged.\n",
        report.samples
    );
    println!(
        "- Band agreements: {}/{}",
        report.band_agreements, report.samples
    );
    println!(
        "- Spearman correlation with hand band: {:.3}",
        report.band_correlation
    );
    match report.pas_order_correlation {
        Some(value) => println!(
            "- Spearman correlation with PAS learning order: {value:.3} (positive is expected)"
        ),
        None => println!("- PAS learning order: not available"),
    }
    println!("\n## Disagreements (review only)\n");
    println!("| Exercise | Hand band | Derived band | Calibration index |");
    println!("| --- | --- | --- | --- |");
    for item in &report.disagreements {
        println!(
            "| `{}` | {} | {} | {:.1} |",
            item.stable_id, item.hand_band, item.derived_band, item.calibration_index
        );
    }
    println!("\n## Skill composite means\n");
    println!("| Skill | Mean composite |");
    println!("| --- | --- |");
    let mut means: BTreeMap<SkillTag, f64> = BTreeMap::new();
    for sample in &samples {
        for composite in sample.profile.composites() {
            *means.entry(composite.skill).or_default() += f64::from(composite.score);
        }
    }
    for (skill, total) in means {
        println!("| {skill} | {:.1} |", total / samples.len().max(1) as f64);
    }
    println!("\n## Explainability: strongest contributors per exercise\n");
    for sample in &samples {
        let composites = sample.profile.composites();
        let dominant = composites
            .iter()
            .max_by_key(|composite| composite.score)
            .expect("composites");
        let contributors: Vec<String> = dominant
            .ranked_contributions()
            .into_iter()
            .take(3)
            .map(|item| {
                format!(
                    "{}={:.2} (w {:.1})",
                    item.feature.as_str(),
                    item.normalized_value,
                    item.weight
                )
            })
            .collect();
        println!(
            "- `{}`: {} {} - {}",
            sample.stable_id,
            dominant.skill,
            dominant.score,
            contributors.join(", ")
        );
    }
}
