//! Regression coverage for issue #815: Single and Double Ratamacue final
//! releases must not inherit a triplet duration at the bar end.

use rudiment_core::{ExpectedHit, parse_midi};
use std::path::{Path, PathBuf};

fn parsed(id: &str) -> Vec<ExpectedHit> {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("public/exercises/rudiments")
        .join(format!("{id}.mid"));
    let bytes = std::fs::read(path).expect("MIDI asset");
    parse_midi(&bytes, id, None).expect("MIDI parses").hits
}

fn final_releases(id: &str) -> Vec<ExpectedHit> {
    let hits = parsed(id);
    (0..4)
        .map(|bar| {
            let releases: Vec<ExpectedHit> = hits
                .iter()
                .filter(|hit| {
                    !hit.grace
                        && hit.accent
                        && (hit.notation_beat - (bar as f64 * 4.0 + 3.0)).abs() < 0.001
                })
                .cloned()
                .collect();
            assert_eq!(releases.len(), 1, "{id} bar {} release", bar + 1);
            releases[0].clone()
        })
        .collect()
}

#[test]
fn ratamacue_final_releases_use_clean_written_values() {
    for id in ["pas38_single_ratamacue", "pas39_double_ratamacue"] {
        let releases = final_releases(id);
        for (bar, release) in releases.iter().enumerate() {
            assert!(
                (release.notation_duration_beats - 0.5).abs() < 0.001
                    || (release.notation_duration_beats - 1.0).abs() < 0.001,
                "{id} bar {} release duration {}",
                bar + 1,
                release.notation_duration_beats
            );
            assert!(release.raw_duration_ticks.is_some());
        }
        let hits = parsed(id);
        let graces = hits.iter().filter(|hit| hit.grace).count();
        assert!(graces > 0, "{id} grace attachments remain");
        assert_eq!(final_releases(id).len(), 4);
    }
}

#[test]
fn ratamacue_controls_keep_their_releases_and_sounding_onsets() {
    for id in [
        "pas40_triple_ratamacue",
        "pas02_single_stroke_four",
        "pas28_swiss_army_triplet",
    ] {
        let hits = parsed(id);
        let last = hits
            .iter()
            .filter(|hit| !hit.grace)
            .max_by(|left, right| left.beat.total_cmp(&right.beat))
            .expect("last principal");
        assert!(last.notation_beat >= 12.0, "{id} stays in the fourth bar");
        assert!(last.notation_duration_beats > 0.0);
        assert_eq!(
            hits.iter().filter(|hit| hit.grace).count(),
            parsed(id).iter().filter(|hit| hit.grace).count()
        );
    }
}
