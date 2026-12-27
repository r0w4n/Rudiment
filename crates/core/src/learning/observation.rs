//! Learning observations: what the practice engines report, not what it means.
//!
//! These types are a read-only projection of evidence the canonical scoring
//! engine already produced. They carry the actual conditions of an attempt
//! (tempo, metronome support, practice-only tolerance, material safety cap) so
//! that later conclusions about competence can never be detached from the
//! circumstances under which they were demonstrated.

use crate::practice::{BeatPattern, BeatState, ClickMix, GapCycle};
use crate::{Articulation, Hand, HitResult, Instrument, Judgement, ScoringConfig};

/// Inclusive range of source bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BarRange {
    pub start: usize,
    pub end: usize,
}

impl BarRange {
    /// Normalise so `start <= end`.
    pub fn new(start: usize, end: usize) -> Self {
        if start <= end {
            Self { start, end }
        } else {
            Self {
                start: end,
                end: start,
            }
        }
    }

    pub fn len(self) -> usize {
        self.end.saturating_sub(self.start) + 1
    }

    /// A normalised inclusive range always contains at least one bar.
    pub fn is_empty(self) -> bool {
        false
    }

    pub fn contains(self, bar: usize) -> bool {
        (self.start..=self.end).contains(&bar)
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.start <= other.end && other.start <= self.end
    }

    pub fn merge(self, other: Self) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    /// Truncate to at most `max_bars`, keeping the beginning of the range.
    pub fn capped(self, max_bars: usize) -> Self {
        let max_bars = max_bars.max(1);
        Self {
            start: self.start,
            end: self.end.min(self.start + max_bars - 1),
        }
    }

    pub fn bars(self) -> impl Iterator<Item = usize> {
        self.start..=self.end
    }
}

/// Metronome support active during an attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MetronomeSupport {
    Off,
    /// One click per beat.
    Click,
    /// A click on each performed subdivision.
    Subdivision,
}

impl MetronomeSupport {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Click => "click",
            Self::Subdivision => "subdivided click",
        }
    }
}

/// Canonical scoring windows in effect for an attempt.
///
/// Copied from [`ScoringConfig`] so an observation records the fixed standard
/// under which it was judged. Practice-only tolerance never changes these.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanonicalWindows {
    pub perfect_ms: f64,
    pub good_ms: f64,
    pub match_ms: f64,
}

impl Default for CanonicalWindows {
    fn default() -> Self {
        let config = ScoringConfig::default();
        Self::from_config(config)
    }
}

impl CanonicalWindows {
    pub fn from_config(config: ScoringConfig) -> Self {
        Self {
            perfect_ms: config.perfect_ms,
            good_ms: config.good_ms,
            match_ms: config.match_ms,
        }
    }

    pub fn classify(self, error_ms: f64) -> Judgement {
        ScoringConfig {
            perfect_ms: self.perfect_ms,
            good_ms: self.good_ms,
            match_ms: self.match_ms,
            ..ScoringConfig::default()
        }
        .classify(error_ms)
    }
}

/// Conditions under which an attempt was performed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PracticeConditions {
    pub bpm: f64,
    pub metronome: MetronomeSupport,
    /// Practice-only feedback tolerance. Never the canonical match window.
    pub practice_tolerance_ms: f64,
    /// Safety cap for the material at this tempo, from
    /// [`crate::precision::context_cap_ms`] or an equivalent mechanism.
    pub context_cap_ms: f64,
    pub canonical: CanonicalWindows,
    /// Hash of the actual tempo map used for the attempt, so a changed
    /// tempo map is never treated as comparable.
    pub tempo_map_hash: u64,
    /// Exact click subdivision used, beyond the coarse metronome category.
    pub click_subdivision: u8,
    /// Revision of the input/setup used for the attempt.
    /// `None` means the input/setup changed during the attempt, so its
    /// evidence cannot be compared with any other pass.
    pub input_revision: Option<u64>,
    /// Scoring version the attempt was judged against.
    pub scoring_version: &'static str,
}

impl PracticeConditions {
    pub fn new(
        bpm: f64,
        metronome: MetronomeSupport,
        practice_tolerance_ms: f64,
        context_cap_ms: f64,
    ) -> Self {
        Self {
            bpm,
            metronome,
            practice_tolerance_ms,
            context_cap_ms,
            canonical: CanonicalWindows::default(),
            tempo_map_hash: 0,
            click_subdivision: 1,
            input_revision: Some(1),
            scoring_version: "v4",
        }
    }

    /// True when two attempts were performed under the same conditions, so
    /// their timing/consistency evidence may be compared.
    ///
    /// Every difficulty dimension participates: tempo, metronome support,
    /// practice-only tolerance and the material context cap. A different
    /// canonical window is also incomparable because the standard changed.
    /// Floating-point values use the same tolerances as the decision layer.
    pub fn comparable_with(self, other: Self) -> bool {
        const BPM_EPSILON: f64 = 1e-6;
        const TOLERANCE_EPSILON_MS: f64 = 1e-9;
        (self.bpm - other.bpm).abs() <= BPM_EPSILON
            && self.metronome == other.metronome
            && (self.practice_tolerance_ms - other.practice_tolerance_ms).abs()
                <= TOLERANCE_EPSILON_MS
            && (self.context_cap_ms - other.context_cap_ms).abs() <= TOLERANCE_EPSILON_MS
            && self.canonical == other.canonical
            && self.tempo_map_hash == other.tempo_map_hash
            && self.click_subdivision == other.click_subdivision
            && self.input_revision.is_some()
            && self.input_revision == other.input_revision
            && self.scoring_version == other.scoring_version
    }
}

/// Outcome attached to one required expected note.
///
/// Matched hits carry their canonical timing outcome. A confirmed required
/// miss is also recorded against its expected-note identity, but has no
/// observed hit time. Extra and wrong-instrument hits do not identify an
/// expected note and therefore never produce a record here.
///
/// Storage bound: one record per distinct (source bar, within-bar
/// offset, instrument, outcome) for up to `ATTEMPT_HISTORY_CAPACITY`
/// retained attempts; the map key collapses repetitions of the same
/// note, so growth is bounded by the selection's note positions times
/// outcomes rather than by hits. `BarTimingRecord`'s "not retained"
/// intent applies to per-hit error lists, not to this aggregated
/// identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoteTimingOutcome {
    /// Perfect or Good: inside the on-time band.
    OnTime,
    /// Canonically matched before the beat.
    Early,
    /// Canonically matched after the beat.
    Late,
    /// A confirmed required note that was missed (no matched hit).
    Missed,
}

impl NoteTimingOutcome {
    /// Whether this outcome is a matched timing error in one direction.
    pub fn is_timing_error(self) -> bool {
        matches!(self, Self::Early | Self::Late)
    }

    /// Whether this outcome is a confirmed required miss.
    pub fn is_miss(self) -> bool {
        matches!(self, Self::Missed)
    }

    /// The player-facing direction word.
    pub fn direction_word(self) -> &'static str {
        match self {
            Self::OnTime => "on time",
            Self::Early => "early",
            Self::Late => "late",
            Self::Missed => "missed",
        }
    }
}

/// One expected note's aggregated timing outcome for one attempt, carrying the
/// original expected note identity and authored sequence order (#677–#678).
///
/// `bar` is the source bar (0-based) so a non-contiguous selection keeps its
/// authored numbering, and `offset_micro_beats` is the note's position inside
/// that bar as integer micro-beats, so identity is deterministic and free of
/// floating-point ordering. Notes that repeat at the same bar position with the
/// same instrument and outcome are aggregated in `count`; `authored_order`
/// preserves the expected-note sequence for simultaneous-note tie breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct NoteTimingRecord {
    pub bar: usize,
    pub offset_micro_beats: i64,
    pub instrument: Instrument,
    pub outcome: NoteTimingOutcome,
    pub count: u32,
    /// Stable position in the authored expected-note sequence. Used only to
    /// break ties between simultaneous source notes.
    pub authored_order: usize,
}

impl NoteTimingRecord {
    /// The 1-based beat number inside the bar, derived from the offset.
    pub fn beat_label(&self) -> String {
        super::recurrence::beat_label(self.offset_micro_beats)
    }
}

/// Canonical per-attempt counts, as reported by the scoring engine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CanonicalAttemptResult {
    pub expected: usize,
    pub perfect: usize,
    pub good: usize,
    pub early: usize,
    pub late: usize,
    pub missed: usize,
    pub extra: usize,
    pub wrong_instrument: usize,
}

impl CanonicalAttemptResult {
    pub fn matched(&self) -> usize {
        self.perfect + self.good + self.early + self.late
    }

    /// Accuracy in percent using the canonical Perfect/Good definition.
    pub fn accuracy_pct(&self) -> f64 {
        if self.expected == 0 {
            return 100.0;
        }
        100.0 * (self.perfect + self.good) as f64 / self.expected as f64
    }

    /// No extra or wrong-instrument hits: the attempt is attributable.
    pub fn is_clean(&self) -> bool {
        self.extra == 0 && self.wrong_instrument == 0
    }

    /// Count one canonical hit result.
    pub fn record(&mut self, judgement: Judgement) {
        match judgement {
            Judgement::Perfect => self.perfect += 1,
            Judgement::Good | Judgement::OnTime => self.good += 1,
            Judgement::Early => self.early += 1,
            Judgement::Late => self.late += 1,
            Judgement::Missed => self.missed += 1,
            Judgement::Extra => self.extra += 1,
            Judgement::WrongInstrument => self.wrong_instrument += 1,
        }
    }

    /// Build the canonical counts from the scorer's per-hit results.
    pub fn from_results(expected: usize, results: &[HitResult]) -> Self {
        let mut canonical = Self {
            expected,
            ..Self::default()
        };
        for result in results {
            canonical.record(result.judgement);
        }
        canonical
    }
}

/// Per-bar evidence for one attempt.
#[derive(Debug, Clone, PartialEq)]
pub struct BarObservation {
    pub bar: usize,
    pub expected: usize,
    pub perfect: usize,
    pub good: usize,
    pub early: usize,
    pub late: usize,
    pub missed: usize,
    pub extra: usize,
    pub wrong_instrument: usize,
    /// Canonically matched, latency-corrected signed timing errors (ms).
    pub matched_errors_ms: Vec<f64>,
}

impl BarObservation {
    pub fn matched(&self) -> usize {
        self.perfect + self.good + self.early + self.late
    }

    /// Required hits that genuinely failed (absent or wrong instrument).
    pub fn failed_required(&self) -> usize {
        self.missed + self.wrong_instrument
    }

    pub fn is_clean(&self) -> bool {
        self.extra == 0 && self.wrong_instrument == 0
    }

    pub fn accuracy_pct(&self) -> f64 {
        if self.expected == 0 {
            return 100.0;
        }
        100.0 * (self.perfect + self.good) as f64 / self.expected as f64
    }
}

/// One expected note, described relative to the start of its bar.
///
/// This is expected musical content, never a performer's error. Positions are
/// integer micro-beats so exact comparison is deterministic and free of
/// floating-point ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PatternNote {
    pub offset_micro_beats: i64,
    pub instrument: Instrument,
    pub articulation: Articulation,
    pub accent: bool,
    pub velocity: u8,
    /// Sticking where the parsed material provides it. `Unknown` is a real
    /// value: a bar with unknown sticking never matches one with explicit
    /// sticking.
    pub hand: Hand,
}

/// Exact expected content of one bar.
///
/// The meter is part of the identity (a 6/8 bar is not a 3/4 bar even when both
/// are three beats long), and note offsets preserve rests as gaps. Two patterns
/// are equivalent only when every field is equal.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MusicalPattern {
    pub meter_numerator: u8,
    pub meter_denominator: u8,
    pub bar_micro_beats: i64,
    pub notes: Vec<PatternNote>,
}

/// Conservative expected-content identity used for repeated-pattern evidence.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum PatternSignature {
    /// Caller-supplied opaque key. Bars match only when keys are equal.
    Opaque(u64),
    /// Exact content derived from the parsed expected notes.
    Musical(MusicalPattern),
}

impl From<u64> for PatternSignature {
    fn from(key: u64) -> Self {
        Self::Opaque(key)
    }
}

/// Expected-content identity of one bar.
///
/// Supplied from parsed expected musical content (or an opaque integration
/// key); the learning layer never derives it from a performer's errors. Two
/// bars are equivalent only when their signatures are equal, and a bar without
/// a signature is never assumed equivalent.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BarPattern {
    pub bar: usize,
    pub signature: PatternSignature,
}

impl BarPattern {
    pub fn new(bar: usize, signature: impl Into<PatternSignature>) -> Self {
        Self {
            bar,
            signature: signature.into(),
        }
    }
}

/// Whether a finished attempt is a fully settled practice result.
///
/// Aborted or invalid runs are kept as feedback history but must never be
/// treated as performance evidence by a learning or diagnosis policy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AttemptOutcome {
    #[default]
    Completed,
    Aborted,
    Invalid,
}

impl AttemptOutcome {
    pub fn is_settled(self) -> bool {
        matches!(self, Self::Completed)
    }
}

/// Saved click settings that decide whether a requested half-beat click can
/// be heard. Coach checks it before offering or crediting an audible aid.
#[derive(Debug, Clone, PartialEq)]
pub struct ClickAudibility {
    pub mix: ClickMix,
    pub beat_pattern: BeatPattern,
    pub gap: GapCycle,
    /// Master metronome volume. The bridge multiplies every scheduled click
    /// by this gain, so zero silences all clicks regardless of the mix.
    pub click_volume: f64,
}

impl Default for ClickAudibility {
    fn default() -> Self {
        Self {
            mix: ClickMix::default(),
            beat_pattern: BeatPattern::default(),
            gap: GapCycle::default(),
            click_volume: 1.0,
        }
    }
}

impl ClickAudibility {
    pub fn new(mix: ClickMix, beat_pattern: BeatPattern, gap: GapCycle, click_volume: f64) -> Self {
        Self {
            mix,
            beat_pattern,
            gap,
            click_volume,
        }
    }

    /// Whether the half-beat click inside `beat` of a bar is audible above
    /// zero gain under the saved click mix, beat pattern, gap cycle and
    /// master metronome volume.
    pub fn half_beat_audible(&self, beat: usize) -> bool {
        if !self.click_volume.is_finite() || self.click_volume <= 0.0 {
            return false;
        }
        if self.beat_pattern.state(beat) == BeatState::Muted {
            return false;
        }
        if self.gap.is_active() && self.gap.quiet_volume <= 0.0 {
            return false;
        }
        // A straight-eighth click sits at position 1 of 2 within its beat.
        self.mix.level(1, false) > 0.0
    }
}

/// One completed attempt, complete enough to replay deterministically.
#[derive(Debug, Clone, PartialEq)]
pub struct AttemptObservation {
    /// Monotonic attempt identifier inside a session.
    pub attempt: u64,
    /// Exercise identity; material changes invalidate mastery evidence.
    pub exercise: String,
    /// Stable hash of the exercise material content. A track or material
    /// change can keep the same exercise id, so identity includes this.
    pub content_hash: String,
    /// Selected instrument track of the material.
    pub selected_track: usize,
    /// Bars actually performed, in performance order. This is the exact
    /// sequence (it may be noncontiguous and is repeated by loops), never a
    /// flattened first-to-last range.
    pub performed_bars: Vec<usize>,
    pub conditions: PracticeConditions,
    pub canonical: CanonicalAttemptResult,
    /// Confirmed rushing or dragging from the existing timing-trend cue.
    pub sustained_drift: bool,
    /// Per-bar evidence; may omit rest-only bars.
    pub bars: Vec<BarObservation>,
    /// Per-note matched timing outcomes with expected note identity (#677).
    /// Canonically matched hits only; matched timing errors (Early/Late) are
    /// the recurrence evidence, and OnTime records supply the rate denominator.
    pub note_timing: Vec<NoteTimingRecord>,
    /// Optional expected-content keys for conservative pattern equivalence.
    pub patterns: Vec<BarPattern>,
    /// Saved click settings when recorded. `None` leaves the half-beat click
    /// assumed audible for callers that do not supply them.
    pub click_audibility: Option<ClickAudibility>,
    /// Whether this run is a fully settled result.
    pub outcome: AttemptOutcome,
}

impl AttemptObservation {
    pub fn new(
        attempt: u64,
        exercise: impl Into<String>,
        performed_bars: Vec<usize>,
        conditions: PracticeConditions,
    ) -> Self {
        Self {
            attempt,
            exercise: exercise.into(),
            content_hash: String::new(),
            selected_track: 0,
            performed_bars,
            conditions,
            canonical: CanonicalAttemptResult::default(),
            sustained_drift: false,
            bars: Vec::new(),
            note_timing: Vec::new(),
            patterns: Vec::new(),
            click_audibility: None,
            outcome: AttemptOutcome::Completed,
        }
    }

    /// Required-note failures across the performed bars.
    pub fn failed_required(&self) -> usize {
        self.bars.iter().map(BarObservation::failed_required).sum()
    }
}

/// Deterministic sequence of observations used by design/replay tests.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObservationReplay {
    observations: Vec<AttemptObservation>,
}

impl ObservationReplay {
    pub fn new(observations: Vec<AttemptObservation>) -> Self {
        Self { observations }
    }

    pub fn push(&mut self, observation: AttemptObservation) {
        self.observations.push(observation);
    }

    pub fn len(&self) -> usize {
        self.observations.len()
    }

    pub fn is_empty(&self) -> bool {
        self.observations.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &AttemptObservation> {
        self.observations.iter()
    }

    pub fn as_slice(&self) -> &[AttemptObservation] {
        &self.observations
    }
}

impl FromIterator<AttemptObservation> for ObservationReplay {
    fn from_iter<T: IntoIterator<Item = AttemptObservation>>(iter: T) -> Self {
        Self {
            observations: iter.into_iter().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_ranges_normalise_merge_and_cap() {
        let range = BarRange::new(4, 1);
        assert_eq!(range, BarRange { start: 1, end: 4 });
        assert_eq!(range.len(), 4);
        assert!(range.contains(2));
        assert_eq!(range.capped(2), BarRange { start: 1, end: 2 });
        assert_eq!(
            range.merge(BarRange::new(7, 5)),
            BarRange { start: 1, end: 7 }
        );
        assert!(range.overlaps(BarRange::new(4, 9)));
        assert!(!range.overlaps(BarRange::new(5, 9)));
    }

    #[test]
    fn canonical_counts_derive_accuracy_and_cleanliness() {
        let mut canonical = CanonicalAttemptResult {
            expected: 4,
            ..CanonicalAttemptResult::default()
        };
        canonical.record(Judgement::Perfect);
        canonical.record(Judgement::Good);
        canonical.record(Judgement::Early);
        canonical.record(Judgement::Missed);
        assert_eq!(canonical.matched(), 3);
        assert_eq!(canonical.accuracy_pct(), 50.0);
        assert!(canonical.is_clean());
        canonical.record(Judgement::WrongInstrument);
        assert!(!canonical.is_clean());
    }

    #[test]
    fn conditions_keep_canonical_windows_separate_from_practice_tolerance() {
        let conditions = PracticeConditions::new(90.0, MetronomeSupport::Click, 45.0, 80.0);
        assert_eq!(conditions.practice_tolerance_ms, 45.0);
        assert_eq!(conditions.canonical.match_ms, 100.0);
        assert_ne!(
            conditions.practice_tolerance_ms,
            conditions.canonical.match_ms
        );
    }

    #[test]
    fn comparability_requires_every_difficulty_dimension_to_match() {
        let base = PracticeConditions::new(90.0, MetronomeSupport::Click, 45.0, 80.0);
        assert!(base.comparable_with(base));
        assert!(!base.comparable_with(PracticeConditions::new(
            95.0,
            MetronomeSupport::Click,
            45.0,
            80.0
        )));
        assert!(!base.comparable_with(PracticeConditions::new(
            90.0,
            MetronomeSupport::Off,
            45.0,
            80.0
        )));
        assert!(!base.comparable_with(PracticeConditions::new(
            90.0,
            MetronomeSupport::Click,
            50.0,
            80.0
        )));
        assert!(!base.comparable_with(PracticeConditions::new(
            90.0,
            MetronomeSupport::Click,
            45.0,
            70.0
        )));
    }
}
