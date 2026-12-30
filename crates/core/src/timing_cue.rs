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

use crate::timing_trend::{TIMING_TREND_MIN_VOICE_SAMPLES, TimingTrendSnapshot};

/// Signed bias (milliseconds) needed to consider showing a cue.
pub const TIMING_CUE_ENTER_BIAS_MS: f64 = 12.0;

/// Signed bias at or below which an active cue clears. Keeping this below the
/// enter threshold is the hysteresis band.
pub const TIMING_CUE_EXIT_BIAS_MS: f64 = 6.0;

/// Slope magnitude (milliseconds per beat) that counts as real drift. Speed
/// language is reserved for drift: a stable offset gets a placement cue.
pub const TIMING_CUE_DRIFT_SLOPE_MS_PER_BEAT: f64 = 0.5;

/// Independent musical positions needed before any cue can appear.
pub const TIMING_CUE_MIN_POSITIONS: usize = 6;

/// Positions must span at least this many beats, so a burst inside one beat
/// cannot qualify.
pub const TIMING_CUE_MIN_POSITION_SPAN_BEATS: f64 = 2.0;

/// Consecutive qualifying updates needed before entering a cue.
pub const TIMING_CUE_ENTER_HITS: usize = 3;

/// Hits an active cue stays put before it may clear or flip.
pub const TIMING_CUE_MIN_DWELL_HITS: usize = 4;

/// Above this spread the evidence is too unstable for a speed instruction.
pub const TIMING_CUE_MAX_VARIABILITY_MS: f64 = 30.0;

/// The coaching direction shown to the player.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TimingCue {
    #[default]
    Neutral,
    /// Hits trend early: the player is ahead of the beat.
    Rushing,
    /// Hits trend late: the player is behind the beat.
    Dragging,
    /// A stable offset with no demonstrated drift: correct placement, not speed.
    Placement,
}

impl TimingCue {
    /// Action-first instruction, the part the player should act on.
    pub fn action(self) -> &'static str {
        match self {
            Self::Neutral => "",
            Self::Rushing => "Ease back",
            Self::Dragging => "Pick up",
            Self::Placement => "Match the pulse",
        }
    }

    /// The observed direction behind a speed instruction.
    pub fn cause(self) -> &'static str {
        match self {
            Self::Rushing => "Rushing",
            Self::Dragging => "Dragging",
            Self::Neutral | Self::Placement => "",
        }
    }

    /// Plain-language visible label. No statistics jargon and no millisecond
    /// readout.
    pub fn label(self) -> &'static str {
        match self {
            Self::Neutral => "",
            Self::Rushing => "Ease back · Rushing",
            Self::Dragging => "Pick up · Dragging",
            Self::Placement => "Match the pulse",
        }
    }

    /// Polite live-region announcement, empty while neutral so entering a mode
    /// or clearing a cue never announces stale text. It carries the same
    /// instruction as the visible label.
    pub fn announcement(self) -> &'static str {
        match self {
            Self::Neutral => "",
            Self::Rushing => "Ease back. Rushing.",
            Self::Dragging => "Pick up. Dragging.",
            Self::Placement => "Match the pulse.",
        }
    }

    /// Stable value for a presentation attribute.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Rushing => "rushing",
            Self::Dragging => "dragging",
            Self::Placement => "placement",
        }
    }

    pub fn is_active(self) -> bool {
        self != Self::Neutral
    }

    /// Whether this cue asks the player to change speed rather than placement.
    pub fn is_speed(self) -> bool {
        matches!(self, Self::Rushing | Self::Dragging)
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
    /// Entering needs sustained, qualified evidence: independent positions
    /// spanning at least two beats, and three consecutive updates agreeing on
    /// the same instruction. Leaving needs either a bias inside the exit band
    /// or a sustained different direction, and an active cue always dwells
    /// first.
    pub fn observe(&mut self, snapshot: TimingTrendSnapshot) -> TimingCue {
        if snapshot.positions < TIMING_CUE_MIN_POSITIONS
            || snapshot.position_span_beats < TIMING_CUE_MIN_POSITION_SPAN_BEATS
        {
            self.candidate = TimingCue::Neutral;
            self.candidate_hits = 0;
            return self.active;
        }
        let direction = classify(snapshot);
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

/// Instruction a qualified snapshot justifies.
///
/// Speed language needs demonstrated drift in the same direction as the
/// current offset. A stable offset - or one already returning towards zero -
/// only justifies a placement instruction, and conflicting instrument
/// directions withhold any whole-player speed command.
fn classify(snapshot: TimingTrendSnapshot) -> TimingCue {
    let magnitude = snapshot.bias_ms.abs();
    if magnitude < TIMING_CUE_ENTER_BIAS_MS {
        return TimingCue::Neutral;
    }
    // A pooled slope can come from a fixed placement difference between
    // voices rather than from a player speeding up. Speed language therefore
    // needs drift measured inside one voice, in the pooled direction
    // (issue 774).
    let within_voice_drift = (0..snapshot.voice_samples.len()).any(|family| {
        usize::from(snapshot.voice_samples[family]) >= TIMING_TREND_MIN_VOICE_SAMPLES
            && snapshot.voice_slope_ms_per_beat[family].is_finite()
            && f64::from(snapshot.voice_slope_ms_per_beat[family]).abs()
                >= TIMING_CUE_DRIFT_SLOPE_MS_PER_BEAT
            && snapshot.voice_slope_ms_per_beat[family].is_sign_positive()
                == snapshot.bias_ms.is_sign_positive()
    });
    let drifting = !snapshot.conflicting_voices
        && snapshot.has_reliable_slope()
        && snapshot.slope_ms_per_beat.abs() >= TIMING_CUE_DRIFT_SLOPE_MS_PER_BEAT
        && snapshot.slope_ms_per_beat.signum() == snapshot.bias_ms.signum()
        && within_voice_drift
        && snapshot.variability_ms <= TIMING_CUE_MAX_VARIABILITY_MS
        && snapshot.variability_ms <= magnitude * 2.0;
    if drifting {
        return if snapshot.bias_ms > 0.0 {
            TimingCue::Dragging
        } else {
            TimingCue::Rushing
        };
    }
    TimingCue::Placement
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(bias_ms: f64, slope: f64, variability: f64, samples: usize) -> TimingTrendSnapshot {
        // A synthetic trend describes one voice moving with the pooled series, so
        // speed-language tests also satisfy the within-voice drift gate.
        let mut snapshot = TimingTrendSnapshot {
            bias_ms,
            slope_ms_per_beat: slope,
            variability_ms: variability,
            samples,
            positions: samples,
            position_span_beats: samples.saturating_sub(1) as f64,
            conflicting_voices: false,
            ..TimingTrendSnapshot::default()
        };
        snapshot.voice_samples[0] = samples.min(usize::from(u16::MAX)) as u16;
        snapshot.voice_bias_ms[0] = bias_ms as f32;
        snapshot.voice_slope_ms_per_beat[0] = slope as f32;
        snapshot
    }

    fn at_positions(
        bias_ms: f64,
        slope: f64,
        variability: f64,
        positions: usize,
        span: f64,
    ) -> TimingTrendSnapshot {
        TimingTrendSnapshot {
            positions,
            position_span_beats: span,
            ..snapshot(bias_ms, slope, variability, positions)
        }
    }

    fn snare_feedback(error_ms: f64, beat: f64) -> crate::ScoringFeedback {
        feedback(error_ms, beat, crate::Instrument::Snare)
    }

    fn feedback(error_ms: f64, beat: f64, instrument: crate::Instrument) -> crate::ScoringFeedback {
        crate::ScoringFeedback {
            result: crate::HitResult {
                expected_id: Some("note".into()),
                expected_beat: Some(beat),
                expected_timestamp_ms: Some(beat * 1_000.0),
                observed_ms: Some(beat * 1_000.0),
                actual_timestamp_ms: Some(beat * 1_000.0),
                error_ms: Some(error_ms),
                window_ms: 100.0,
                instrument,
                midi_note: Some(38),
                judgement: crate::Judgement::Late,
                excellent: false,
                note_score: 60.0,
                missed: false,
            },
            confirmed: true,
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
    fn no_cue_before_minimum_positions() {
        let mut state = TimingCueState::new();
        let sparse = snapshot(60.0, 8.0, 2.0, TIMING_CUE_MIN_POSITIONS - 1);
        assert_eq!(observe_repeated(&mut state, sparse, 50), TimingCue::Neutral);
    }

    #[test]
    fn positions_must_span_two_beats() {
        let mut state = TimingCueState::new();
        // Six positions crammed inside one beat, however strong the bias.
        let cramped = at_positions(60.0, 8.0, 2.0, TIMING_CUE_MIN_POSITIONS, 1.0);
        assert_eq!(
            observe_repeated(&mut state, cramped, 50),
            TimingCue::Neutral
        );
    }

    #[test]
    fn a_simultaneous_chord_cannot_supply_several_positions() {
        // Eight note results at one position still leave a single position.
        let mut state = TimingCueState::new();
        let chord = at_positions(60.0, 8.0, 2.0, 1, 0.0);
        assert_eq!(observe_repeated(&mut state, chord, 50), TimingCue::Neutral);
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
    fn a_stable_late_offset_gets_placement_not_speed() {
        let mut state = TimingCueState::new();
        // Flat +30 ms: the offset is real but nothing shows the player losing
        // ground, so "speed up" would be wrong.
        let flat_late = snapshot(30.0, 0.0, 4.0, 10);
        assert_eq!(
            observe_repeated(&mut state, flat_late, 3),
            TimingCue::Placement
        );
    }

    #[test]
    fn a_stable_early_offset_gets_placement_not_speed() {
        let mut state = TimingCueState::new();
        let flat_early = snapshot(-30.0, 0.0, 4.0, 10);
        assert_eq!(
            observe_repeated(&mut state, flat_early, 3),
            TimingCue::Placement
        );
    }

    #[test]
    fn a_bias_returning_towards_zero_never_reissues_the_old_direction() {
        let mut state = TimingCueState::new();
        // Late offset but already improving: placement, never "Pick up".
        let recovering = snapshot(30.0, -5.0, 12.0, 10);
        for _ in 0..40 {
            assert!(!state.observe(recovering).is_speed());
        }
    }

    #[test]
    fn conflicting_voices_withhold_a_whole_player_speed_command() {
        let mut state = TimingCueState::new();
        let conflicting = TimingTrendSnapshot {
            conflicting_voices: true,
            ..snapshot(40.0, 3.0, 8.0, 12)
        };
        for _ in 0..40 {
            assert!(!state.observe(conflicting).is_speed());
        }
    }

    #[test]
    fn unstable_evidence_withholds_speed_language() {
        let mut state = TimingCueState::new();
        // A strong mean from one outlier carries too much spread to act on.
        let noisy = snapshot(18.0, 3.0, 45.0, 12);
        for _ in 0..40 {
            assert!(!state.observe(noisy).is_speed());
        }
    }

    #[test]
    fn alternating_errors_produce_no_whole_player_speed_command() {
        let mut estimator = crate::timing_trend::TimingTrendEstimator::new();
        let mut state = TimingCueState::new();
        for index in 0..40 {
            let error = if index % 2 == 0 { 40.0 } else { -40.0 };
            estimator.observe(error, index as f64);
            assert!(!state.observe(estimator.snapshot()).is_speed());
        }
    }

    #[test]
    fn drifting_series_of_sixteen_quarter_notes_enters_rushing_and_dragging() {
        let cue_for = |step: f64| {
            let mut estimator = crate::timing_trend::TimingTrendEstimator::new();
            let mut state = TimingCueState::new();
            let mut cue = TimingCue::Neutral;
            for index in 0..16 {
                estimator.observe_feedback(&snare_feedback(step * index as f64, index as f64));
                cue = state.observe(estimator.snapshot());
            }
            cue
        };
        // 0, -3, ... -45 ms: increasingly early.
        assert_eq!(cue_for(-3.0), TimingCue::Rushing);
        // Mirrored sign: increasingly late.
        assert_eq!(cue_for(3.0), TimingCue::Dragging);
    }

    #[test]
    fn placement_then_drift_promotes_to_speed() {
        let mut estimator = crate::timing_trend::TimingTrendEstimator::new();
        let mut state = TimingCueState::new();
        for index in 0..14 {
            estimator.observe_feedback(&snare_feedback(30.0, index as f64));
            state.observe(estimator.snapshot());
        }
        assert_eq!(state.cue(), TimingCue::Placement);
        let mut cue = TimingCue::Placement;
        for index in 0..24 {
            estimator.observe_feedback(&snare_feedback(index as f64 * 3.0, (14 + index) as f64));
            cue = state.observe(estimator.snapshot());
        }
        assert_eq!(cue, TimingCue::Dragging, "{:?}", estimator.snapshot());
    }

    #[test]
    fn a_between_voice_baseline_shift_is_not_rushing() {
        // Issue 774: at 120 BPM play a bar of eighths on kick at exactly 3 ms
        // early, then a bar on snare at exactly 55 ms early. Neither voice
        // drifts, so a pooled slope from the fixed placement difference must
        // not become a whole-player speed instruction.
        use crate::Instrument;
        let mut estimator = crate::timing_trend::TimingTrendEstimator::new();
        let mut state = TimingCueState::new();
        let mut cue = TimingCue::Neutral;
        for beat in 0..8 {
            estimator.observe_feedback(&feedback(-3.0, f64::from(beat), Instrument::Kick));
            cue = state.observe(estimator.snapshot());
        }
        for beat in 8..16 {
            estimator.observe_feedback(&feedback(-55.0, f64::from(beat), Instrument::Snare));
            cue = state.observe(estimator.snapshot());
        }
        let snapshot = estimator.snapshot();
        assert!(
            snapshot
                .voice_slope(crate::timing_trend::TimingVoice::Kick)
                .abs()
                < 0.01
        );
        assert!(
            snapshot
                .voice_slope(crate::timing_trend::TimingVoice::Snare)
                .abs()
                < 0.01
        );
        assert!(
            snapshot.slope_ms_per_beat < 0.0,
            "the pooled slope shifts: {snapshot:?}"
        );
        assert_eq!(cue, TimingCue::Placement, "{snapshot:?}");
        assert!(!cue.is_speed());
    }

    #[test]
    fn true_within_voice_drift_still_asks_for_speed() {
        // Positive control for issue 774: one voice really does speed up.
        let mut estimator = crate::timing_trend::TimingTrendEstimator::new();
        let mut state = TimingCueState::new();
        let mut cue = TimingCue::Neutral;
        for index in 0..16 {
            let error = -(index as f64) * 2.0;
            estimator.observe_feedback(&snare_feedback(error, f64::from(index)));
            cue = state.observe(estimator.snapshot());
        }
        assert_eq!(cue, TimingCue::Rushing, "{:?}", estimator.snapshot());
    }

    #[test]
    fn flat_thirty_millisecond_offset_asks_for_placement() {
        let mut estimator = crate::timing_trend::TimingTrendEstimator::new();
        let mut state = TimingCueState::new();
        let mut cue = TimingCue::Neutral;
        for index in 0..16 {
            estimator.observe(30.0, index as f64);
            cue = state.observe(estimator.snapshot());
        }
        assert_eq!(cue, TimingCue::Placement);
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
    fn prior_coach_use_does_not_change_performance_scoring() {
        use crate::{
            Articulation, ExpectedHit, Hand, InputSource, Instrument, ObservedHit,
            performance_rating, score_session,
        };

        // One deterministic fixture: sixteen quarter notes with a growing late
        // error, so the Coach has a real drift to react to.
        let expected = (0..16)
            .map(|index| ExpectedHit {
                id: format!("note-{index}"),
                tick: index * 480,
                beat: index as f64,
                notation_beat: index as f64,
                raw_duration_ticks: Some(240),
                notation_duration_beats: 1.0,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                accent: false,
                grace: false,
                hand: Hand::Unknown,
                channel: 9,
                note: 38,
            })
            .collect::<Vec<_>>();
        let observed = expected
            .iter()
            .enumerate()
            .map(|(index, hit)| ObservedHit {
                timestamp_ms: hit.beat * 1000.0 + 12.0 + index as f64 * 3.0,
                instrument: hit.instrument,
                articulation: hit.articulation,
                velocity: 100,
                source: InputSource::Demo,
                raw_note: Some(38),
                raw_channel: Some(9),
            })
            .collect::<Vec<_>>();

        let without_coach = score_session(&expected, &observed, 60.0, 0.0, 0.0);
        // Replay the same confirmed results through the Coach's own trend and
        // cue state, leaving it warm (an active instruction) before scoring the
        // identical fixture again.
        let mut trend = crate::timing_trend::TimingTrendEstimator::new();
        let mut cue = TimingCueState::new();
        for result in &without_coach.results {
            if let (Some(error), Some(beat)) = (result.error_ms, result.expected_beat) {
                trend.observe(error, beat);
                cue.observe(trend.snapshot());
            }
        }
        assert!(
            cue.cue().is_active(),
            "coach state stayed cold: {:?}",
            cue.cue()
        );
        let with_coach = score_session(&expected, &observed, 60.0, 0.0, 0.0);

        // Coach state is observational only: judgements, canonical score,
        // timing statistics and the derived star rating are identical.
        assert_eq!(without_coach, with_coach);
        assert_eq!(
            performance_rating(&without_coach),
            performance_rating(&with_coach)
        );
    }

    #[test]
    fn labels_are_action_first_plain_and_neutral_is_silent() {
        assert_eq!(TimingCue::Neutral.label(), "");
        assert_eq!(TimingCue::Neutral.announcement(), "");
        assert_eq!(TimingCue::Rushing.label(), "Ease back · Rushing");
        assert_eq!(TimingCue::Dragging.label(), "Pick up · Dragging");
        assert_eq!(TimingCue::Placement.label(), "Match the pulse");
        // Visible and spoken instructions agree.
        assert_eq!(TimingCue::Rushing.announcement(), "Ease back. Rushing.");
        assert_eq!(TimingCue::Dragging.announcement(), "Pick up. Dragging.");
        assert_eq!(TimingCue::Placement.announcement(), "Match the pulse.");
        assert!(!TimingCue::Rushing.announcement().contains("ms"));
        assert!(!TimingCue::Dragging.announcement().contains("bias"));
        assert!(!TimingCue::Rushing.is_speed() || TimingCue::Rushing.action() == "Ease back");
    }
}
