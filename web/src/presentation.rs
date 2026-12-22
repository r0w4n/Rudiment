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
pub(super) fn metronome_indicator_groups(beats: usize, subdivision: u8) -> Vec<usize> {
    vec![usize::from(subdivision.max(1)); beats.max(1)]
}
