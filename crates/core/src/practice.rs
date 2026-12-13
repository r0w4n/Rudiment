//! Practice execution: platform-independent bar selection, sequencing and
//! repetition primitives.
//!
//! # State ownership
//!
//! This module owns the authoritative, derived execution state for one
//! practice run: which source bars form the selection ([`BarSelection`] /
//! [`BarSequence`]), how many times the selection repeats ([`Repetition`]) and
//! how that selection is expanded onto the transport timeline (expected hits
//! and tempo map). The Leptos layer (`web/src/main.rs`) owns the user-facing
//! signals (selected bars, loop count, repeat-until-good) and constructs these
//! values from them. Tone.Transport remains the clock; this module performs no
//! scheduling and has no browser dependency.
//!
//! # Interface and callers
//!
//! * [`BarSequence::new`] / [`BarSequence::from_selection`] normalise a
//!   selection (sorted, deduplicated, in-range) and expose immutable
//!   accessors. `web/src/main.rs` creates one per exercise/selection change.
//! * [`expanded_sequence_hits`] and [`expanded_sequence_tempo_map`] produce the
//!   contiguous timeline used by scoring, presentation and playback.
//! * [`Repetition`] models fixed and continuous repetition; its
//!   [`Repetition::completion`] distinguishes a musical end boundary from the
//!   settled scoring result of an attempt. Repeat-until-success policy lives in
//!   the application/adaptive layer, not here.
//! * [`Repetition::transport_loops`] bounds the transport schedule for
//!   continuous repetition, and [`ExecutionCompletion::decision_ready`] is
//!   the single predicate for consuming an attempt: the musical boundary must
//!   have passed *and* scoring must have settled. `web/src/main.rs` uses both
//!   in its launch, loop-label, drain and done paths.
//!
//! # Timing and application semantics
//!
//! Selections keep their source order and may be non-contiguous. A pass over
//! the selection lasts `bars.len() * bar_beats` beats starting at the first
//! selected bar's source beat ([`BarSequence::origin`]). Repetition `n` starts
//! at `origin + n * length`. Hits and tempo changes are rebased from their
//! source bar onto that timeline, preserving onset order and per-bar tempo
//! changes. A selection boundary is a musical boundary only: transport
//! completion does not imply that scoring has settled, and callers must keep
//! draining feedback after [`ExecutionCompletion::Complete`].
//!
//! Count-in, transition and metronome controls are intentionally out of scope
//! here; they belong to the follow-on tempo/metronome/count-in work (#358),
//! with the remaining transport integration in #359. The adaptive
//! transition/deferred-launch machinery in `web/src/main.rs` therefore still
//! owns its own scheduling; this module only supplies the completion
//! semantics it consumes.
//!
//! # Validation
//!
//! The module's unit tests cover typed selections, invalid and out-of-range
//! bars, contiguous and non-contiguous ordering, legacy range migration,
//! fixed/continuous repetition boundaries, bounded transport chunking,
//! completion-vs-settled-scoring decision gating, timeline position mapping,
//! per-bar tempo rebasing, loop-tagged hit expansion and repeat segments.
//! `web/src/main.rs` keeps production-path tests for score ordering, repeated
//! bar feedback and seamless loop boundaries.

use crate::{Exercise, ExpectedHit, TempoChange};

/// Beats in one bar of the exercise's meter.
pub fn beats_per_bar(exercise: &Exercise) -> f64 {
    exercise.meter_numerator as f64 * 4.0 / exercise.meter_denominator.max(1) as f64
}

/// Musical length of the exercise rounded up to a whole bar.
pub fn exercise_beats(exercise: &Exercise) -> f64 {
    let last = exercise.hits.iter().map(|hit| hit.beat).fold(0.0, f64::max);
    let bar_beats = beats_per_bar(exercise);
    ((last + 0.001) / bar_beats).ceil().max(1.0) * bar_beats
}

/// Number of whole bars in the exercise.
pub fn total_bars(exercise: &Exercise) -> usize {
    (exercise_beats(exercise) / beats_per_bar(exercise))
        .ceil()
        .max(1.0) as usize
}

/// Source bar containing a hit, based on its notated position.
pub fn source_bar(hit: &ExpectedHit, bar_beats: f64) -> usize {
    ((hit.notation_beat + 0.000_001) / bar_beats)
        .floor()
        .max(0.0) as usize
}

/// Expected notes per source bar.
pub fn expected_notes_per_bar(exercise: &Exercise) -> Vec<usize> {
    let bar_beats = beats_per_bar(exercise);
    let mut counts = vec![0usize; total_bars(exercise)];
    for hit in &exercise.hits {
        if let Some(count) = counts.get_mut(source_bar(hit, bar_beats)) {
            *count += 1;
        }
    }
    counts
}

/// A typed bar selection.
///
/// `All` is the explicit whole-exercise sentinel used by the stored settings
/// format (an empty bar list). `Bars` keeps the caller's requested indices;
/// [`BarSequence`] normalises them against the exercise, so non-contiguous
/// selections preserve their source order after sorting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BarSelection {
    All,
    Bars(Vec<usize>),
}

impl BarSelection {
    /// Interpret the legacy empty-list-means-all representation.
    pub fn from_bars(bars: &[usize]) -> Self {
        if bars.is_empty() {
            Self::All
        } else {
            Self::Bars(bars.to_vec())
        }
    }

    pub fn is_all(&self) -> bool {
        matches!(self, Self::All)
    }

    /// Explicit requested bars, or `None` for the whole exercise.
    pub fn explicit_bars(&self) -> Option<&[usize]> {
        match self {
            Self::All => None,
            Self::Bars(bars) => Some(bars),
        }
    }

    /// Concrete in-range bars for an exercise, sorted and deduplicated.
    pub fn resolved(&self, exercise: &Exercise) -> Vec<usize> {
        let count = total_bars(exercise);
        match self {
            Self::All => (0..count).collect(),
            Self::Bars(bars) => {
                let mut bars = bars
                    .iter()
                    .copied()
                    .filter(|bar| *bar < count)
                    .collect::<Vec<_>>();
                bars.sort_unstable();
                bars.dedup();
                if bars.is_empty() {
                    (0..count).collect()
                } else {
                    bars
                }
            }
        }
    }
}

/// Migrate the stored legacy start/end range to a selection. A range covering
/// the whole exercise maps to the `All` sentinel (an empty list).
pub fn legacy_selected_bars(exercise: &Exercise, start: usize, end: usize) -> Vec<usize> {
    let count = total_bars(exercise);
    let start = start.min(count - 1);
    let end = end.min(count - 1).max(start);
    if start == 0 && end + 1 == count {
        Vec::new()
    } else {
        (start..=end).collect()
    }
}

/// A normalised, immutable selection sequence with enforced invariants:
/// `bars` is non-empty, sorted, deduplicated and in range.
#[derive(Debug, Clone, PartialEq)]
pub struct BarSequence {
    bars: Vec<usize>,
    bar_beats: f64,
    origin: f64,
    total_bars: usize,
}

impl BarSequence {
    /// Build from the legacy bar list (empty means the whole exercise).
    pub fn new(exercise: &Exercise, selected: &[usize]) -> Self {
        Self::from_selection(exercise, &BarSelection::from_bars(selected))
    }

    pub fn from_selection(exercise: &Exercise, selection: &BarSelection) -> Self {
        let bar_beats = beats_per_bar(exercise);
        let total_bars = total_bars(exercise);
        let bars = selection.resolved(exercise);
        let origin = bars[0] as f64 * bar_beats;
        Self {
            bars,
            bar_beats,
            origin,
            total_bars,
        }
    }

    /// Normalised source bars, in performance order.
    pub fn bars(&self) -> &[usize] {
        &self.bars
    }

    pub fn bar_beats(&self) -> f64 {
        self.bar_beats
    }

    /// Source beat of the first selected bar.
    pub fn origin(&self) -> f64 {
        self.origin
    }

    pub fn total_bars(&self) -> usize {
        self.total_bars
    }

    pub fn len(&self) -> usize {
        self.bars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bars.is_empty()
    }

    /// Rebase the timeline origin for a seamless transport handoff.
    ///
    /// The source bars, bar length and total bar count are unchanged; only
    /// the timeline origin moves. The playback layer uses this for the
    /// one-bar filler sequence that starts at an already-advanced transport
    /// boundary, so the filler's hits land after the previous attempt.
    pub fn with_origin(mut self, origin: f64) -> Self {
        self.origin = origin;
        self
    }

    /// Timeline length of one pass, in beats.
    pub fn length(&self) -> f64 {
        self.bars.len() as f64 * self.bar_beats
    }

    /// Timeline beat at which one pass ends.
    pub fn pass_end(&self) -> f64 {
        self.origin + self.length()
    }

    /// Timeline beat at which a repetition ends, or `None` when continuous.
    pub fn repetition_end(&self, repetition: Repetition) -> Option<f64> {
        match repetition.completion() {
            ExecutionCompletion::Complete { loops } => {
                Some(self.origin + loops as f64 * self.length())
            }
            ExecutionCompletion::Continuous => None,
        }
    }

    /// Zero-based repetition containing a timeline beat.
    pub fn repetition_at(&self, beat: f64) -> usize {
        ((beat - self.origin).max(0.0) / self.length()).floor() as usize
    }

    /// Map a timeline beat back onto the source notation timeline.
    pub fn display_beat(&self, beat: f64) -> f64 {
        let within = (beat - self.origin).rem_euclid(self.length());
        let index = ((within / self.bar_beats).floor() as usize).min(self.bars.len() - 1);
        self.bars[index] as f64 * self.bar_beats + within - index as f64 * self.bar_beats
    }
}

/// Fixed or continuous repetition.
///
/// `Fixed(n)` performs exactly `n` passes. `Continuous` has no musical end
/// boundary and runs until the caller stops it. Repeat-until-success is a
/// policy decision made after scoring settles; it is represented as
/// `Continuous` at this boundary and must not be confused with a fixed count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repetition {
    Continuous,
    Fixed(u8),
}

impl Repetition {
    /// Interpret the stored loop count (0 means continuous).
    pub fn from_loops(loops: u8) -> Self {
        if loops == 0 {
            Self::Continuous
        } else {
            Self::Fixed(loops)
        }
    }

    /// Stored loop count (0 for continuous).
    pub fn loops(self) -> u8 {
        match self {
            Self::Continuous => 0,
            Self::Fixed(loops) => loops,
        }
    }

    pub fn is_continuous(self) -> bool {
        matches!(self, Self::Continuous)
    }

    /// The musical end signal. This is not a scoring result: consumers keep
    /// draining feedback after a fixed repetition completes.
    pub fn completion(self) -> ExecutionCompletion {
        match self {
            Self::Continuous => ExecutionCompletion::Continuous,
            Self::Fixed(loops) => ExecutionCompletion::Complete { loops },
        }
    }

    /// Transport passes to schedule for one bounded run. Continuous
    /// repetition is scheduled in chunks of at most `chunk` passes, so the end
    /// of a chunk is a transport boundary but not a musical completion.
    pub fn transport_loops(self, chunk: u8) -> u8 {
        match self {
            Self::Continuous => chunk.max(1),
            Self::Fixed(loops) => loops,
        }
    }

    /// Whether `iteration` (zero-based) is the final configured pass.
    pub fn is_last(self, iteration: usize) -> bool {
        match self {
            Self::Continuous => false,
            Self::Fixed(loops) => iteration + 1 >= loops as usize,
        }
    }

    /// Human-readable loop indicator.
    pub fn label(self, iteration: usize) -> String {
        loop_label(iteration, self.loops())
    }
}

/// Musical completion of a repetition, distinct from the settled scoring
/// result of an attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionCompletion {
    /// The fixed repetition reached its final boundary.
    Complete { loops: u8 },
    /// Continuous repetition: only an explicit stop ends it.
    Continuous,
}

impl ExecutionCompletion {
    /// Whether the configured repetition has a musical end boundary.
    pub fn is_complete(self) -> bool {
        matches!(self, Self::Complete { .. })
    }

    /// Whether an attempt may be consumed for a decision. The musical
    /// boundary and the settled scoring result are separate events: reaching
    /// the boundary first must never decide from a partial summary.
    pub fn decision_ready(self, scoring_settled: bool) -> bool {
        self.is_complete() && scoring_settled
    }
}

/// Loop indicator text: `1/4 LOOPS`, or `1/∞ LOOPS` for continuous.
pub fn loop_label(iteration: usize, configured_loops: u8) -> String {
    if configured_loops == 0 {
        format!("{}/\u{221e} LOOPS", iteration + 1)
    } else {
        format!("{}/{} LOOPS", iteration + 1, configured_loops)
    }
}

/// Tempo map for the whole exercise repeated `loops` times.
pub fn expanded_tempo_map(exercise: &Exercise, loops: u8) -> Vec<TempoChange> {
    let length = exercise_beats(exercise);
    (0..loops)
        .flat_map(|repetition| {
            exercise
                .tempo_map
                .iter()
                .filter(|change| change.beat < length)
                .cloned()
                .map(move |mut change| {
                    change.beat += repetition as f64 * length;
                    change.tick += (repetition as f64 * length * exercise.ticks_per_beat as f64)
                        .round() as u64;
                    change
                })
        })
        .collect()
}

/// Whole-exercise tempo map scaled to `bpm`.
pub fn scaled_tempo_map(exercise: &Exercise, loops: u8, bpm: f64) -> Vec<TempoChange> {
    let scale = bpm / exercise.tempo_bpm.max(1.0);
    expanded_tempo_map(exercise, loops)
        .into_iter()
        .map(mut_change_by(scale))
        .collect()
}

fn mut_change_by(scale: f64) -> impl Fn(TempoChange) -> TempoChange {
    move |mut change| {
        change.bpm *= scale;
        change
    }
}

/// Tempo map for a bar sequence repeated `loops` times, rebased per bar.
pub fn expanded_sequence_tempo_map(
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
) -> Vec<TempoChange> {
    let mut result = Vec::new();
    for repetition in 0..loops {
        for (index, bar) in sequence.bars().iter().enumerate() {
            let source_start = *bar as f64 * sequence.bar_beats();
            let timeline_start = sequence.origin()
                + repetition as f64 * sequence.length()
                + index as f64 * sequence.bar_beats();
            let first_after = exercise
                .tempo_map
                .partition_point(|change| change.beat <= source_start + 0.000_001);
            let start_bpm = first_after
                .checked_sub(1)
                .map(|index| exercise.tempo_map[index].bpm)
                .unwrap_or(exercise.tempo_bpm);
            let changes = std::iter::once((timeline_start, start_bpm)).chain(
                exercise.tempo_map[first_after..]
                    .iter()
                    .take_while(|change| {
                        change.beat < source_start + sequence.bar_beats() - 0.000_001
                    })
                    .map(|change| (timeline_start + change.beat - source_start, change.bpm)),
            );
            for (beat, bpm) in changes {
                if result
                    .last()
                    .is_none_or(|last: &TempoChange| (last.bpm - bpm).abs() > 0.000_001)
                {
                    result.push(TempoChange {
                        tick: (beat * exercise.ticks_per_beat as f64).round() as u64,
                        beat,
                        bpm,
                    });
                }
            }
        }
    }
    result
}

/// Apply a tempo change at `beat` while preserving the already-elapsed part of
/// the sequence tempo map and rescaling the remainder.
pub fn retime_tempo_map(
    existing: &[TempoChange],
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
    beat: f64,
    bpm: f64,
) -> Vec<TempoChange> {
    let source = expanded_sequence_tempo_map(exercise, sequence, loops);
    let scale = bpm / exercise.tempo_bpm.max(1.0);
    let source_current = source
        .iter()
        .take_while(|change| change.beat <= beat + 0.000_001)
        .last()
        .map(|change| change.bpm)
        .unwrap_or(exercise.tempo_bpm);
    let mut result = existing
        .iter()
        .filter(|change| change.beat < beat - 0.000_001)
        .cloned()
        .collect::<Vec<_>>();
    result.push(TempoChange {
        tick: (beat.max(0.0) * exercise.ticks_per_beat as f64).round() as u64,
        beat: beat.max(0.0),
        bpm: source_current * scale,
    });
    result.extend(
        source
            .into_iter()
            .filter(|change| change.beat > beat + 0.000_001)
            .map(mut_change_by(scale)),
    );
    result
}

/// Expand a sequence's expected hits onto the contiguous timeline for
/// `loops` passes, preserving per-bar onsets and tagging loop identity.
pub fn expanded_sequence_hits(
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
) -> Vec<ExpectedHit> {
    let mut source_by_bar = vec![Vec::new(); sequence.bars().last().copied().unwrap_or(0) + 1];
    for hit in &exercise.hits {
        let bar = source_bar(hit, sequence.bar_beats());
        if let Some(hits) = source_by_bar.get_mut(bar) {
            hits.push(hit);
        }
    }
    let mut result = Vec::new();
    for repetition in 0..loops {
        for (index, bar) in sequence.bars().iter().enumerate() {
            let source_start = *bar as f64 * sequence.bar_beats();
            let timeline_start = sequence.origin()
                + repetition as f64 * sequence.length()
                + index as f64 * sequence.bar_beats();
            for hit in &source_by_bar[*bar] {
                let mut copy = (*hit).clone();
                copy.id = format!("{}-loop{}", copy.id, repetition + 1);
                copy.beat = timeline_start + hit.beat - source_start;
                result.push(copy);
            }
        }
    }
    result.sort_by(|left, right| left.beat.total_cmp(&right.beat));
    result
}

/// Expected hits within `[start_beat, end_beat)`.
pub fn hits_in_bar(expected: &[ExpectedHit], start_beat: f64, end_beat: f64) -> Vec<ExpectedHit> {
    expected
        .iter()
        .filter(|hit| hit.beat >= start_beat && hit.beat < end_beat)
        .cloned()
        .collect()
}

/// Timeline segment for a repeat-until-good bar attempt containing `offset`.
pub fn repeat_bar_segment(offset: f64, bar_beats: f64, total_beats: f64) -> (f64, f64) {
    let start = (offset.max(0.0) / bar_beats).floor() * bar_beats;
    (start, (start + bar_beats).min(total_beats))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Articulation, Hand, Instrument};

    fn hit(id: &str, beat: f64) -> ExpectedHit {
        ExpectedHit {
            id: id.into(),
            tick: (beat * 480.0) as u64,
            beat,
            notation_beat: beat,
            raw_duration_ticks: None,
            notation_duration_beats: 0.25,
            instrument: Instrument::Snare,
            articulation: Articulation::Unspecified,
            velocity: 100,
            accent: false,
            grace: false,
            hand: Hand::R,
            channel: 9,
            note: 38,
        }
    }

    fn exercise(bars: usize) -> Exercise {
        let hits = (0..bars)
            .map(|bar| hit(&format!("h{bar}"), bar as f64 * 4.0))
            .collect();
        Exercise {
            id: "test".into(),
            title: "Test".into(),
            content_hash: "hash".into(),
            schema_version: 1,
            ticks_per_beat: 480,
            tempo_bpm: 60.0,
            tempo_map: Vec::new(),
            meter_numerator: 4,
            meter_denominator: 4,
            hits,
            track_names: vec![],
            playable_tracks: vec![],
            selected_track: 0,
            warnings: vec![],
        }
    }

    #[test]
    fn selection_all_is_the_empty_legacy_list() {
        assert_eq!(BarSelection::from_bars(&[]), BarSelection::All);
        assert!(BarSelection::from_bars(&[]).is_all());
        assert_eq!(
            BarSelection::from_bars(&[2, 0]).explicit_bars(),
            Some(&[2, 0][..])
        );
        assert_eq!(
            BarSelection::from_bars(&[2, 0]).resolved(&exercise(4)),
            vec![0, 2]
        );
    }

    #[test]
    fn sequence_normalises_unsorted_duplicate_and_out_of_range_bars() {
        let sequence = BarSequence::new(&exercise(4), &[3, 1, 1, 9]);
        assert_eq!(sequence.bars(), &[1, 3]);
        assert_eq!(sequence.total_bars(), 4);
        assert_eq!(sequence.origin(), 4.0);
        assert_eq!(sequence.length(), 8.0);
        assert_eq!(sequence.pass_end(), 12.0);
    }

    #[test]
    fn invalid_selection_falls_back_to_the_whole_exercise() {
        let sequence = BarSequence::new(&exercise(3), &[7, 9]);
        assert_eq!(sequence.bars(), &[0, 1, 2]);
        assert_eq!(sequence.origin(), 0.0);
    }

    #[test]
    fn legacy_range_migrates_the_whole_piece_to_all() {
        let exercise = exercise(4);
        assert_eq!(
            legacy_selected_bars(&exercise, 0, usize::MAX),
            Vec::<usize>::new()
        );
        assert_eq!(legacy_selected_bars(&exercise, 1, 2), vec![1, 2]);
        assert_eq!(legacy_selected_bars(&exercise, 9, 9), vec![3]);
    }

    #[test]
    fn fixed_and_continuous_repetition_have_distinct_boundaries() {
        let sequence = BarSequence::new(&exercise(4), &[1, 2]);
        let fixed = Repetition::Fixed(2);
        assert_eq!(
            fixed.completion(),
            ExecutionCompletion::Complete { loops: 2 }
        );
        assert_eq!(sequence.repetition_end(fixed), Some(4.0 + 16.0));
        assert!(fixed.is_last(1));
        assert!(!fixed.is_last(0));
        assert_eq!(fixed.label(0), "1/2 LOOPS");

        let continuous = Repetition::from_loops(0);
        assert!(continuous.is_continuous());
        assert_eq!(continuous.completion(), ExecutionCompletion::Continuous);
        assert_eq!(sequence.repetition_end(continuous), None);
        assert!(!continuous.is_last(99));
        assert_eq!(continuous.label(2), "3/\u{221e} LOOPS");
    }

    #[test]
    fn continuous_transport_chunks_are_bounded_but_never_complete() {
        let continuous = Repetition::from_loops(0);
        assert_eq!(continuous.transport_loops(240), 240);
        // A zero chunk would schedule nothing; one pass is the safe minimum.
        assert_eq!(continuous.transport_loops(0), 1);
        assert!(!continuous.completion().is_complete());

        let fixed = Repetition::from_loops(3);
        assert_eq!(fixed.transport_loops(240), 3);
        assert!(fixed.completion().is_complete());
    }

    #[test]
    fn repetition_lifecycle_waits_for_settled_scoring_before_deciding() {
        let repetition = Repetition::Fixed(2);
        let mut completion = None;
        for iteration in 0..2 {
            assert_eq!(repetition.is_last(iteration), iteration == 1);
            if repetition.is_last(iteration) {
                completion = Some(repetition.completion());
            }
        }
        let completion = completion.expect("final pass reports completion");
        // Musical completion alone is not a decision: the boundary can pass
        // while the scoring tail is still draining.
        assert!(!completion.decision_ready(false));
        assert!(completion.decision_ready(true));
        assert!(!ExecutionCompletion::Continuous.decision_ready(true));
    }

    #[test]
    fn repetition_position_maps_timeline_beats() {
        let sequence = BarSequence::new(&exercise(4), &[1, 2]);
        assert_eq!(sequence.repetition_at(4.0), 0);
        assert_eq!(sequence.repetition_at(11.9), 0);
        assert_eq!(sequence.repetition_at(12.0), 1);
        assert_eq!(sequence.display_beat(4.0), 4.0);
        assert_eq!(sequence.display_beat(8.0), 8.0);
        assert_eq!(sequence.display_beat(12.0), 4.0);
    }

    #[test]
    fn contiguous_and_noncontiguous_hits_are_rebased_in_order() {
        let exercise = exercise(4);
        let contiguous = BarSequence::new(&exercise, &[1, 2]);
        let hits = expanded_sequence_hits(&exercise, &contiguous, 2);
        let beats: Vec<f64> = hits.iter().map(|hit| hit.beat).collect();
        assert_eq!(beats, vec![4.0, 8.0, 12.0, 16.0]);
        assert_eq!(hits[0].id, "h1-loop1");
        assert_eq!(hits[3].id, "h2-loop2");

        let noncontiguous = BarSequence::new(&exercise, &[3, 0]);
        let hits = expanded_sequence_hits(&exercise, &noncontiguous, 1);
        assert_eq!(
            hits.iter().map(|hit| hit.beat).collect::<Vec<_>>(),
            vec![0.0, 4.0]
        );
    }

    #[test]
    fn per_bar_tempo_map_is_rebased_and_deduplicated() {
        let mut exercise = exercise(2);
        exercise.tempo_bpm = 100.0;
        exercise.tempo_map = vec![
            TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 100.0,
            },
            TempoChange {
                tick: 2400,
                beat: 5.0,
                bpm: 120.0,
            },
        ];
        let sequence = BarSequence::new(&exercise, &[1]);
        let map = expanded_sequence_tempo_map(&exercise, &sequence, 2);
        let summary: Vec<(f64, f64)> = map.iter().map(|change| (change.beat, change.bpm)).collect();
        assert_eq!(
            summary,
            vec![(4.0, 100.0), (5.0, 120.0), (8.0, 100.0), (9.0, 120.0)]
        );
    }

    #[test]
    fn repeat_bar_segment_clamps_to_the_timeline() {
        assert_eq!(repeat_bar_segment(0.0, 4.0, 16.0), (0.0, 4.0));
        assert_eq!(repeat_bar_segment(5.0, 4.0, 16.0), (4.0, 8.0));
        assert_eq!(repeat_bar_segment(17.0, 4.0, 16.0), (16.0, 16.0));
    }

    #[test]
    fn hits_in_bar_is_half_open() {
        let hits = vec![hit("a", 0.0), hit("b", 4.0), hit("c", 5.0)];
        let selected = hits_in_bar(&hits, 0.0, 4.0);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].id, "a");
    }
}
