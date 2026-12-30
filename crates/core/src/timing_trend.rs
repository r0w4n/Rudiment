//! Live signed timing-trend estimation (issue 532).
//!
//! Per-hit feedback already carries a signed, latency-corrected timing error
//! ([`crate::HitResult::error_ms`]) and the musical position it belongs to
//! ([`crate::HitResult::expected_beat`]). Counting those misses the actionable
//! pattern: a player who starts dead on the beat and then drifts needs to know
//! the *direction* and whether it is getting worse, not just the spread.
//!
//! This module is a pure, browser-independent estimate of that trend. It is a
//! fixed-size exponentially-weighted state updated once per confirmed matched
//! hit:
//!
//! * weighted mean signed error (`bias_ms`, positive means late),
//! * weighted least-squares slope of error against musical position
//!   (`slope_ms_per_beat`, positive means drifting late),
//! * weighted standard deviation of the error (`variability_ms`).
//!
//! Every field is a scalar. An update is a fixed number of arithmetic
//! operations with no allocation, no `Vec` growth, no sorting and no string
//! formatting, so its cost does not depend on how long the attempt has run.
//! This module deliberately owns no UI, audio, transport or scoring behaviour:
//! it consumes the canonical results and never changes them.

use crate::{Instrument, Judgement, ScoringFeedback};

/// Exponential forgetting factor per confirmed hit. With this weight the
/// effective history is roughly one and a half dozen hits, so a trend follows
/// the current attempt instead of being dominated by its opening bars. It is a
/// coaching heuristic, not a scoring parameter.
pub const TIMING_TREND_DECAY: f64 = 0.94;

/// Minimum samples before the slope is trusted. Two points always fit a line
/// exactly, so a slope is only reported once there is some redundancy.
pub const TIMING_TREND_MIN_SLOPE_SAMPLES: usize = 3;

/// A position variance at or below this is treated as no usable spread in
/// musical position (for example every hit on the same beat), so the slope is
/// reported as zero rather than amplifying floating-point noise.
const MIN_POSITION_VARIANCE: f64 = 1e-9;

/// Two onsets closer than this in musical position are the same position: the
/// notes of a simultaneous chord must not each count as independent evidence.
const MIN_POSITION_STEP_BEATS: f64 = 1e-6;

/// Hits a single instrument family needs before it can be compared with another.
pub const TIMING_TREND_MIN_VOICE_SAMPLES: usize = 3;

/// Opposite signed means (milliseconds) that make two instrument families
/// disagree about the direction of the whole-kit pulse.
pub const TIMING_TREND_VOICE_CONFLICT_MS: f64 = 12.0;

/// Coarse instrument family used by the existing fixed-size live trend
/// estimator. The order matches the core instrument ordering for deterministic
/// tie-breaking in boundary guidance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimingVoice {
    #[default]
    Snare,
    Kick,
    HiHat,
    Other,
}

impl TimingVoice {
    pub const ALL: [Self; 4] = [Self::Snare, Self::Kick, Self::HiHat, Self::Other];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Snare => "snare",
            Self::Kick => "kick",
            Self::HiHat => "hi-hat",
            Self::Other => "drum",
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::Snare => 0,
            Self::Kick => 1,
            Self::HiHat => 2,
            Self::Other => 3,
        }
    }
}

/// Read-only view of the current trend for a coaching cue.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TimingTrendSnapshot {
    /// Signed mean error in milliseconds: negative is early, positive is late.
    pub bias_ms: f64,
    /// Error change per beat: positive drifts late, negative drifts early.
    pub slope_ms_per_beat: f64,
    /// Spread of the signed error in milliseconds (plain "steadiness").
    pub variability_ms: f64,
    /// Number of confirmed matched hits observed since the last reset.
    pub samples: usize,
    /// Independent musical positions among those hits. A simultaneous chord
    /// shares one position and therefore contributes once.
    pub positions: usize,
    /// Span in beats from the first to the last independent position.
    pub position_span_beats: f64,
    /// Whether two instrument families disagree in direction, so no single
    /// whole-player speed instruction is justified.
    pub conflicting_voices: bool,
    /// Confirmed samples by [`TimingVoice`] order. These are the same live
    /// voice accumulators used by the conflict guard, exposed so a settled
    /// boundary can localise placement advice without running another
    /// estimator or retaining per-hit history.
    pub voice_samples: [u16; 4],
    /// Signed mean error by [`TimingVoice`] order, in milliseconds.
    pub voice_bias_ms: [f32; 4],
    /// Error change per beat by [`TimingVoice`] order, in milliseconds.
    ///
    /// Each family is fitted on its own, so a fixed placement difference
    /// between voices cannot masquerade as whole-player drift (issue 774).
    pub voice_slope_ms_per_beat: [f32; 4],
}

impl TimingTrendSnapshot {
    /// Sample count for one coarse instrument family.
    pub fn voice_sample_count(self, voice: TimingVoice) -> usize {
        usize::from(self.voice_samples[voice.index()])
    }

    /// Signed mean error for one coarse instrument family.
    pub fn voice_bias(self, voice: TimingVoice) -> f64 {
        f64::from(self.voice_bias_ms[voice.index()])
    }

    /// Error change per beat for one coarse instrument family.
    pub fn voice_slope(self, voice: TimingVoice) -> f64 {
        f64::from(self.voice_slope_ms_per_beat[voice.index()])
    }
}

impl TimingTrendSnapshot {
    pub fn is_empty(self) -> bool {
        self.samples == 0
    }

    /// Whether the trend has enough redundancy to trust the slope.
    pub fn has_reliable_slope(self) -> bool {
        self.samples >= TIMING_TREND_MIN_SLOPE_SAMPLES
    }

    /// Plain-language direction, without statistics jargon.
    pub fn direction(self) -> TimingTrendDirection {
        // Sub-millisecond movement is on time for any musical purpose.
        const BIAS_EPSILON_MS: f64 = 1.0;
        const SLOPE_EPSILON_MS_PER_BEAT: f64 = 0.5;
        if self.has_reliable_slope() && self.slope_ms_per_beat.abs() > SLOPE_EPSILON_MS_PER_BEAT {
            if self.slope_ms_per_beat > 0.0 {
                TimingTrendDirection::DriftingLate
            } else {
                TimingTrendDirection::DriftingEarly
            }
        } else if self.bias_ms.abs() <= BIAS_EPSILON_MS {
            TimingTrendDirection::OnTime
        } else if self.bias_ms > 0.0 {
            TimingTrendDirection::Late
        } else {
            TimingTrendDirection::Early
        }
    }

    /// Plain-language steadiness bucket derived from the signed spread.
    pub fn steadiness(self) -> TimingSteadiness {
        if self.samples < TIMING_TREND_MIN_SLOPE_SAMPLES {
            TimingSteadiness::Unknown
        } else if self.variability_ms <= 15.0 {
            TimingSteadiness::Steady
        } else if self.variability_ms <= 30.0 {
            TimingSteadiness::Settling
        } else {
            TimingSteadiness::Unsteady
        }
    }
}

/// Plain-language direction of the timing trend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimingTrendDirection {
    OnTime,
    Early,
    Late,
    DriftingEarly,
    DriftingLate,
}

impl TimingTrendDirection {
    pub fn label(self) -> &'static str {
        match self {
            Self::OnTime => "on time",
            Self::Early => "early",
            Self::Late => "late",
            Self::DriftingEarly => "drifting early",
            Self::DriftingLate => "drifting late",
        }
    }
}

/// Plain-language steadiness bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimingSteadiness {
    Unknown,
    Steady,
    Settling,
    Unsteady,
}

impl TimingSteadiness {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "not enough hits yet",
            Self::Steady => "steady",
            Self::Settling => "settling",
            Self::Unsteady => "unsteady",
        }
    }
}

/// Fixed-size, allocation-free signed timing-trend estimator.
///
/// Call [`TimingTrendEstimator::observe_feedback`] with every confirmed
/// scoring update, and [`TimingTrendEstimator::reset`] on attempt start,
/// tempo change, count-in, pause/resume and selection change. The estimator is
/// intentionally not tied to any of those lifecycle owners so the same state
/// can be embedded in whichever practice path is running.
#[derive(Debug, Clone, PartialEq)]
pub struct TimingTrendEstimator {
    decay: f64,
    weight: f64,
    mean_beat: f64,
    mean_error: f64,
    m2_beat: f64,
    m2_error: f64,
    co_error_beat: f64,
    samples: u32,
    // `positions == 0` represents the empty state, so this needs no `Option`
    // discriminant and remains within the fixed-size estimator budget.
    last_position: f64,
    positions: u32,
    min_position: f64,
    max_position: f64,
    // Voice tracking is a coarse conflict test, so single precision keeps the
    // whole estimator inside its fixed 192-byte budget. Each voice keeps its
    // own regression state so a between-voice placement shift cannot look
    // like player-wide drift (issue 774).
    voice_weight: [f32; 4],
    voice_mean: [f32; 4],
    voice_samples: [u16; 4],
    // Within-voice regression state. A fixed per-voice placement bias leaves
    // this slope at zero even when pooling the voices produces a trend.
    voice_mean_beat: [f32; 4],
    voice_m2_beat: [f32; 4],
    voice_co_error: [f32; 4],
}

impl Default for TimingTrendEstimator {
    fn default() -> Self {
        Self::new()
    }
}

impl TimingTrendEstimator {
    pub fn new() -> Self {
        Self::with_decay(TIMING_TREND_DECAY)
    }

    /// Build with an explicit forgetting factor, clamped to `(0, 1)`. The
    /// default is [`TIMING_TREND_DECAY`]; an explicit value is useful for
    /// deterministic studies and tests.
    pub fn with_decay(decay: f64) -> Self {
        let decay = if decay.is_finite() {
            decay.clamp(0.0, 1.0 - f64::EPSILON)
        } else {
            TIMING_TREND_DECAY
        };
        Self {
            decay,
            weight: 0.0,
            mean_beat: 0.0,
            mean_error: 0.0,
            m2_beat: 0.0,
            m2_error: 0.0,
            co_error_beat: 0.0,
            samples: 0,
            last_position: 0.0,
            positions: 0,
            min_position: 0.0,
            max_position: 0.0,
            voice_weight: [0.0; 4],
            voice_mean: [0.0; 4],
            voice_samples: [0; 4],
            voice_mean_beat: [0.0; 4],
            voice_m2_beat: [0.0; 4],
            voice_co_error: [0.0; 4],
        }
    }

    /// Discard all history. Used at every attempt-lifecycle boundary, so a
    /// trend never mixes attempts, tempos, count-ins, pauses or selections.
    pub fn reset(&mut self) {
        *self = Self::with_decay(self.decay);
    }

    pub fn samples(&self) -> usize {
        self.samples as usize
    }

    pub fn is_empty(&self) -> bool {
        self.samples == 0
    }

    /// Record one confirmed matched hit: its signed error and the musical
    /// position (beat) it was judged against.
    ///
    /// Non-finite input is ignored. This is the only mutation path; it is a
    /// fixed number of scalar operations regardless of `samples`.
    pub fn observe(&mut self, error_ms: f64, beat: f64) {
        if !error_ms.is_finite() || !beat.is_finite() {
            return;
        }
        // Count independent positions, not raw note results: a chord shares
        // one musical position and must not manufacture several samples.
        let independent_position =
            self.positions == 0 || (beat - self.last_position).abs() > MIN_POSITION_STEP_BEATS;
        if independent_position {
            if self.positions == 0 {
                self.min_position = beat;
                self.max_position = beat;
            } else {
                self.min_position = self.min_position.min(beat);
                self.max_position = self.max_position.max(beat);
            }
            self.positions = self.positions.saturating_add(1);
            self.last_position = beat;
        }
        let decay = self.decay;
        self.weight = decay * self.weight + 1.0;
        let weight = self.weight;
        let delta_beat = beat - self.mean_beat;
        let delta_error = error_ms - self.mean_error;
        self.mean_beat += delta_beat / weight;
        self.mean_error += delta_error / weight;
        // Exponentially weighted Welford updates: stable for long attempts
        // and large beat numbers without a second pass or retained history.
        self.m2_beat = decay * self.m2_beat + delta_beat * (beat - self.mean_beat);
        self.m2_error = decay * self.m2_error + delta_error * (error_ms - self.mean_error);
        self.co_error_beat = decay * self.co_error_beat + delta_beat * (error_ms - self.mean_error);
        self.samples = self.samples.saturating_add(1);
    }

    /// Record one scoring update when, and only when, it is a confirmed
    /// matched hit. Extra, wrong-instrument, missed and provisional results
    /// are ignored. Returns whether a sample was recorded.
    ///
    /// This is the pinned rule for the live path: confirmation comes from the
    /// authoritative scorer, and only a result with an expected note, an
    /// actual timing error and a matched judgement carries trend evidence.
    pub fn observe_feedback(&mut self, feedback: &ScoringFeedback) -> bool {
        if !feedback.confirmed {
            return false;
        }
        let result = &feedback.result;
        // `expected_id` is absent for extra/wrong-instrument hits; a missed
        // expected note has no timing error. Both are rejected here, as is a
        // result without a musical position.
        if result.expected_id.is_none() {
            return false;
        }
        let (Some(error_ms), Some(beat)) = (result.error_ms, result.expected_beat) else {
            return false;
        };
        if !matches!(
            result.judgement,
            Judgement::Perfect
                | Judgement::Good
                | Judgement::OnTime
                | Judgement::Early
                | Judgement::Late
        ) {
            return false;
        }
        self.observe(error_ms, beat);
        self.observe_voice(error_ms, beat, result.instrument);
        true
    }

    /// Track one confirmed hit per instrument family so a whole-player speed
    /// instruction can be withheld when, say, the kick and hi-hat disagree.
    ///
    /// The family keeps its own exponentially weighted regression as well as
    /// its mean. Pooling a late kick and an early snare can produce a slope
    /// even when neither voice drifts, so speed language additionally demands
    /// within-voice drift (issue 774).
    fn observe_voice(&mut self, error_ms: f64, beat: f64, instrument: Instrument) {
        let family = match instrument {
            Instrument::Snare => TimingVoice::Snare,
            Instrument::Kick => TimingVoice::Kick,
            Instrument::ClosedHat | Instrument::PedalHat | Instrument::OpenHat => {
                TimingVoice::HiHat
            }
            _ => TimingVoice::Other,
        }
        .index();
        let weight = self.decay as f32 * self.voice_weight[family] + 1.0;
        self.voice_weight[family] = weight;
        let delta_beat = beat as f32 - self.voice_mean_beat[family];
        let delta_error = error_ms as f32 - self.voice_mean[family];
        self.voice_mean[family] += delta_error / weight;
        self.voice_mean_beat[family] += delta_beat / weight;
        self.voice_m2_beat[family] = self.decay as f32 * self.voice_m2_beat[family]
            + delta_beat * (beat as f32 - self.voice_mean_beat[family]);
        self.voice_co_error[family] = self.decay as f32 * self.voice_co_error[family]
            + delta_beat * (error_ms as f32 - self.voice_mean[family]);
        self.voice_samples[family] = self.voice_samples[family].saturating_add(1);
    }

    /// Current read-only trend. Cheap: fixed scalar work, no allocation.
    pub fn snapshot(&self) -> TimingTrendSnapshot {
        if self.samples == 0 || self.weight <= 0.0 {
            return TimingTrendSnapshot::default();
        }
        let position_variance = self.m2_beat / self.weight;
        let slope = if self.samples as usize >= TIMING_TREND_MIN_SLOPE_SAMPLES
            && position_variance > MIN_POSITION_VARIANCE
        {
            (self.co_error_beat / self.weight) / position_variance
        } else {
            0.0
        };
        let mut early_voice = false;
        let mut late_voice = false;
        let mut voice_slope_ms_per_beat = [0.0f32; 4];
        for (family, slope_ms_per_beat) in voice_slope_ms_per_beat
            .iter_mut()
            .enumerate()
            .take(self.voice_samples.len())
        {
            if usize::from(self.voice_samples[family]) < TIMING_TREND_MIN_VOICE_SAMPLES {
                continue;
            }
            let mean = f64::from(self.voice_mean[family]);
            early_voice |= mean <= -TIMING_TREND_VOICE_CONFLICT_MS;
            late_voice |= mean >= TIMING_TREND_VOICE_CONFLICT_MS;
            let weight = f64::from(self.voice_weight[family]);
            let variance = f64::from(self.voice_m2_beat[family]) / weight;
            if weight > 0.0 && variance > MIN_POSITION_VARIANCE {
                *slope_ms_per_beat =
                    ((f64::from(self.voice_co_error[family]) / weight) / variance) as f32;
            }
        }
        TimingTrendSnapshot {
            bias_ms: self.mean_error,
            slope_ms_per_beat: slope,
            variability_ms: (self.m2_error / self.weight).max(0.0).sqrt(),
            samples: self.samples as usize,
            positions: self.positions as usize,
            position_span_beats: if self.positions > 1 {
                self.max_position - self.min_position
            } else {
                0.0
            },
            conflicting_voices: early_voice && late_voice,
            voice_samples: self.voice_samples,
            voice_bias_ms: self.voice_mean,
            voice_slope_ms_per_beat,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HitResult, Instrument};

    fn feedback(
        judgement: Judgement,
        expected: bool,
        error_ms: Option<f64>,
        beat: Option<f64>,
        confirmed: bool,
    ) -> ScoringFeedback {
        ScoringFeedback {
            result: HitResult {
                expected_id: expected.then(|| "note-1".to_string()),
                expected_beat: beat,
                expected_timestamp_ms: beat.map(|value| value * 1000.0),
                observed_ms: beat.map(|value| value * 1000.0),
                actual_timestamp_ms: beat.map(|value| value * 1000.0),
                error_ms,
                window_ms: 100.0,
                instrument: Instrument::Snare,
                midi_note: Some(38),
                judgement,
                excellent: judgement == Judgement::Perfect,
                note_score: 100.0,
                missed: judgement == Judgement::Missed,
            },
            confirmed,
        }
    }

    fn observe_series(estimator: &mut TimingTrendEstimator, errors: &[f64], start: f64, step: f64) {
        for (index, error) in errors.iter().enumerate() {
            estimator.observe(*error, start + index as f64 * step);
        }
    }

    #[test]
    fn steady_early_bias_has_no_slope() {
        let mut estimator = TimingTrendEstimator::new();
        observe_series(&mut estimator, &[-12.0; 24], 0.0, 1.0);
        let snapshot = estimator.snapshot();
        assert!((snapshot.bias_ms + 12.0).abs() < 1e-6);
        assert!(snapshot.slope_ms_per_beat.abs() < 1e-6);
        assert!(snapshot.variability_ms < 1e-6);
        assert_eq!(snapshot.samples, 24);
        assert_eq!(snapshot.direction(), TimingTrendDirection::Early);
    }

    #[test]
    fn steady_late_bias_has_no_slope() {
        let mut estimator = TimingTrendEstimator::new();
        observe_series(&mut estimator, &[15.0; 24], 0.0, 0.5);
        let snapshot = estimator.snapshot();
        assert!((snapshot.bias_ms - 15.0).abs() < 1e-6);
        assert!(snapshot.slope_ms_per_beat.abs() < 1e-6);
        assert_eq!(snapshot.direction(), TimingTrendDirection::Late);
    }

    #[test]
    fn dead_on_start_drifting_late_reports_positive_slope() {
        // Rowan's pattern: starts on the beat, then each hit is progressively
        // later as the exercise continues.
        let mut estimator = TimingTrendEstimator::new();
        let errors = (0..32).map(|index| index as f64 * 1.5).collect::<Vec<_>>();
        observe_series(&mut estimator, &errors, 0.0, 1.0);
        let snapshot = estimator.snapshot();
        assert!(snapshot.slope_ms_per_beat > 1.0, "{snapshot:?}");
        assert!(snapshot.bias_ms > 0.0);
        assert_eq!(snapshot.direction(), TimingTrendDirection::DriftingLate);
    }

    #[test]
    fn drift_recovering_reports_negative_slope() {
        let mut estimator = TimingTrendEstimator::new();
        let errors = (0..32)
            .map(|index| 40.0 - index as f64 * 1.2)
            .collect::<Vec<_>>();
        observe_series(&mut estimator, &errors, 0.0, 1.0);
        let snapshot = estimator.snapshot();
        assert!(snapshot.slope_ms_per_beat < -0.5, "{snapshot:?}");
        assert_eq!(snapshot.direction(), TimingTrendDirection::DriftingEarly);
    }

    #[test]
    fn high_variance_zero_bias_keeps_bias_near_zero() {
        let mut estimator = TimingTrendEstimator::new();
        let errors = (0..40)
            .map(|index| if index % 2 == 0 { 45.0 } else { -45.0 })
            .collect::<Vec<_>>();
        observe_series(&mut estimator, &errors, 0.0, 1.0);
        let snapshot = estimator.snapshot();
        assert!(snapshot.bias_ms.abs() < 5.0, "{snapshot:?}");
        assert!(snapshot.variability_ms > 30.0, "{snapshot:?}");
        assert_eq!(snapshot.steadiness(), TimingSteadiness::Unsteady);
        assert_ne!(snapshot.direction(), TimingTrendDirection::DriftingLate);
    }

    #[test]
    fn sparse_hits_are_finite_and_do_not_invent_a_slope() {
        let mut estimator = TimingTrendEstimator::new();
        assert_eq!(estimator.snapshot(), TimingTrendSnapshot::default());
        estimator.observe(8.0, 3.0);
        let one = estimator.snapshot();
        assert_eq!(one.samples, 1);
        assert!((one.bias_ms - 8.0).abs() < 1e-9);
        assert_eq!(one.slope_ms_per_beat, 0.0);
        assert_eq!(one.steadiness(), TimingSteadiness::Unknown);
        estimator.observe(-4.0, 4.0);
        let two = estimator.snapshot();
        assert_eq!(two.samples, 2);
        assert_eq!(two.slope_ms_per_beat, 0.0, "two points are not trusted");
        assert!(two.bias_ms.is_finite() && two.variability_ms.is_finite());
    }

    #[test]
    fn same_beat_samples_do_not_amplify_position_noise() {
        let mut estimator = TimingTrendEstimator::new();
        for error in [10.0, 20.0, 30.0, 40.0] {
            estimator.observe(error, 2.0);
        }
        assert_eq!(estimator.snapshot().slope_ms_per_beat, 0.0);
    }

    #[test]
    fn tempo_change_reset_discards_prior_trend() {
        let mut estimator = TimingTrendEstimator::new();
        observe_series(&mut estimator, &[30.0; 12], 0.0, 1.0);
        assert_ne!(estimator.snapshot(), TimingTrendSnapshot::default());
        estimator.reset();
        assert_eq!(estimator.snapshot(), TimingTrendSnapshot::default());
        assert!(estimator.is_empty());
    }

    #[test]
    fn pause_resume_reset_discards_prior_trend() {
        let mut estimator = TimingTrendEstimator::new();
        observe_series(&mut estimator, &[-20.0; 10], 0.0, 1.0);
        estimator.reset(); // pause
        assert_eq!(estimator.samples(), 0);
        observe_series(&mut estimator, &[5.0; 10], 10.0, 1.0);
        estimator.reset(); // resume starts a fresh segment
        assert_eq!(estimator.samples(), 0);
    }

    #[test]
    fn simultaneous_chord_notes_share_one_position() {
        let mut estimator = TimingTrendEstimator::new();
        // Four notes of one chord, then one note a beat later.
        for _ in 0..4 {
            estimator.observe(5.0, 2.0);
        }
        estimator.observe(5.0, 3.0);
        let snapshot = estimator.snapshot();
        assert_eq!(snapshot.samples, 5);
        assert_eq!(snapshot.positions, 2);
        assert!((snapshot.position_span_beats - 1.0).abs() < 1e-9);
    }

    #[test]
    fn opposing_voice_means_are_reported_as_conflicting() {
        let mut estimator = TimingTrendEstimator::new();
        for beat in 0..6 {
            estimator.observe(0.0, beat as f64);
        }
        for beat in 0..3 {
            estimator.observe_voice(30.0, f64::from(beat), Instrument::Kick);
        }
        for beat in 0..3 {
            estimator.observe_voice(-30.0, f64::from(beat), Instrument::ClosedHat);
        }
        assert!(estimator.snapshot().conflicting_voices);
    }

    #[test]
    fn agreeing_voices_are_not_reported_as_conflicting() {
        let mut estimator = TimingTrendEstimator::new();
        for beat in 0..6 {
            estimator.observe(0.0, beat as f64);
        }
        for beat in 0..3 {
            estimator.observe_voice(20.0, f64::from(beat), Instrument::Kick);
            estimator.observe_voice(24.0, f64::from(beat), Instrument::ClosedHat);
        }
        assert!(!estimator.snapshot().conflicting_voices);
    }

    #[test]
    fn noncontiguous_bar_positions_keep_the_trend() {
        let mut estimator = TimingTrendEstimator::new();
        // Bars 2, 3 and 5 selected: positions jump but the signed bias holds.
        for beat in [4.0, 5.0, 6.0, 7.0, 12.0, 13.0, 14.0, 15.0] {
            estimator.observe(18.0, beat);
        }
        let snapshot = estimator.snapshot();
        assert!((snapshot.bias_ms - 18.0).abs() < 1e-6);
        assert!(snapshot.slope_ms_per_beat.abs() < 1e-6);
        assert_eq!(snapshot.samples, 8);
    }

    #[test]
    fn only_confirmed_matched_hits_update_the_estimator() {
        let mut estimator = TimingTrendEstimator::new();
        // Provisional judgement: ignored.
        assert!(!estimator.observe_feedback(&feedback(
            Judgement::Perfect,
            true,
            Some(5.0),
            Some(1.0),
            false
        )));
        // Extra: no expected note.
        assert!(!estimator.observe_feedback(&feedback(Judgement::Extra, false, None, None, true)));
        // Wrong instrument: no expected note.
        assert!(!estimator.observe_feedback(&feedback(
            Judgement::WrongInstrument,
            false,
            None,
            None,
            true
        )));
        // Missed: expected note but no timing error.
        assert!(!estimator.observe_feedback(&feedback(
            Judgement::Missed,
            true,
            None,
            Some(2.0),
            true
        )));
        assert_eq!(estimator.samples(), 0);

        // Confirmed matched hits do update, across each matched judgement.
        for judgement in [
            Judgement::Perfect,
            Judgement::Good,
            Judgement::Early,
            Judgement::Late,
        ] {
            assert!(estimator.observe_feedback(&feedback(
                judgement,
                true,
                Some(10.0),
                Some(3.0),
                true
            )));
        }
        assert_eq!(estimator.samples(), 4);
        assert!((estimator.snapshot().bias_ms - 10.0).abs() < 1e-6);
    }

    #[test]
    fn non_finite_samples_are_ignored() {
        let mut estimator = TimingTrendEstimator::new();
        estimator.observe(f64::NAN, 1.0);
        estimator.observe(10.0, f64::INFINITY);
        assert_eq!(estimator.samples(), 0);
        assert_eq!(estimator.snapshot(), TimingTrendSnapshot::default());
    }

    #[test]
    fn update_is_bounded_constant_state_and_work() {
        // Every field is a scalar, so the state size is a compile-time
        // constant and cannot grow with history length. One million updates
        // stay finite and keep the same footprint: work per sample is fixed.
        let mut estimator = TimingTrendEstimator::new();
        let footprint = std::mem::size_of_val(&estimator);
        assert!(
            footprint <= 192,
            "unexpected heap or oversized state: {footprint}"
        );
        for index in 0..1_000_000u64 {
            estimator.observe(((index % 41) as f64) - 20.0, (index % 10_000) as f64 / 4.0);
        }
        assert_eq!(std::mem::size_of_val(&estimator), footprint);
        let snapshot = estimator.snapshot();
        assert_eq!(snapshot.samples, 1_000_000);
        assert!(snapshot.bias_ms.is_finite());
        assert!(snapshot.slope_ms_per_beat.is_finite());
        assert!(snapshot.variability_ms.is_finite());
    }
}
