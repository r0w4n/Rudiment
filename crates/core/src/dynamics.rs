//! Dynamics assessment: MIDI velocity feedback for accents, taps and ghost
//! notes (issue #115).
//!
//! This module deliberately contains no playback, audio, notation or browser
//! concerns. It consumes authored dynamic intent plus observed stroke
//! velocities and returns per-stroke dynamic outcomes that are independent of
//! the timing/instrument scoring in [`crate`]. A timing-correct stroke played
//! with the wrong force stays a timing hit; a missed or wrong-instrument
//! stroke never earns a dynamics pass.
//!
//! Design summary (full note in `docs/dynamics-assessment-design.md`):
//!
//! - Raw incoming Note On velocity (1–127) is preserved for each matched
//!   stroke. Zero velocity is a Note Off and never a graded stroke.
//! - Intent is explicit for built-in exercises via the documented authoring
//!   convention (accent ≈ 110, tap ≈ 80, ghost ≈ 45). Arbitrary imports stay
//!   `Unspecified` and are never graded unless a caller opts in.
//! - Assessment compares each stroke against a per-pad calibrated contrast
//!   range, not absolute force. Players who hit softly overall but with clear
//!   contrast still pass; uniform hard playing does not.
//! - Without a usable calibration the outcome is `Unavailable`: dynamics are
//!   explicitly not assessed and hardware limitations are never penalised.

use serde::{Deserialize, Serialize};

/// Version tag for dynamics feedback so historical summaries stay comparable.
pub const DYNAMICS_ASSESSMENT_VERSION: &str = "dynamics-v1";

/// Authored accent velocity in the built-in exercise convention (issue #113
/// authoring values; these are authoring targets, not required live inputs).
pub const AUTHORED_ACCENT_VELOCITY: u8 = 110;
/// Authored ordinary tap velocity in the built-in exercise convention.
pub const AUTHORED_TAP_VELOCITY: u8 = 80;
/// Authored ghost-note velocity in the built-in exercise convention.
pub const AUTHORED_GHOST_VELOCITY: u8 = 45;

/// Minimum number of calibration strokes required on a pad before dynamics
/// can be assessed on it. Fewer samples cannot separate signal from noise.
pub const MIN_CALIBRATION_SAMPLES: usize = 6;
/// Minimum usable velocity spread (in MIDI velocity units) between the
/// calibrated soft and loud ends of a pad. A narrower range means the pad or
/// the player's input curve cannot express contrast, so dynamics are
/// unavailable rather than penalised.
pub const MIN_USABLE_RANGE: f64 = 12.0;

/// Semantic dynamic intent authored for an expected stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DynamicIntent {
    /// Excerpt stroke (accent): should be played clearly louder than taps.
    Accent,
    /// Ordinary stroke: full but controlled force.
    Tap,
    /// Ghost note: should be played clearly softer than taps.
    Ghost,
    /// No dynamic requirement. Never graded; ordinary timing practice.
    Unspecified,
}

/// Per-stroke dynamic outcome, deliberately separate from [`crate::Judgement`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DynamicOutcome {
    /// Stroke matched its authored dynamic intent.
    Pass,
    /// Accent expected but the stroke was too soft relative to the pad.
    AccentTooSoft,
    /// Ghost expected but the stroke was too loud relative to the pad.
    GhostTooLoud,
    /// Ordinary tap played clearly louder than the tap band.
    TapTooLoud,
    /// Ordinary tap played clearly softer than the tap band.
    TapTooSoft,
    /// No dynamic requirement on this stroke; not part of the denominator.
    NotAssessed,
    /// The pad could not be calibrated (insufficient samples, collapsed or
    /// saturated range). Never counts as a failure.
    Unavailable,
}

impl DynamicOutcome {
    /// True only for strokes that demonstrably matched a graded intent.
    pub fn is_pass(self) -> bool {
        matches!(self, DynamicOutcome::Pass)
    }

    /// True for graded strokes that failed their intent.
    pub fn is_dynamic_failure(self) -> bool {
        matches!(
            self,
            DynamicOutcome::AccentTooSoft
                | DynamicOutcome::GhostTooLoud
                | DynamicOutcome::TapTooLoud
                | DynamicOutcome::TapTooSoft
        )
    }
}

/// Maps an authored built-in exercise velocity to dynamic intent.
///
/// This encodes the documented canonical convention for exercises authored
/// with dynamics (#113): velocities at or above `AUTHORED_ACCENT_VELOCITY - 5`
/// are accents, at or below `AUTHORED_GHOST_VELOCITY` are ghosts, everything
/// else is an ordinary tap. It is intended for built-in content and
/// explicitly-opting callers; arbitrary MIDI imports must not be silently
/// graded with it.
pub fn intent_from_authored_velocity(velocity: u8) -> DynamicIntent {
    if velocity >= AUTHORED_ACCENT_VELOCITY - 5 {
        DynamicIntent::Accent
    } else if velocity <= AUTHORED_GHOST_VELOCITY {
        DynamicIntent::Ghost
    } else {
        DynamicIntent::Tap
    }
}

/// Calibrated usable velocity range for one instrument pad.
///
/// `low` and `high` are robust (percentile-trimmed) bounds of the velocities
/// observed on that pad during calibration strokes. They are stored as `f64`
/// so interpolated percentiles survive serialisation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PadCalibration {
    pub low: f64,
    pub high: f64,
}

impl PadCalibration {
    /// Maps a velocity into the calibrated contrast range, where 0.0 is the
    /// softest usable stroke and 1.0 the loudest. Values outside the range
    /// clamp to the nearest end.
    pub fn normalize(&self, velocity: u8) -> f64 {
        let span = self.high - self.low;
        if span <= 0.0 {
            return 0.0;
        }
        ((f64::from(velocity) - self.low) / span).clamp(0.0, 1.0)
    }
}

/// Accumulates calibration strokes per pad and derives robust usable ranges.
#[derive(Debug, Clone, Default)]
pub struct CalibrationBuilder {
    samples: Vec<u8>,
}

impl CalibrationBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one calibration stroke. Velocity 0 is a Note Off and is
    /// ignored; it is never a usable stroke.
    pub fn record(&mut self, velocity: u8) {
        if (1..=127).contains(&velocity) {
            self.samples.push(velocity);
        }
    }

    /// Number of usable samples recorded so far.
    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    /// Derives the pad's usable range, or `None` when there are too few
    /// samples or the range is collapsed or saturated.
    ///
    /// Outlier rejection: the bounds are the 10th and 90th percentiles of the
    /// sorted samples, so stray extreme strokes (a single accidental full-
    /// force hit during otherwise gentle calibration) cannot widen the range
    /// and mask a saturated input curve.
    pub fn finish(&self) -> Option<PadCalibration> {
        if self.samples.len() < MIN_CALIBRATION_SAMPLES {
            return None;
        }
        let mut sorted = self.samples.clone();
        sorted.sort_unstable();
        let last = sorted.len() - 1;
        let low_index = ((last as f64) * 0.1).floor() as usize;
        let high_index = ((last as f64) * 0.9).floor() as usize;
        let low = f64::from(sorted[low_index]);
        let high = f64::from(sorted[high_index]);
        if high - low < MIN_USABLE_RANGE {
            return None;
        }
        Some(PadCalibration { low, high })
    }
}

/// Contrast thresholds applied to the calibrated range. These are initial,
/// documented tolerances, deliberately generous so calibration quality — not
/// threshold sharpness — decides assessment quality. They are policy, not
/// measured competitor values.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct DynamicsThresholds {
    /// Normalised contrast an accent must reach.
    pub accent_min: f64,
    /// Normalised contrast a ghost must stay at or below.
    pub ghost_max: f64,
    /// Normalised lower bound of the ordinary tap band.
    pub tap_min: f64,
    /// Normalised upper bound of the ordinary tap band.
    pub tap_max: f64,
}

impl Default for DynamicsThresholds {
    fn default() -> Self {
        Self {
            accent_min: 0.75,
            ghost_max: 0.3,
            tap_min: 0.3,
            tap_max: 0.9,
        }
    }
}

/// Assesses one matched stroke against its authored intent and the pad's
/// calibrated range.
///
/// `stroke_velocity` must be the raw incoming Note On velocity of the stroke
/// that was already matched to this expected hit by the timing/instrument
/// scorer. A missed, extra or wrong-instrument stroke has no such match and
/// must not be passed here; it never earns a dynamics pass.
pub fn assess(
    stroke_velocity: u8,
    intent: DynamicIntent,
    pad: Option<&PadCalibration>,
    thresholds: &DynamicsThresholds,
) -> DynamicOutcome {
    match intent {
        DynamicIntent::Unspecified => DynamicOutcome::NotAssessed,
        DynamicIntent::Accent | DynamicIntent::Tap | DynamicIntent::Ghost => {
            let Some(pad) = pad else {
                return DynamicOutcome::Unavailable;
            };
            let contrast = pad.normalize(stroke_velocity);
            match intent {
                DynamicIntent::Accent => {
                    if contrast >= thresholds.accent_min {
                        DynamicOutcome::Pass
                    } else {
                        DynamicOutcome::AccentTooSoft
                    }
                }
                DynamicIntent::Ghost => {
                    if contrast <= thresholds.ghost_max {
                        DynamicOutcome::Pass
                    } else {
                        DynamicOutcome::GhostTooLoud
                    }
                }
                DynamicIntent::Tap => {
                    if contrast > thresholds.tap_max {
                        DynamicOutcome::TapTooLoud
                    } else if contrast < thresholds.tap_min {
                        DynamicOutcome::TapTooSoft
                    } else {
                        DynamicOutcome::Pass
                    }
                }
                DynamicIntent::Unspecified => unreachable!("handled above"),
            }
        }
    }
}

/// Session-level dynamics result. The denominator contains only strokes with
/// a graded intent (`Accent`, `Tap`, `Ghost`) whose pad could be calibrated;
/// everything else is excluded so timing practice and unmarked exercises keep
/// their previous behaviour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DynamicsSessionResult {
    /// Graded strokes that matched their intent.
    pub passed: usize,
    /// Graded strokes that failed their intent.
    pub failed: usize,
    /// Share of graded strokes that passed, `None` when nothing was graded.
    pub accuracy: Option<f64>,
    /// True when at least one graded stroke could not be assessed because its
    /// pad was not calibrated. Explicit, never folded into the accuracy.
    pub unavailable: bool,
    pub assessment_version: String,
}

/// Aggregates per-stroke outcomes into a session result.
pub fn summarize(outcomes: &[DynamicOutcome]) -> DynamicsSessionResult {
    let mut passed = 0;
    let mut failed = 0;
    let mut unavailable = false;
    for outcome in outcomes {
        match outcome {
            DynamicOutcome::Pass => passed += 1,
            DynamicOutcome::AccentTooSoft
            | DynamicOutcome::GhostTooLoud
            | DynamicOutcome::TapTooLoud
            | DynamicOutcome::TapTooSoft => failed += 1,
            DynamicOutcome::Unavailable => unavailable = true,
            DynamicOutcome::NotAssessed => {}
        }
    }
    let graded = passed + failed;
    DynamicsSessionResult {
        passed,
        failed,
        accuracy: if graded == 0 {
            None
        } else {
            Some(passed as f64 / graded as f64)
        },
        unavailable,
        assessment_version: DYNAMICS_ASSESSMENT_VERSION.into(),
    }
}

impl DynamicsSessionResult {
    /// Strict-mastery gate: every graded stroke matched its intent and at
    /// least one stroke was graded. Timing-perfect but dynamically incorrect
    /// performances do not earn full mastery while strict dynamics are active.
    pub fn meets_strict_mastery(&self) -> bool {
        !self.unavailable && self.failed == 0 && self.accuracy.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calibrated(low: u8, high: u8) -> Option<PadCalibration> {
        let mut builder = CalibrationBuilder::new();
        for velocity in [low, high] {
            for _ in 0..MIN_CALIBRATION_SAMPLES {
                builder.record(velocity);
            }
        }
        builder.finish()
    }

    #[test]
    fn authored_intent_convention_matches_issue_113_velocities() {
        assert_eq!(intent_from_authored_velocity(110), DynamicIntent::Accent);
        assert_eq!(intent_from_authored_velocity(105), DynamicIntent::Accent);
        assert_eq!(intent_from_authored_velocity(80), DynamicIntent::Tap);
        assert_eq!(intent_from_authored_velocity(60), DynamicIntent::Tap);
        assert_eq!(intent_from_authored_velocity(45), DynamicIntent::Ghost);
        assert_eq!(intent_from_authored_velocity(10), DynamicIntent::Ghost);
    }

    #[test]
    fn clear_accents_taps_and_ghosts_pass() {
        let pad = calibrated(20, 110).unwrap();
        let thresholds = DynamicsThresholds::default();
        assert!(assess(110, DynamicIntent::Accent, Some(&pad), &thresholds).is_pass());
        assert!(assess(80, DynamicIntent::Tap, Some(&pad), &thresholds).is_pass());
        assert!(assess(25, DynamicIntent::Ghost, Some(&pad), &thresholds).is_pass());
    }

    #[test]
    fn flattened_velocities_fail_their_intent() {
        let pad = calibrated(20, 110).unwrap();
        let thresholds = DynamicsThresholds::default();
        // Everything played mid-force: accents too soft, ghosts too loud.
        assert_eq!(
            assess(70, DynamicIntent::Accent, Some(&pad), &thresholds),
            DynamicOutcome::AccentTooSoft
        );
        assert_eq!(
            assess(70, DynamicIntent::Ghost, Some(&pad), &thresholds),
            DynamicOutcome::GhostTooLoud
        );
    }

    #[test]
    fn swapped_dynamic_intent_fails() {
        let pad = calibrated(20, 110).unwrap();
        let thresholds = DynamicsThresholds::default();
        assert_eq!(
            assess(25, DynamicIntent::Accent, Some(&pad), &thresholds),
            DynamicOutcome::AccentTooSoft
        );
        assert_eq!(
            assess(110, DynamicIntent::Ghost, Some(&pad), &thresholds),
            DynamicOutcome::GhostTooLoud
        );
    }

    #[test]
    fn uniform_full_force_cannot_pass_a_mixed_accent_ghost_exercise() {
        let pad = calibrated(20, 110).unwrap();
        let thresholds = DynamicsThresholds::default();
        let outcomes: Vec<DynamicOutcome> = [
            DynamicIntent::Accent,
            DynamicIntent::Tap,
            DynamicIntent::Ghost,
        ]
        .iter()
        .map(|intent| assess(127, *intent, Some(&pad), &thresholds))
        .collect();
        let summary = summarize(&outcomes);
        assert!(!summary.meets_strict_mastery());
        assert!(summary.failed >= 1);
        assert!(summary.accuracy.unwrap() < 1.0);
    }

    #[test]
    fn lower_overall_force_with_equivalent_contrast_passes() {
        // Player calibrated softly overall: usable range 10..70.
        let pad = calibrated(10, 70).unwrap();
        let thresholds = DynamicsThresholds::default();
        // Accent at 60 normalises to (60-10)/(70-10) ≈ 0.83 ≥ accent_min.
        assert!(assess(60, DynamicIntent::Accent, Some(&pad), &thresholds).is_pass());
        // Ghost at 12 normalises to ≈ 0.03 ≤ ghost_max.
        assert!(assess(12, DynamicIntent::Ghost, Some(&pad), &thresholds).is_pass());
        // Tap mid-band.
        assert!(assess(40, DynamicIntent::Tap, Some(&pad), &thresholds).is_pass());
    }

    #[test]
    fn calibration_outlier_rejection_keeps_saturated_extremes_out_of_the_range() {
        let mut builder = CalibrationBuilder::new();
        for velocity in [30u8, 32, 34, 36, 38, 40, 42, 44, 46, 127] {
            builder.record(velocity);
        }
        let pad = builder.finish().unwrap();
        // The single 127 outlier is trimmed by the 90th percentile; a stroke
        // at 127 still clamps to full contrast but the calibrated high end
        // reflects the player's real loud strokes, not the accident.
        assert_eq!(pad.high, 46.0);
        assert_eq!(pad.low, 30.0);
    }

    #[test]
    fn constant_velocity_calibration_is_unavailable() {
        let mut builder = CalibrationBuilder::new();
        for _ in 0..20 {
            builder.record(90);
        }
        assert_eq!(builder.finish(), None);
    }

    #[test]
    fn insufficient_samples_are_unavailable() {
        let mut builder = CalibrationBuilder::new();
        for velocity in [20u8, 40, 60, 80, 100] {
            builder.record(velocity);
        }
        assert_eq!(builder.sample_count(), 5);
        assert_eq!(builder.finish(), None);
    }

    #[test]
    fn saturated_pads_are_unavailable() {
        let mut builder = CalibrationBuilder::new();
        for velocity in [120u8, 124, 126, 127, 127, 127, 127] {
            builder.record(velocity);
        }
        assert_eq!(builder.finish(), None);
    }

    #[test]
    fn note_on_zero_velocity_is_never_a_calibration_stroke() {
        let mut builder = CalibrationBuilder::new();
        for velocity in [20u8, 0, 40, 0, 60, 0, 80, 100, 110, 0] {
            builder.record(velocity);
        }
        assert_eq!(builder.sample_count(), 6);
        assert!(builder.finish().is_some());
    }

    #[test]
    fn uncalibrated_pads_report_unavailable_and_never_fail() {
        let thresholds = DynamicsThresholds::default();
        assert_eq!(
            assess(110, DynamicIntent::Accent, None, &thresholds),
            DynamicOutcome::Unavailable
        );
        assert_eq!(
            assess(20, DynamicIntent::Ghost, None, &thresholds),
            DynamicOutcome::Unavailable
        );
        assert!(!DynamicOutcome::Unavailable.is_dynamic_failure());
    }

    #[test]
    fn unmarked_strokes_are_not_assessed_and_excluded_from_the_denominator() {
        let pad = calibrated(20, 110).unwrap();
        let thresholds = DynamicsThresholds::default();
        let outcomes = [
            assess(90, DynamicIntent::Unspecified, Some(&pad), &thresholds),
            assess(110, DynamicIntent::Accent, Some(&pad), &thresholds),
        ];
        let summary = summarize(&outcomes);
        assert_eq!(summary.passed, 1);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.accuracy, Some(1.0));
        assert!(summary.meets_strict_mastery());
    }

    #[test]
    fn no_graded_strokes_means_no_accuracy_and_no_mastery_claim() {
        let summary = summarize(&[DynamicOutcome::NotAssessed, DynamicOutcome::Unavailable]);
        assert_eq!(summary.accuracy, None);
        assert!(!summary.meets_strict_mastery());
        assert_eq!(summary.assessment_version, DYNAMICS_ASSESSMENT_VERSION);
    }

    #[test]
    fn mixed_grading_counts_only_assessable_failures() {
        let outcomes = [
            DynamicOutcome::Pass,
            DynamicOutcome::GhostTooLoud,
            DynamicOutcome::Unavailable,
            DynamicOutcome::NotAssessed,
        ];
        let summary = summarize(&outcomes);
        assert_eq!(summary.passed, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.accuracy, Some(0.5));
        assert!(summary.unavailable);
        assert!(!summary.meets_strict_mastery());
    }

    #[test]
    fn dynamic_misclassification_never_changes_timing_judgement() {
        use crate::{
            Articulation, ExpectedHit, Hand, InputSource, Instrument, Judgement, ObservedHit,
        };
        // Two on-time strokes with wildly different velocities. Timing and
        // instrument scoring must be identical regardless of force.
        let expected = [ExpectedHit {
            id: "n0".into(),
            tick: 0,
            beat: 0.0,
            notation_beat: 0.0,
            raw_duration_ticks: None,
            notation_duration_beats: 0.25,
            instrument: Instrument::Snare,
            articulation: Articulation::Center,
            velocity: 110,
            accent: true,
            grace: false,
            hand: Hand::R,
            channel: 9,
            note: 38,
        }];
        for velocity in [1u8, 60, 127] {
            let observed = [ObservedHit {
                timestamp_ms: 0.0,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity,
                source: InputSource::Midi,
                raw_note: Some(38),
                raw_channel: Some(9),
            }];
            let summary = crate::score_session(&expected, &observed, 60.0, 0.0, 0.0);
            assert_eq!(summary.results.len(), 1, "velocity {velocity}");
            assert_eq!(summary.results[0].judgement, Judgement::Perfect);
            assert!(!summary.results[0].missed);
        }
    }

    #[test]
    fn simultaneous_and_multiple_pads_calibrate_independently() {
        let mut snare = CalibrationBuilder::new();
        let mut kick = CalibrationBuilder::new();
        for velocity in [20u8, 30, 40, 50, 60, 100] {
            snare.record(velocity);
        }
        for velocity in [50u8, 55, 60, 65, 70, 75] {
            kick.record(velocity);
        }
        let snare_pad = snare.finish().unwrap();
        let kick_pad = kick.finish().unwrap();
        assert!(snare_pad.low < kick_pad.low);
        // The same physical velocity lands differently per pad.
        assert!(kick_pad.normalize(50) < snare_pad.normalize(50));
        // Each pad's own loud end reaches full contrast.
        assert_eq!(snare_pad.normalize(100), 1.0);
        assert_eq!(kick_pad.normalize(75), 1.0);
    }
}
