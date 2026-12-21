//! Hysteretic rushing/dragging coaching cue (issue 533).
//!
//! The signed timing-trend estimator ([`crate::timing_trend`]) reports a mean
//! signed error, a slope against musical position and a spread. This module
//! turns that snapshot into one plain-language cue - [`TimingCue::Rushing`] or
//! [`TimingCue::Dragging`] - with hysteresis, a minimum sample count and a
//! minimum dwell so the overlay cannot flicker around a threshold.
//!
//! It owns no rendering, audio, transport or scoring behaviour. The state
//! machine is a handful of scalars updated once per confirmed matched hit, so
//! the coaching overlay adds no per-hit allocation or DOM work: the caller
//! only publishes a cue when the returned state actually changes.

use crate::timing_trend::TimingTrendSnapshot;

/// Signed bias (milliseconds) needed to consider showing a cue.
pub const TIMING_CUE_ENTER_BIAS_MS: f64 = 12.0;

/// A larger signed bias that is enough on its own, without slope agreement.
pub const TIMING_CUE_STRONG_BIAS_MS: f64 = 24.0;

/// Signed bias at or below which an active cue clears. Keeping this below the
/// enter threshold is the hysteresis band.
pub const TIMING_CUE_EXIT_BIAS_MS: f64 = 6.0;

/// Slope magnitude (milliseconds per beat) that counts as agreeing with the
/// bias direction.
pub const TIMING_CUE_SLOPE_AGREE_MS_PER_BEAT: f64 = 0.5;

/// Confirmed matched hits needed before any cue can appear.
pub const TIMING_CUE_MIN_SAMPLES: usize = 6;

/// Consecutive qualifying hits needed before entering a cue.
pub const TIMING_CUE_ENTER_HITS: usize = 3;

/// Hits an active cue stays put before it may clear or flip.
pub const TIMING_CUE_MIN_DWELL_HITS: usize = 4;

/// The coaching direction shown to the player.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TimingCue {
    #[default]
    Neutral,
    /// Hits trend early: the player is ahead of the beat.
    Rushing,
    /// Hits trend late: the player is behind the beat.
    Dragging,
}

impl TimingCue {
    /// Plain-language label. No statistics jargon and no millisecond readout.
    pub fn label(self) -> &'static str {
        match self {
            Self::Neutral => "",
            Self::Rushing => "Rushing",
            Self::Dragging => "Dragging",
        }
    }

    /// Polite live-region announcement, empty while neutral so entering a mode
    /// or clearing a cue never announces stale text.
    pub fn announcement(self) -> &'static str {
        match self {
            Self::Neutral => "",
            Self::Rushing => "Rushing. Ease back.",
            Self::Dragging => "Dragging. Push on.",
        }
    }

    /// Stable value for a presentation attribute.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Rushing => "rushing",
            Self::Dragging => "dragging",
        }
    }

    pub fn is_active(self) -> bool {
        self != Self::Neutral
    }
}

/// Hysteretic cue state machine driven by successive trend snapshots.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TimingCueState {
    active: TimingCue,
    candidate: TimingCue,
    candidate_hits: usize,
    active_hits: usize,
}

impl TimingCueState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Current cue without changing state.
    pub fn cue(&self) -> TimingCue {
        self.active
    }

    /// Discard all history and clear the cue. Used at attempt-lifecycle
    /// boundaries, including count-in, so no cue survives into a new segment.
    pub fn reset(&mut self) -> TimingCue {
        *self = Self::default();
        self.active
    }

    /// Feed one trend snapshot and return the (possibly unchanged) cue.
    ///
    /// Entering needs sustained evidence: a bias beyond the enter threshold
    /// with an agreeing slope, or a bias beyond the stronger threshold alone.
    /// Leaving needs either a bias inside the exit band or a sustained
    /// opposite direction, and an active cue always dwells first.
    pub fn observe(&mut self, snapshot: TimingTrendSnapshot) -> TimingCue {
        if snapshot.samples < TIMING_CUE_MIN_SAMPLES {
            self.candidate = TimingCue::Neutral;
            self.candidate_hits = 0;
            return self.active;
        }
        let direction = enter_direction(snapshot);
        if self.active == TimingCue::Neutral {
            if direction == TimingCue::Neutral {
                self.candidate = TimingCue::Neutral;
                self.candidate_hits = 0;
                return self.active;
            }
            if direction == self.candidate {
                self.candidate_hits = self.candidate_hits.saturating_add(1);
            } else {
                self.candidate = direction;
                self.candidate_hits = 1;
            }
            if self.candidate_hits >= TIMING_CUE_ENTER_HITS {
                self.active = direction;
                self.active_hits = 0;
                self.candidate = TimingCue::Neutral;
                self.candidate_hits = 0;
            }
            return self.active;
        }

        self.active_hits = self.active_hits.saturating_add(1);
        if self.active_hits < TIMING_CUE_MIN_DWELL_HITS {
            return self.active;
        }
        let inside_exit_band = snapshot.bias_ms.abs() <= TIMING_CUE_EXIT_BIAS_MS;
        let opposite = direction != TimingCue::Neutral && direction != self.active;
        if inside_exit_band || opposite {
            self.active = TimingCue::Neutral;
            self.active_hits = 0;
            self.candidate = TimingCue::Neutral;
            self.candidate_hits = 0;
        }
        self.active
    }
}

/// Direction a snapshot is strong enough to enter, if any.
fn enter_direction(snapshot: TimingTrendSnapshot) -> TimingCue {
    let magnitude = snapshot.bias_ms.abs();
    if magnitude < TIMING_CUE_ENTER_BIAS_MS {
        return TimingCue::Neutral;
    }
    let strong = magnitude >= TIMING_CUE_STRONG_BIAS_MS;
    let slope_agrees = snapshot.has_reliable_slope()
        && if snapshot.bias_ms > 0.0 {
            snapshot.slope_ms_per_beat >= TIMING_CUE_SLOPE_AGREE_MS_PER_BEAT
        } else {
            snapshot.slope_ms_per_beat <= -TIMING_CUE_SLOPE_AGREE_MS_PER_BEAT
        };
    if !strong && !slope_agrees {
        return TimingCue::Neutral;
    }
    if snapshot.bias_ms > 0.0 {
        TimingCue::Dragging
    } else {
        TimingCue::Rushing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(bias_ms: f64, slope: f64, variability: f64, samples: usize) -> TimingTrendSnapshot {
        TimingTrendSnapshot {
            bias_ms,
            slope_ms_per_beat: slope,
            variability_ms: variability,
            samples,
        }
    }

    fn observe_repeated(
        state: &mut TimingCueState,
        value: TimingTrendSnapshot,
        times: usize,
    ) -> TimingCue {
        let mut cue = state.cue();
        for _ in 0..times {
            cue = state.observe(value);
        }
        cue
    }

    #[test]
    fn no_cue_before_minimum_matched_hits() {
        let mut state = TimingCueState::new();
        let sparse = snapshot(60.0, 8.0, 2.0, TIMING_CUE_MIN_SAMPLES - 1);
        assert_eq!(observe_repeated(&mut state, sparse, 50), TimingCue::Neutral);
    }

    #[test]
    fn sustained_late_bias_with_agreeing_slope_enters_dragging() {
        let mut state = TimingCueState::new();
        let drifting_late = snapshot(15.0, 1.5, 8.0, 10);
        assert_eq!(state.observe(drifting_late), TimingCue::Neutral);
        assert_eq!(state.observe(drifting_late), TimingCue::Neutral);
        assert_eq!(state.observe(drifting_late), TimingCue::Dragging);
    }

    #[test]
    fn sustained_early_bias_with_agreeing_slope_enters_rushing() {
        let mut state = TimingCueState::new();
        let drifting_early = snapshot(-15.0, -1.5, 8.0, 10);
        assert_eq!(
            observe_repeated(&mut state, drifting_early, 3),
            TimingCue::Rushing
        );
    }

    #[test]
    fn strong_bias_enters_without_slope_agreement() {
        let mut state = TimingCueState::new();
        // Improving (negative slope) but still far late: the magnitude alone
        // is actionable.
        let strongly_late = snapshot(30.0, -5.0, 12.0, 10);
        assert_eq!(
            observe_repeated(&mut state, strongly_late, 3),
            TimingCue::Dragging
        );
    }

    #[test]
    fn moderate_bias_without_agreeing_slope_stays_neutral() {
        let mut state = TimingCueState::new();
        let wobble = snapshot(15.0, 0.0, 25.0, 10);
        assert_eq!(observe_repeated(&mut state, wobble, 30), TimingCue::Neutral);
    }

    #[test]
    fn high_variance_zero_bias_produces_no_cue() {
        let mut state = TimingCueState::new();
        let noisy = snapshot(2.0, 0.0, 80.0, 40);
        assert_eq!(observe_repeated(&mut state, noisy, 40), TimingCue::Neutral);
    }

    #[test]
    fn alternating_values_around_enter_threshold_do_not_flicker() {
        let mut state = TimingCueState::new();
        for index in 0..40 {
            let bias = if index % 2 == 0 { 11.9 } else { 12.1 };
            state.observe(snapshot(bias, 1.0, 5.0, 10));
        }
        assert_eq!(state.cue(), TimingCue::Neutral);
    }

    #[test]
    fn hysteresis_keeps_cue_between_exit_and_enter() {
        let mut state = TimingCueState::new();
        observe_repeated(&mut state, snapshot(30.0, 2.0, 5.0, 10), 3);
        assert_eq!(state.cue(), TimingCue::Dragging);
        // Above the exit band but below the enter threshold: stay put.
        assert_eq!(
            observe_repeated(&mut state, snapshot(8.0, 0.0, 5.0, 12), 20),
            TimingCue::Dragging
        );
    }

    #[test]
    fn cue_clears_below_exit_threshold_after_minimum_dwell() {
        let mut state = TimingCueState::new();
        observe_repeated(&mut state, snapshot(30.0, 2.0, 5.0, 10), 3);
        let recovered = snapshot(3.0, 0.0, 5.0, 15);
        assert_eq!(
            observe_repeated(&mut state, recovered, TIMING_CUE_MIN_DWELL_HITS - 1),
            TimingCue::Dragging
        );
        assert_eq!(state.observe(recovered), TimingCue::Neutral);
    }

    #[test]
    fn opposite_direction_requires_dwell_then_reenters() {
        let mut state = TimingCueState::new();
        observe_repeated(&mut state, snapshot(30.0, 2.0, 5.0, 10), 3);
        assert_eq!(state.cue(), TimingCue::Dragging);
        let rushing = snapshot(-30.0, -2.0, 5.0, 14);
        for _ in 0..TIMING_CUE_MIN_DWELL_HITS - 1 {
            state.observe(rushing);
        }
        assert_eq!(state.cue(), TimingCue::Dragging, "dwell holds the old cue");
        assert_eq!(state.observe(rushing), TimingCue::Neutral);
        assert_eq!(observe_repeated(&mut state, rushing, 3), TimingCue::Rushing);
    }

    #[test]
    fn reset_clears_the_cue_and_its_pending_candidate() {
        let mut state = TimingCueState::new();
        observe_repeated(&mut state, snapshot(30.0, 2.0, 5.0, 10), 3);
        assert_eq!(state.cue(), TimingCue::Dragging);
        assert_eq!(state.reset(), TimingCue::Neutral);
        assert_eq!(state.cue(), TimingCue::Neutral);
        // A stale candidate streak cannot finish after the reset.
        let rushing = snapshot(-30.0, -2.0, 5.0, 10);
        assert_eq!(observe_repeated(&mut state, rushing, 2), TimingCue::Neutral);
        state.reset();
        assert_eq!(observe_repeated(&mut state, rushing, 2), TimingCue::Neutral);
        assert_eq!(state.observe(rushing), TimingCue::Rushing);
    }

    #[test]
    fn labels_are_plain_and_neutral_is_silent() {
        assert_eq!(TimingCue::Neutral.label(), "");
        assert_eq!(TimingCue::Neutral.announcement(), "");
        assert_eq!(TimingCue::Rushing.label(), "Rushing");
        assert_eq!(TimingCue::Dragging.label(), "Dragging");
        assert!(!TimingCue::Rushing.announcement().contains("ms"));
        assert!(!TimingCue::Dragging.announcement().contains("bias"));
    }
}
