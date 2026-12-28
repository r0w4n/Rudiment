//! Renderer-independent presentation state for the browser bridge.
//!
//! These types describe the exercise and metronome grouping the renderer
//! consumes; they contain no SVG, canvas or viewport concerns.

use rudiment_core::practice::{beats_per_bar, source_bar};
use rudiment_core::{Exercise, ExpectedHit};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct PresentationHit<'a> {
    #[serde(flatten)]
    pub(super) hit: &'a ExpectedHit,
    pub(super) source_bar: usize,
}

#[derive(Serialize)]
pub(super) struct PresentationExercise<'a> {
    meter_numerator: u8,
    meter_denominator: u8,
    ticks_per_beat: u16,
    pub(super) hits: Vec<PresentationHit<'a>>,
}

pub(super) fn presentation_exercise(exercise: &Exercise) -> PresentationExercise<'_> {
    let bar_beats = beats_per_bar(exercise);
    PresentationExercise {
        meter_numerator: exercise.meter_numerator,
        meter_denominator: exercise.meter_denominator,
        ticks_per_beat: exercise.ticks_per_beat,
        hits: exercise
            .hits
            .iter()
            .map(|hit| PresentationHit {
                hit,
                source_bar: source_bar(hit, bar_beats),
            })
            .collect(),
    }
}

/// Indicators per beat group in the visual metronome: the main-beat light
/// followed by one light per remaining click subdivision. Grouping follows the
/// exercise's metre, so the display is never hard-coded to four beats.
pub(super) fn metronome_indicator_groups(bar_beats: f64, subdivision: u8) -> Vec<usize> {
    let steps = usize::from(subdivision.max(1));
    let bar_beats = if bar_beats.is_finite() {
        bar_beats.max(0.0)
    } else {
        0.0
    };
    // The strip must show exactly as many lights as the click wrap period
    // (`round(bar_beats * steps)`), so a bar that is not a whole number of
    // quarter notes (3/8, 5/8, 7/8) ends with a partial group instead of
    // rounding the bar to a whole beat and desynchronising the accent.
    let total = (bar_beats * steps as f64).round().max(1.0) as usize;
    let mut groups = vec![steps; total / steps];
    if !total.is_multiple_of(steps) {
        groups.push(total % steps);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use rudiment_core::parse_midi;
    use std::path::Path;

    fn assert_rendering_targets(id: &str, source_bars: std::ops::RangeInclusive<usize>) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("public/exercises/rudiments")
            .join(format!("{id}.mid"));
        let bytes = std::fs::read(path).expect("MIDI asset");
        let exercise = parse_midi(&bytes, id, None).expect("MIDI parses");
        let json = serde_json::to_value(presentation_exercise(&exercise)).expect("serialises");
        let hits = json["hits"].as_array().expect("presentation hits");
        for source_bar in source_bars {
            let bar_hits: Vec<_> = hits
                .iter()
                .filter(|hit| hit["source_bar"].as_u64() == Some(source_bar as u64))
                .collect();
            let bar_start = source_bar as u64 * 4 * 480;
            let kicks: Vec<u64> = bar_hits
                .iter()
                .filter(|hit| hit["note"].as_u64() == Some(36))
                .map(|hit| hit["tick"].as_u64().expect("tick"))
                .collect();
            assert_eq!(
                kicks,
                vec![
                    bar_start,
                    bar_start + 480,
                    bar_start + 960,
                    bar_start + 1440
                ],
                "{id} bar {} keeps four GM 36 rendering targets",
                source_bar + 1
            );
            for hit in bar_hits
                .iter()
                .filter(|hit| hit["note"].as_u64() == Some(36))
            {
                assert_eq!(hit["instrument"].as_str(), Some("kick"));
                assert_eq!(hit["articulation"].as_str(), Some("center"));
                assert_eq!(hit["hand"].as_str(), Some("Unknown"));
            }
            let pedals: Vec<u64> = bar_hits
                .iter()
                .filter(|hit| hit["note"].as_u64() == Some(44))
                .map(|hit| hit["tick"].as_u64().expect("tick"))
                .collect();
            assert_eq!(
                pedals,
                vec![bar_start + 480, bar_start + 1440],
                "{id} bar {} keeps two GM 44 rendering targets",
                source_bar + 1
            );
            for hit in bar_hits
                .iter()
                .filter(|hit| hit["note"].as_u64() == Some(44))
            {
                assert_eq!(hit["instrument"].as_str(), Some("closed_hat"));
                assert_eq!(hit["articulation"].as_str(), Some("pedal"));
                assert_eq!(hit["hand"].as_str(), Some("Unknown"));
            }
        }
    }

    #[test]
    fn w08_and_w12_kick_and_pedal_targets_survive_presentation_rendering_data() {
        assert_rendering_targets("w08_advanced_coordination_pyramid", 0..=17);
        assert_rendering_targets("w12_advanced_warmup", 16..=19);
    }
}
