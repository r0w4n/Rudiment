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
