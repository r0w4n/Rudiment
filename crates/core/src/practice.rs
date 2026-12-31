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
//! Tempo, metronome subdivision and count-in controls are modelled here as
//! typed, platform-independent values ([`Tempo`], [`Subdivision`],
//! [`CountIn`]). Count-in *configuration* is independent from the explicit
//! choice to use it for one execution: [`ExecutionStart`] expresses a seamless
//! continuation (no preparation) versus a restart with preparation, and
//! [`SeamlessTransition`] validates a handoff to a changed scope or tempo at a
//! musical boundary. `web/src/main.rs` supplies the pedagogical policy (when an
//! adaptive attempt counts in), revalidates a deferred handoff through
//! [`SeamlessTransition`], and the bridge still owns audio scheduling and
//! transport integration (see `docs/practice-execution-controls.md`).
//!
//! # Validation
//!
//! The module's unit tests cover typed selections, invalid and out-of-range
//! bars, contiguous and non-contiguous ordering, legacy range migration,
//! fixed/continuous repetition boundaries, bounded transport chunking,
//! completion-vs-settled-scoring decision gating, timeline position mapping,
//! per-bar tempo rebasing, loop-tagged hit expansion, repeat segments, the
//! supported tempo/subdivision/count-in values and seamless transition
//! boundaries. `web/src/main.rs` keeps production-path tests for score
//! ordering, repeated bar feedback and seamless loop boundaries.

use crate::{Articulation, Exercise, ExpectedHit, Instrument, TempoChange};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;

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

    /// Whether `beat` lies on this sequence's bar grid: a bar boundary inside a
    /// pass or a repetition boundary.
    ///
    /// A seamless handoff may only adopt the running transport at such a
    /// boundary; anywhere else would cut a bar in half and desynchronise the
    /// notated grid from the audible clock.
    pub fn is_musical_boundary(&self, beat: f64) -> bool {
        let relative = beat - self.origin;
        if relative < -BOUNDARY_EPSILON {
            return false;
        }
        let bar_position = relative / self.bar_beats;
        (bar_position - bar_position.round()).abs() * self.bar_beats < BOUNDARY_EPSILON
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
    scale_tempo_map(expanded_tempo_map(exercise, loops), exercise, bpm)
}

/// Bar-sequence tempo map scaled to `bpm`.
///
/// This is the sequence equivalent of [`scaled_tempo_map`]: the launch path
/// uses it instead of rescaling tempo changes itself, so the single-bar,
/// non-contiguous and whole-exercise selections all share one scaling rule.
pub fn scaled_sequence_tempo_map(
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
    bpm: f64,
) -> Vec<TempoChange> {
    scale_tempo_map(
        expanded_sequence_tempo_map(exercise, sequence, loops),
        exercise,
        bpm,
    )
}

/// Scale factor between an exercise's notated tempo and the practice tempo.
fn tempo_scale(exercise: &Exercise, bpm: f64) -> f64 {
    bpm / exercise.tempo_bpm.max(1.0)
}

fn scale_tempo_map(changes: Vec<TempoChange>, exercise: &Exercise, bpm: f64) -> Vec<TempoChange> {
    changes
        .into_iter()
        .map(mut_change_by(tempo_scale(exercise, bpm)))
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
    let scale = tempo_scale(exercise, bpm);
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

/// Walk a sequence's expanded hits in source order for `loops` passes.
///
/// The callback receives the source hit, its one-based loop tag and its
/// timeline beat. Expansion itself is shared by the presentation representation
/// ([`expanded_sequence_hits`]) and the compact scoring representation
/// ([`expanded_sequence_scoring_hits`]) so both stay on one timeline.
fn for_each_expanded_hit(
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
    mut emit: impl FnMut(&ExpectedHit, u32, f64),
) {
    let mut source_by_bar = vec![Vec::new(); sequence.bars().last().copied().unwrap_or(0) + 1];
    for hit in &exercise.hits {
        let bar = source_bar(hit, sequence.bar_beats());
        if let Some(hits) = source_by_bar.get_mut(bar) {
            hits.push(hit);
        }
    }
    for repetition in 0..loops {
        for (index, bar) in sequence.bars().iter().enumerate() {
            let source_start = *bar as f64 * sequence.bar_beats();
            let timeline_start = sequence.origin()
                + repetition as f64 * sequence.length()
                + index as f64 * sequence.bar_beats();
            for hit in &source_by_bar[*bar] {
                emit(
                    hit,
                    repetition as u32 + 1,
                    timeline_start + hit.beat - source_start,
                );
            }
        }
    }
}

/// Expand a sequence's expected hits onto the contiguous timeline for
/// `loops` passes, preserving per-bar onsets and tagging loop identity.
pub fn expanded_sequence_hits(
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
) -> Vec<ExpectedHit> {
    let mut result = Vec::new();
    for_each_expanded_hit(exercise, sequence, loops, |hit, loop_tag, beat| {
        let mut copy = hit.clone();
        copy.id = format!("{}-loop{}", copy.id, loop_tag);
        copy.beat = beat;
        result.push(copy);
    });
    result.sort_by(|left, right| left.beat.total_cmp(&right.beat));
    result
}

/// Compact identity of an expanded hit.
///
/// The source id is shared (`Arc<str>`) by every loop of the same note and the
/// loop tag is stored as an integer, so a long continuous run does not allocate
/// one formatted `String` per looped note. [`ExpectedId::presentation_id`]
/// reproduces the exact historical `"{source}-loop{n}"` string only when a
/// result or presentation value is produced.
#[derive(Clone, PartialEq, Eq)]
pub struct ExpectedId {
    source: Arc<str>,
    loop_tag: u32,
}

impl ExpectedId {
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn loop_tag(&self) -> u32 {
        self.loop_tag
    }

    fn matches_str(&self, other: &str) -> bool {
        if self.loop_tag == 0 {
            return &*self.source == other;
        }
        let Some(rest) = other.strip_prefix(self.source.as_ref()) else {
            return false;
        };
        let Some(digits) = rest.strip_prefix("-loop") else {
            return false;
        };
        !digits.is_empty()
            && !digits.starts_with('0')
            && digits
                .parse::<u32>()
                .is_ok_and(|value| value == self.loop_tag)
    }

    /// Tag this identity with a one-based loop number.
    pub fn looped(&self, loop_tag: u32) -> Self {
        if self.loop_tag == 0 {
            Self {
                source: Arc::clone(&self.source),
                loop_tag,
            }
        } else {
            // A nested expansion keeps the exact historical string even though
            // it is not the normal path. It allocates only in that rare case.
            Self {
                source: Arc::from(self.to_string()),
                loop_tag,
            }
        }
    }

    /// The exact id string used by presentation and results.
    pub fn presentation_id(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for ExpectedId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.loop_tag == 0 {
            formatter.write_str(&self.source)
        } else {
            write!(formatter, "{}-loop{}", self.source, self.loop_tag)
        }
    }
}

impl fmt::Debug for ExpectedId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl From<&str> for ExpectedId {
    fn from(value: &str) -> Self {
        Self {
            source: Arc::from(value),
            loop_tag: 0,
        }
    }
}

impl From<String> for ExpectedId {
    fn from(value: String) -> Self {
        Self {
            source: Arc::from(value),
            loop_tag: 0,
        }
    }
}

impl From<&String> for ExpectedId {
    fn from(value: &String) -> Self {
        Self::from(value.as_str())
    }
}

impl PartialEq<&str> for ExpectedId {
    fn eq(&self, other: &&str) -> bool {
        self.matches_str(other)
    }
}

impl PartialEq<str> for ExpectedId {
    fn eq(&self, other: &str) -> bool {
        self.matches_str(other)
    }
}

impl PartialEq<String> for ExpectedId {
    fn eq(&self, other: &String) -> bool {
        self.matches_str(other)
    }
}

/// The subset of an [`ExpectedHit`] that scoring and the reference-note overlay
/// actually consume, with a compact shared identity.
///
/// A continuous run materialises this instead of full [`ExpectedHit`] values:
/// the large notation-only fields are dropped and loop ids cost no per-note
/// heap allocation.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoringHit {
    pub id: ExpectedId,
    pub beat: f64,
    pub instrument: Instrument,
    pub articulation: Articulation,
    pub velocity: u8,
    pub note: u8,
    pub grace: bool,
}

impl From<&ExpectedHit> for ScoringHit {
    fn from(hit: &ExpectedHit) -> Self {
        Self {
            id: ExpectedId::from(hit.id.as_str()),
            beat: hit.beat,
            instrument: hit.instrument,
            articulation: hit.articulation,
            velocity: hit.velocity,
            note: hit.note,
            grace: hit.grace,
        }
    }
}

/// Expand a sequence into the compact scoring representation.
///
/// This is the continuous-loop path: ids are `(shared source, loop tag)` pairs
/// rather than formatted strings, and only scoring-relevant fields are kept.
pub fn expanded_sequence_scoring_hits(
    exercise: &Exercise,
    sequence: &BarSequence,
    loops: u8,
) -> Vec<ScoringHit> {
    let mut result = Vec::new();
    // One shared source identity per source note, reused by every loop copy.
    let mut source_ids = std::collections::HashMap::new();
    for_each_expanded_hit(exercise, sequence, loops, |hit, loop_tag, beat| {
        let source = source_ids
            .entry(hit as *const ExpectedHit)
            .or_insert_with(|| ExpectedId::from(hit.id.as_str()));
        result.push(ScoringHit {
            id: source.looped(loop_tag),
            beat,
            instrument: hit.instrument,
            articulation: hit.articulation,
            velocity: hit.velocity,
            note: hit.note,
            grace: hit.grace,
        });
    });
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

/// Compact scoring hits within `[start_beat, end_beat)`.
pub fn scoring_hits_in_bar(
    expected: &[ScoringHit],
    start_beat: f64,
    end_beat: f64,
) -> Vec<ScoringHit> {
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

/// Tolerance in beats for musical-boundary tests.
const BOUNDARY_EPSILON: f64 = 0.000_001;

// ---------------------------------------------------------------------------
// Execution controls: tempo, subdivision and count-in
// ---------------------------------------------------------------------------

/// Supported metronome tempo range (#54).
///
/// This is the authoritative Rust definition. The JavaScript bridge clamps to
/// the same bounds when it applies a live tempo because it schedules audio in
/// the platform layer and cannot import this constant.
pub const TEMPO_MIN_BPM: f64 = 30.0;
pub const TEMPO_MAX_BPM: f64 = 250.0;

/// A validated practice tempo.
///
/// Every path that changes tempo - typing a value, dragging the slider, the
/// +/- step buttons, loading an exercise and an adaptive decision - funnels
/// through the same range rule, so a relative adjustment can never escape the
/// supported range that an absolute one respects.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Tempo(f64);

impl Tempo {
    /// Strict constructor: rejects non-finite and out-of-range values.
    pub fn new(bpm: f64) -> Option<Self> {
        (bpm.is_finite() && (TEMPO_MIN_BPM..=TEMPO_MAX_BPM).contains(&bpm)).then_some(Self(bpm))
    }

    /// Clamp a requested tempo into the supported range.
    ///
    /// Non-finite input maps to the minimum supported tempo rather than
    /// propagating NaN into the transport or the scorer.
    pub fn clamped(bpm: f64) -> Self {
        let bpm = if bpm.is_finite() { bpm } else { TEMPO_MIN_BPM };
        Self(bpm.clamp(TEMPO_MIN_BPM, TEMPO_MAX_BPM))
    }

    pub fn bpm(self) -> f64 {
        self.0
    }

    /// Relative tempo adjustment. It deliberately funnels through the same
    /// clamp as an absolute request instead of maintaining a second rule.
    pub fn adjusted(self, delta_bpm: f64) -> Self {
        Self::clamped(self.0 + delta_bpm)
    }

    /// Scale by a factor (tempo-map rebasing), clamped identically.
    pub fn scaled(self, factor: f64) -> Self {
        Self::clamped(self.0 * factor)
    }

    pub fn is_at_min(self) -> bool {
        self.0 <= TEMPO_MIN_BPM
    }

    pub fn is_at_max(self) -> bool {
        self.0 >= TEMPO_MAX_BPM
    }
}

/// Metronome subdivision.
///
/// `steps()` is the number of clicks per quarter-note beat; the bridge turns it
/// into a Tone.js interval (`4n`, `8n`, `8t`, `16n`, `16t`). Triplet grids are
/// metronome capability only - they do not imply the exercise contains
/// triplets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Subdivision {
    #[default]
    Quarter,
    Eighth,
    EighthTriplet,
    Sixteenth,
    SixteenthTriplet,
}

impl Subdivision {
    pub const ALL: [Self; 5] = [
        Self::Quarter,
        Self::Eighth,
        Self::EighthTriplet,
        Self::Sixteenth,
        Self::SixteenthTriplet,
    ];

    /// Strict constructor for a stored/requested step count.
    pub fn new(steps: u8) -> Option<Self> {
        match steps {
            1 => Some(Self::Quarter),
            2 => Some(Self::Eighth),
            3 => Some(Self::EighthTriplet),
            4 => Some(Self::Sixteenth),
            6 => Some(Self::SixteenthTriplet),
            _ => None,
        }
    }

    /// Lenient migration of a stored value: unsupported values fall back to
    /// quarter notes instead of producing an unschedulable interval.
    pub fn from_stored(steps: u8) -> Self {
        Self::new(steps).unwrap_or_default()
    }

    pub fn steps(self) -> u8 {
        match self {
            Self::Quarter => 1,
            Self::Eighth => 2,
            Self::EighthTriplet => 3,
            Self::Sixteenth => 4,
            Self::SixteenthTriplet => 6,
        }
    }

    /// Tone.js name for this grid. The bridge derives the equivalent
    /// interval from the step count (`4 x steps` as a whole-note fraction),
    /// so `8t` and `12n` describe the same click spacing.
    pub fn tone_interval(self) -> &'static str {
        match self {
            Self::Quarter => "4n",
            Self::Eighth => "8n",
            Self::EighthTriplet => "8t",
            Self::Sixteenth => "16n",
            Self::SixteenthTriplet => "16t",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Quarter => "Quarter notes",
            Self::Eighth => "Eighth notes",
            Self::EighthTriplet => "Eighth-note triplets",
            Self::Sixteenth => "Sixteenth notes",
            Self::SixteenthTriplet => "Sixteenth-note triplets",
        }
    }

    /// Short label for the click at `position` within a quarter beat (1-based,
    /// position 0 is the main beat). The selected grid defines which positions
    /// exist, so a straight sixteenth grid names the offbeat eighth separately
    /// from the intervening sixteenths.
    pub fn position_label(self, position: u8) -> &'static str {
        match (self, position) {
            (Self::Quarter, _) | (_, 0) => "Main beat",
            (Self::Eighth, 1) => "Offbeat eighth",
            (Self::EighthTriplet, 1) => "Triplet 2",
            (Self::EighthTriplet, 2) => "Triplet 3",
            (Self::Sixteenth, 1) => "Sixteenth 2",
            (Self::Sixteenth, 2) => "Offbeat eighth",
            (Self::Sixteenth, 3) => "Sixteenth 4",
            (Self::SixteenthTriplet, 1) => "Sextuplet 2",
            (Self::SixteenthTriplet, 2) => "Sextuplet 3",
            (Self::SixteenthTriplet, 3) => "Sextuplet 4",
            (Self::SixteenthTriplet, 4) => "Sextuplet 5",
            (Self::SixteenthTriplet, 5) => "Sextuplet 6",
            _ => "Subdivision",
        }
    }
}

/// The most clicks per quarter beat any supported grid produces.
pub const MAX_SUBDIVISION_STEPS: u8 = 6;

/// Relative levels for the metronome's click roles.
///
/// Every level is a multiplier in `0..=1` applied on top of the master
/// metronome volume: the bar downbeat uses `accent`, the other main beats use
/// `main`, and the intervening clicks use `subdivisions[position - 1]`.
/// Exactly one level applies to each scheduled click, so a position shared by
/// two grids can never produce a doubled click.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClickMix {
    pub accent: f64,
    pub main: f64,
    /// Index 0 is the first intervening click after a main beat. Stored
    /// arrays that are shorter or longer than today's grid are padded or
    /// truncated, so adding a position later cannot discard an old mix.
    #[serde(deserialize_with = "deserialize_subdivision_levels")]
    pub subdivisions: [f64; MAX_SUBDIVISION_STEPS as usize - 1],
}

fn deserialize_subdivision_levels<'de, D>(
    deserializer: D,
) -> Result<[f64; MAX_SUBDIVISION_STEPS as usize - 1], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let stored = Vec::<f64>::deserialize(deserializer)?;
    let mut levels = [1.0; MAX_SUBDIVISION_STEPS as usize - 1];
    for (level, value) in levels.iter_mut().zip(stored) {
        *level = value;
    }
    Ok(levels)
}

impl Default for ClickMix {
    fn default() -> Self {
        Self {
            accent: 1.0,
            main: 1.0,
            subdivisions: [1.0; MAX_SUBDIVISION_STEPS as usize - 1],
        }
    }
}

impl ClickMix {
    /// Finite levels clamped to the audible range. A stored mix is untrusted
    /// input; an out-of-range or NaN level must not silence or overload a run.
    pub fn clamped(self) -> Self {
        let level = |value: f64| {
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        Self {
            accent: level(self.accent),
            main: level(self.main),
            subdivisions: self.subdivisions.map(level),
        }
    }

    /// The single level that applies to a click at `position` within its beat.
    /// A bar downbeat is an accent regardless of position. This is the
    /// specification `web/js/click-mix.mjs` mirrors in the browser; both
    /// normalise non-finite values to the full level.
    pub fn level(self, position: u8, bar_accent: bool) -> f64 {
        let level = if bar_accent {
            self.accent
        } else if position == 0 {
            self.main
        } else {
            let index = (position.min(MAX_SUBDIVISION_STEPS - 1) - 1) as usize;
            self.subdivisions[index]
        };
        if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
}

/// One main beat's click role in the beat pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeatState {
    Accent,
    #[default]
    Normal,
    Muted,
}

impl BeatState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Accent => "Accent",
            Self::Normal => "Normal",
            Self::Muted => "Muted",
        }
    }

    /// Compact code for the bridge's launch options (`A`/`N`/`M`).
    pub fn code(self) -> char {
        match self {
            Self::Accent => 'A',
            Self::Normal => 'N',
            Self::Muted => 'M',
        }
    }

    pub fn from_code(code: char) -> Self {
        match code {
            'A' => Self::Accent,
            'M' => Self::Muted,
            _ => Self::Normal,
        }
    }

    /// The next state when a beat button is activated.
    pub fn next(self) -> Self {
        match self {
            Self::Accent => Self::Normal,
            Self::Normal => Self::Muted,
            Self::Muted => Self::Accent,
        }
    }
}

/// Per-main-beat click pattern, indexed from the bar's first beat.
///
/// An empty pattern is the standard sound (first beat accented, the rest
/// normal), so a saved record without one keeps today's behaviour. Indexes
/// beyond the stored beats are normal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BeatPattern {
    pub beats: Vec<BeatState>,
}

impl BeatPattern {
    pub fn state(&self, beat: usize) -> BeatState {
        if self.beats.is_empty() {
            return if beat == 0 {
                BeatState::Accent
            } else {
                BeatState::Normal
            };
        }
        self.beats.get(beat).copied().unwrap_or_default()
    }

    /// Set one beat, padding with the standard state first so a later beat can
    /// be edited without losing the earlier ones.
    pub fn set(&mut self, beat: usize, state: BeatState) {
        while self.beats.len() <= beat {
            let index = self.beats.len();
            self.beats.push(if index == 0 {
                BeatState::Accent
            } else {
                BeatState::Normal
            });
        }
        self.beats[beat] = state;
    }

    pub fn cycle(&mut self, beat: usize) {
        self.set(beat, self.state(beat).next());
    }

    /// Bridge launch option: one code per stored beat.
    pub fn codes(&self) -> String {
        self.beats.iter().map(|state| state.code()).collect()
    }
}

/// Quick patterns for the beat editor. Meter-specific ones report when they
/// do not make sense for the current bar instead of being offered blindly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeatPreset {
    Standard,
    QuarterPulse,
    Backbeat,
    HalfTime,
    DownbeatOnly,
    Displaced,
}

impl BeatPreset {
    pub const ALL: [Self; 6] = [
        Self::Standard,
        Self::QuarterPulse,
        Self::Backbeat,
        Self::HalfTime,
        Self::DownbeatOnly,
        Self::Displaced,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::QuarterPulse => "Quarter pulse",
            Self::Backbeat => "Backbeat",
            Self::HalfTime => "Half-time",
            Self::DownbeatOnly => "Downbeat only",
            Self::Displaced => "Displaced",
        }
    }

    pub fn available(self, beats: usize) -> bool {
        match self {
            Self::Backbeat | Self::Displaced | Self::HalfTime => beats >= 2,
            _ => beats >= 1,
        }
    }

    pub fn pattern(self, beats: usize) -> BeatPattern {
        let beats = beats.max(1);
        let mut states = vec![BeatState::Normal; beats];
        match self {
            Self::Standard => states[0] = BeatState::Accent,
            Self::QuarterPulse => {}
            Self::Backbeat => {
                for index in (1..beats).step_by(2) {
                    states[index] = BeatState::Accent;
                }
            }
            Self::HalfTime => {
                // Keep the downbeat audible and accented: without an accent
                // the half-time pulse (beats 1 and 3) has no temporal anchor.
                states[0] = BeatState::Accent;
                for state in states.iter_mut().skip(1) {
                    *state = BeatState::Muted;
                }
                if beats > 2 {
                    states[2] = BeatState::Normal;
                }
            }
            Self::DownbeatOnly => {
                states[0] = BeatState::Accent;
                for state in states.iter_mut().skip(1) {
                    *state = BeatState::Muted;
                }
            }
            Self::Displaced => {
                states[beats - 1] = BeatState::Accent;
            }
        }
        BeatPattern { beats: states }
    }
}

/// One bar's role in a gap cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapPhase {
    /// The click mix, beat pattern and visual timing assistance run normally.
    Audible,
    /// The click runs at the quiet volume (fully silent at zero) while
    /// authoritative scheduling and scoring continue untouched.
    Quiet,
}

impl GapPhase {
    pub fn is_quiet(self) -> bool {
        matches!(self, Self::Quiet)
    }
}

/// A repeating gap cycle for manual practice (D5): `audible_bars` clicked
/// bars followed by `quiet_bars` quieter bars, repeating over the attempt's
/// executed bars.
///
/// The cycle is a function of the *executed* bar index (loop repetitions and
/// non-contiguous selections included), never of elapsed wall clock, so the
/// phase at start, pause/resume, reset, loop and selection boundaries is
/// derived from the bars actually performed. Count-in stays exempt: it is the
/// timing reference and is not part of the cycle.
///
/// The browser's `web/js/gap-click.mjs` resolves per-click audio (phase and
/// click scale at schedule time, mirroring the rules below); Rust owns the
/// stored configuration, its lenient validation/migration, and the live
/// feedback classification (`suppresses_display_beat`), which binds each
/// judgement to the attempt that produced it.
///
/// A disabled cycle (`enabled == false`) keeps its configured counts and
/// volume so re-enabling restores the same cycle; `quiet_bars == 0` means
/// nothing was configured yet. Stored records are untrusted input; bars are
/// clamped into the supported range and a non-finite quiet volume is
/// treated as fully silent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GapCycle {
    pub audible_bars: u8,
    pub quiet_bars: u8,
    /// Whether the cycle is switched on. Disabling preserves the configured
    /// counts and volume so re-enabling restores the same cycle; the stored
    /// `quiet_bars` of a disabled record are its saved configuration, not an
    /// active span.
    #[serde(default)]
    pub enabled: bool,
    /// Whether the cycle has ever run. The reduced-volume seed on first
    /// enable applies only while this is false, so an explicit 0% quiet
    /// volume is never overwritten by a later enable.
    #[serde(default)]
    pub ever_active: bool,
    /// Relative click level for the quiet bars, `0..=1`, applied on top of
    /// the resolved click-mix level. Zero is fully silent.
    pub quiet_volume: f64,
    /// Whether visual timing assistance (metronome lights, the moving
    /// playhead/highway timing reference and live timing feedback) is
    /// suppressed inside quiet bars. Essential static exercise information
    /// stays visible either way.
    pub hide_visual: bool,
}

impl Default for GapCycle {
    fn default() -> Self {
        Self {
            audible_bars: 4,
            quiet_bars: 0,
            enabled: false,
            ever_active: false,
            quiet_volume: 0.0,
            hide_visual: false,
        }
    }
}

impl GapCycle {
    /// Supported bound for each bar count.
    pub const MAX_BARS: u8 = 8;

    /// Strict constructor for an enabled cycle. `audible_bars` must be at
    /// least one (a cycle of only quiet bars would never establish the
    /// pulse); `quiet_bars` may be zero, which disables the cycle.
    pub fn new(audible_bars: u8, quiet_bars: u8) -> Option<Self> {
        if !(1..=Self::MAX_BARS).contains(&audible_bars) || quiet_bars > Self::MAX_BARS {
            return None;
        }
        Some(Self {
            audible_bars,
            quiet_bars,
            enabled: true,
            ever_active: true,
            quiet_volume: 0.0,
            hide_visual: false,
        })
    }

    /// Whether the cycle actually runs. The stored counts survive a disable,
    /// so `quiet_bars > 0` alone cannot mean active.
    pub fn is_active(self) -> bool {
        self.enabled && self.quiet_bars > 0
    }

    /// Bars in one full audible-plus-quiet cycle.
    pub fn cycle_len(self) -> usize {
        (self.audible_bars + self.quiet_bars) as usize
    }

    /// The phase of the cycle at an executed bar index. The first executed
    /// bar of a session is the first audible bar, so a fresh run begins with
    /// support and a resumed run continues from the bar it paused in.
    pub fn phase(self, executed_bar: usize) -> GapPhase {
        if !self.is_active() {
            return GapPhase::Audible;
        }
        let within = executed_bar % self.cycle_len();
        if within >= self.audible_bars as usize {
            GapPhase::Quiet
        } else {
            GapPhase::Audible
        }
    }

    /// Lenient migration of a stored record: bars are clamped into the
    /// supported range (an audible cycle needs at least one audible bar) and
    /// the quiet volume is clamped into the audible range. The enabled flag
    /// is preserved exactly — an explicitly disabled cycle must stay
    /// disabled across every clamp, launch and reload; the legacy-missing
    /// flag is inferred once at settings recovery, not here.
    pub fn clamped(self) -> Self {
        let bars = |value: u8| value.min(Self::MAX_BARS);
        Self {
            audible_bars: bars(self.audible_bars).max(1),
            quiet_bars: bars(self.quiet_bars),
            enabled: self.enabled,
            ever_active: self.ever_active,
            quiet_volume: if self.quiet_volume.is_finite() {
                self.quiet_volume.clamp(0.0, 1.0)
            } else {
                0.0
            },
            hide_visual: self.hide_visual,
        }
    }

    /// Whether visual timing assistance is suppressed in an executed bar:
    /// the hide option is on AND the bar is a quiet one. The option is
    /// independent of the quiet volume, so quiet-audio practice with visible
    /// cues and fully unsupported timing are distinct configurations.
    pub fn suppresses_visual(self, executed_bar: usize) -> bool {
        self.hide_visual && self.is_active() && self.phase(executed_bar).is_quiet()
    }

    /// Whether live feedback for a note at `display_beat` on the source
    /// notation timeline, performed in repetition `iteration` of an attempt
    /// that began `bar_origin` executed bars into the session, falls inside
    /// a quiet bar whose visual assistance is hidden. The executed bar is
    /// `bar_origin + iteration * bars.len() + local`, where `local` indexes
    /// the selected bar containing the position — the same convention the
    /// browser's click scheduler applies. Unmappable positions return
    /// `false`: the caller shows the feedback rather than guessing.
    ///
    /// This is the authoritative classification for live feedback (it binds
    /// each judgement to the attempt that owns it at creation time); the
    /// browser resolves per-click audio only.
    pub fn suppresses_display_beat(
        self,
        bar_origin: usize,
        bars: &[usize],
        bar_beats: f64,
        iteration: usize,
        display_beat: f64,
    ) -> bool {
        if !self.hide_visual || !self.is_active() {
            return false;
        }
        if !(bar_beats.is_finite() && bar_beats > 0.0) || bars.is_empty() {
            return false;
        }
        let Some(local) = bars.iter().position(|bar| {
            let start = *bar as f64 * bar_beats;
            display_beat >= start - 0.000_001 && display_beat < start + bar_beats - 0.000_001
        }) else {
            return false;
        };
        self.suppresses_visual(bar_origin + iteration * bars.len() + local)
    }
}

/// The gap-carry state machine's two advancing transitions, shared by the
/// launch closure so the invariants stay testable:
///
/// - Re-performing the SAME timeline bar (a failed repeat-until-good retry
///   relaunches at `segment_start`) performs a new bar: the carry advances
///   by one. Advancing the TIMELINE instead (a passed bar launching the
///   next segment at `segment_end`) must not add — the executed index
///   already moved with the transport position.
/// - A completed continuous-practice chunk performs every pass of the
///   chunk, and its relaunch restarts the transport at the range origin,
///   so the carry accumulates all of the chunk's bars.
pub fn carry_after_retry(carried: usize) -> usize {
    carried + 1
}

/// Musical bars completed by one continuous-practice chunk: every pass of
/// the chunk's `last_repetition_index + 1` repetitions was performed, so the
/// gap cycle accumulates all of them when the transport restarts at the
/// range origin for the next chunk.
pub fn chunk_completed_bars(bars_len: usize, last_repetition_index: usize) -> usize {
    (last_repetition_index + 1) * bars_len
}

/// Quick gap cycles for the gap editor. They set the bar counts and enable
/// the cycle (seeding a reduced quiet volume when it was never active); the
/// hide-visual option stays as the player configured it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GapPreset {
    FourOne,
    FourTwo,
    TwoTwo,
    OneThree,
    OneSeven,
}

impl GapPreset {
    pub const ALL: [Self; 5] = [
        Self::FourOne,
        Self::FourTwo,
        Self::TwoTwo,
        Self::OneThree,
        Self::OneSeven,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::FourOne => "4/1",
            Self::FourTwo => "4/2",
            Self::TwoTwo => "2/2",
            Self::OneThree => "1/3",
            Self::OneSeven => "1/7",
        }
    }

    /// The preset's `(audible, quiet)` bar counts.
    pub fn bars(self) -> (u8, u8) {
        match self {
            Self::FourOne => (4, 1),
            Self::FourTwo => (4, 2),
            Self::TwoTwo => (2, 2),
            Self::OneThree => (1, 3),
            Self::OneSeven => (1, 7),
        }
    }
}

/// Maximum supported count-in length in bars.
pub const MAX_COUNT_IN_BARS: u8 = 2;

/// Count-in configuration: how many preparation bars to play.
///
/// This is configuration only. Whether a particular execution or transition
/// uses it is a separate choice expressed by [`ExecutionStart`]; a tempo or
/// selection change never intrinsically requires a count-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CountIn {
    #[default]
    Off,
    /// Half a bar, ending on the first practice beat.
    HalfBar,
    Bars(u8),
}

/// Persisted count-in encoding for [`CountIn::HalfBar`].
///
/// The settings format historically stored a whole bar count (`0` off, `1`
/// one bar, `2` two bars), so the half-bar option takes a previously
/// unsupported value rather than renumbering the existing choices.
const STORED_HALF_BAR: u8 = 3;

impl CountIn {
    /// Every option in the order presented to the learner.
    pub const ALL: [Self; 4] = [Self::Off, Self::HalfBar, Self::Bars(1), Self::Bars(2)];

    /// Strict constructor for a stored/requested whole-bar count.
    pub fn new(bars: u8) -> Option<Self> {
        if bars > MAX_COUNT_IN_BARS {
            return None;
        }
        Some(if bars == 0 {
            Self::Off
        } else {
            Self::Bars(bars)
        })
    }

    /// Lenient migration of a whole-bar count-in length: unsupported values
    /// are capped at the longest supported count-in.
    pub fn from_bars(bars: u8) -> Self {
        Self::new(bars).unwrap_or(Self::Bars(MAX_COUNT_IN_BARS))
    }

    /// Decode the persisted/selector encoding.
    ///
    /// `0`, `1` and `2` keep their historical meanings; `3` is half a bar.
    /// Other values migrate to the longest supported count-in.
    pub fn from_stored(value: u8) -> Self {
        if value == STORED_HALF_BAR {
            Self::HalfBar
        } else {
            Self::from_bars(value)
        }
    }

    /// Encode for persistence and the count-in selector.
    pub fn stored(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::HalfBar => STORED_HALF_BAR,
            Self::Bars(bars) => bars,
        }
    }

    /// Whole bars, or `0` for Off and HalfBar.
    pub fn bars(self) -> u8 {
        match self {
            Self::Off | Self::HalfBar => 0,
            Self::Bars(bars) => bars,
        }
    }

    pub fn is_off(self) -> bool {
        self == Self::Off
    }

    /// Preparation beats in a meter whose bar is `bar_beats` long.
    pub fn beats(self, bar_beats: f64) -> f64 {
        let bar_beats = bar_beats.max(0.0);
        match self {
            Self::Off => 0.0,
            Self::HalfBar => bar_beats / 2.0,
            Self::Bars(bars) => f64::from(bars) * bar_beats,
        }
    }
}

/// The explicit choice of preparation for one execution.
///
/// Count-in configuration and the decision to use it are independent. A
/// seamless repetition or a transition at a musical boundary continues the
/// running transport with no preparation; an explicit restart plays the
/// configured count-in on a fresh clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionStart {
    /// Continue the running transport at a musical boundary. Never schedules a
    /// count-in: the bridge adopts the existing clock.
    Seamless,
    /// Start a fresh clock after `count_in` preparation bars.
    Restart { count_in: CountIn },
}

impl ExecutionStart {
    pub fn restart(count_in: CountIn) -> Self {
        Self::Restart { count_in }
    }

    pub fn seamless() -> Self {
        Self::Seamless
    }

    /// Resolve independent configuration and handoff intent into one start.
    ///
    /// A continuation always wins over preparation: adopting the running
    /// transport cannot also schedule a count-in grid (the bridge ignores one
    /// for an adopted run), so requesting both is normalised here instead of
    /// silently dropping the count-in later.
    pub fn resolve(count_in: CountIn, continue_transport: bool) -> Self {
        if continue_transport {
            Self::Seamless
        } else {
            Self::Restart { count_in }
        }
    }

    pub fn count_in(self) -> CountIn {
        match self {
            Self::Seamless => CountIn::Off,
            Self::Restart { count_in } => count_in,
        }
    }

    pub fn continues_transport(self) -> bool {
        self == Self::Seamless
    }

    /// Preparation beats before the first practice beat.
    pub fn preparation_beats(self, bar_beats: f64) -> f64 {
        self.count_in().beats(bar_beats)
    }
}

/// Why a seamless transition cannot be executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionError {
    /// The boundary is not a whole-bar boundary of the running sequence.
    NotAMusicalBoundary,
    /// The boundary precedes the running sequence's origin.
    BeforeOrigin,
}

/// A validated request to hand the running transport to a changed scope or
/// tempo at a musical boundary without a count-in.
///
/// Supported boundaries are whole bars on the running sequence's timeline
/// ([`BarSequence::is_musical_boundary`]): a bar boundary inside a pass or a
/// repetition boundary. The target selection is normalised exactly like any
/// other [`BarSequence`], and the tempo is already validated.
///
/// An invalid request is reported as a [`TransitionError`]; callers must fall
/// back to an explicit [`ExecutionStart::Restart`] instead of adopting the
/// running clock at an unsafe beat.
#[derive(Debug, Clone, PartialEq)]
pub struct SeamlessTransition {
    boundary: f64,
    target_bars: Vec<usize>,
    tempo: Tempo,
}

impl SeamlessTransition {
    pub fn new(
        exercise: &Exercise,
        running: &BarSequence,
        boundary: f64,
        target: &BarSelection,
        tempo: Tempo,
    ) -> Result<Self, TransitionError> {
        if boundary < running.origin() - BOUNDARY_EPSILON {
            return Err(TransitionError::BeforeOrigin);
        }
        if !running.is_musical_boundary(boundary) {
            return Err(TransitionError::NotAMusicalBoundary);
        }
        Ok(Self {
            boundary,
            target_bars: target.resolved(exercise),
            tempo,
        })
    }

    /// Transport beat at which the successor is adopted.
    pub fn boundary(&self) -> f64 {
        self.boundary
    }

    /// Normalised target bars, in performance order.
    pub fn target_bars(&self) -> &[usize] {
        &self.target_bars
    }

    pub fn tempo(&self) -> Tempo {
        self.tempo
    }

    /// The explicit start this transition executes: adopt the running clock
    /// with no preparation.
    pub fn execution_start(&self) -> ExecutionStart {
        ExecutionStart::Seamless
    }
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
            end_tick: 0,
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
    fn scoring_expansion_round_trips_ids_and_shares_loop_identity() {
        let exercise = exercise(4);
        let sequence = BarSequence::new(&exercise, &[1, 2]);
        let presentation = expanded_sequence_hits(&exercise, &sequence, 3);
        let scoring = expanded_sequence_scoring_hits(&exercise, &sequence, 3);
        assert_eq!(presentation.len(), scoring.len());
        assert_eq!(
            presentation
                .iter()
                .map(|hit| hit.id.clone())
                .collect::<Vec<_>>(),
            scoring
                .iter()
                .map(|hit| hit.id.presentation_id())
                .collect::<Vec<_>>()
        );
        assert_eq!(scoring[0].id, "h1-loop1");
        assert_eq!(scoring[3].id, "h2-loop2");
        // Every loop of one source hit shares its source identity instead of
        // allocating a fresh formatted string per looped note.
        assert!(Arc::ptr_eq(&scoring[0].id.source, &scoring[2].id.source));
        assert_eq!(
            scoring.iter().map(|hit| hit.beat).collect::<Vec<_>>(),
            presentation.iter().map(|hit| hit.beat).collect::<Vec<_>>()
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
    fn sequence_tempo_map_uses_the_same_scaling_rule_as_the_whole_exercise() {
        let mut exercise = exercise(2);
        exercise.tempo_bpm = 100.0;
        exercise.tempo_map = vec![TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 100.0,
        }];
        let sequence = BarSequence::new(&exercise, &[1]);
        let scaled = scaled_sequence_tempo_map(&exercise, &sequence, 1, 50.0);
        let expected = expanded_sequence_tempo_map(&exercise, &sequence, 1)
            .into_iter()
            .map(|mut change| {
                change.bpm *= 0.5;
                change
            })
            .collect::<Vec<_>>();
        assert_eq!(scaled, expected);
        assert_eq!(scaled[0].bpm, 50.0);
        assert_eq!(scaled[0].beat, 4.0);
        assert_eq!(scaled_tempo_map(&exercise, 1, 50.0)[0].bpm, 50.0);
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

    #[test]
    fn tempo_supported_range_and_relative_adjustment_share_one_rule() {
        assert_eq!(Tempo::new(120.0), Some(Tempo::clamped(120.0)));
        assert_eq!(
            Tempo::new(TEMPO_MIN_BPM),
            Some(Tempo::clamped(TEMPO_MIN_BPM))
        );
        assert_eq!(
            Tempo::new(TEMPO_MAX_BPM),
            Some(Tempo::clamped(TEMPO_MAX_BPM))
        );
        assert_eq!(Tempo::new(TEMPO_MIN_BPM - 1.0), None);
        assert_eq!(Tempo::new(TEMPO_MAX_BPM + 1.0), None);
        assert_eq!(Tempo::new(f64::NAN), None);
        assert_eq!(Tempo::clamped(f64::NAN).bpm(), TEMPO_MIN_BPM);

        let middle = Tempo::clamped(100.0);
        assert_eq!(middle.adjusted(5.0), Tempo::clamped(105.0));
        assert_eq!(
            Tempo::clamped(TEMPO_MAX_BPM).adjusted(1.0).bpm(),
            TEMPO_MAX_BPM
        );
        assert_eq!(
            Tempo::clamped(TEMPO_MIN_BPM).adjusted(-1.0).bpm(),
            TEMPO_MIN_BPM
        );
        assert!(Tempo::clamped(TEMPO_MAX_BPM).is_at_max());
        assert!(Tempo::clamped(TEMPO_MIN_BPM).is_at_min());
        assert!(!Tempo::clamped(120.0).is_at_max());
    }

    #[test]
    fn subdivision_supports_only_the_scheduler_values() {
        assert_eq!(Subdivision::ALL.map(Subdivision::steps), [1, 2, 3, 4, 6]);
        assert_eq!(Subdivision::new(0), None);
        assert_eq!(Subdivision::new(5), None);
        assert_eq!(Subdivision::new(3), Some(Subdivision::EighthTriplet));
        assert_eq!(Subdivision::new(6), Some(Subdivision::SixteenthTriplet));
        assert_eq!(Subdivision::new(4), Some(Subdivision::Sixteenth));
        assert_eq!(Subdivision::from_stored(5), Subdivision::Quarter);
        assert_eq!(Subdivision::from_stored(2).tone_interval(), "8n");
        assert_eq!(Subdivision::from_stored(3).tone_interval(), "8t");
        assert_eq!(Subdivision::from_stored(6).tone_interval(), "16t");
        assert_eq!(Subdivision::Sixteenth.label(), "Sixteenth notes");
        assert_eq!(Subdivision::EighthTriplet.steps(), 3);
        assert_eq!(Subdivision::SixteenthTriplet.steps(), 6);
    }

    #[test]
    fn click_mix_maps_one_role_per_click_and_clamps_stored_levels() {
        let default = ClickMix::default();
        assert_eq!(default.level(0, false), 1.0);
        assert_eq!(default.level(0, true), 1.0);
        assert_eq!(default.level(3, false), 1.0);
        let mix = ClickMix {
            accent: 1.0,
            main: 0.8,
            subdivisions: [0.15, 0.4, 0.15, 0.2, 0.1],
        };
        // The bar downbeat always wins over the position level.
        assert_eq!(mix.level(0, true), 1.0);
        assert_eq!(mix.level(0, false), 0.8);
        assert_eq!(mix.level(1, false), 0.15);
        // Shared positions resolve through the same single lookup.
        assert_eq!(mix.level(2, false), 0.4);
        assert_eq!(mix.level(5, false), 0.1);
        let clamped = ClickMix {
            accent: f64::NAN,
            main: 4.0,
            subdivisions: [-1.0, 0.5, f64::INFINITY, 2.0, 0.0],
        }
        .clamped();
        assert_eq!(clamped.accent, 1.0);
        assert_eq!(clamped.main, 1.0);
        assert_eq!(clamped.subdivisions, [0.0, 0.5, 1.0, 1.0, 0.0]);
    }

    #[test]
    fn click_mix_persists_with_defaults_for_missing_fields() {
        let full = ClickMix {
            accent: 1.0,
            main: 0.5,
            subdivisions: [0.25, 0.5, 0.25, 0.0, 0.0],
        };
        let json = serde_json::to_string(&full).unwrap();
        assert_eq!(serde_json::from_str::<ClickMix>(&json).unwrap(), full);
        // Older records without the field keep the current sound.
        let partial: ClickMix = serde_json::from_str(r#"{"main":0.5}"#).unwrap();
        assert_eq!(partial.accent, 1.0);
        assert_eq!(partial.main, 0.5);
        assert_eq!(partial.subdivisions, [1.0; 5]);
        // Shorter or longer stored arrays are padded/truncated, not rejected.
        let short: ClickMix = serde_json::from_str(r#"{"subdivisions":[0.5]}"#).unwrap();
        assert_eq!(short.subdivisions, [0.5, 1.0, 1.0, 1.0, 1.0]);
        let long: ClickMix =
            serde_json::from_str(r#"{"subdivisions":[0.1,0.2,0.3,0.4,0.5,0.6,0.7]}"#).unwrap();
        assert_eq!(long.subdivisions, [0.1, 0.2, 0.3, 0.4, 0.5]);
    }

    #[test]
    fn beat_pattern_defaults_to_standard_and_cycles_one_beat() {
        let pattern = BeatPattern::default();
        assert_eq!(pattern.state(0), BeatState::Accent);
        assert_eq!(pattern.state(3), BeatState::Normal);
        let mut pattern = BeatPattern::default();
        pattern.cycle(2);
        // Padding keeps the standard accent on beat 1.
        assert_eq!(
            pattern.beats,
            vec![BeatState::Accent, BeatState::Normal, BeatState::Muted]
        );
        pattern.cycle(2);
        assert_eq!(pattern.state(2), BeatState::Accent);
        pattern.cycle(2);
        assert_eq!(pattern.state(2), BeatState::Normal);
        assert_eq!(pattern.codes(), "ANN");
        assert_eq!(BeatState::from_code('M'), BeatState::Muted);
    }

    #[test]
    fn beat_presets_follow_the_meter_and_decline_when_meaningless() {
        assert_eq!(
            BeatPreset::Standard.pattern(4).beats,
            vec![
                BeatState::Accent,
                BeatState::Normal,
                BeatState::Normal,
                BeatState::Normal
            ]
        );
        assert_eq!(
            BeatPreset::Backbeat.pattern(4).beats,
            vec![
                BeatState::Normal,
                BeatState::Accent,
                BeatState::Normal,
                BeatState::Accent
            ]
        );
        assert_eq!(
            BeatPreset::QuarterPulse.pattern(3).beats,
            vec![BeatState::Normal; 3]
        );
        assert_eq!(
            BeatPreset::DownbeatOnly.pattern(4).beats,
            vec![
                BeatState::Accent,
                BeatState::Muted,
                BeatState::Muted,
                BeatState::Muted
            ]
        );
        assert_eq!(
            BeatPreset::Displaced.pattern(4).beats,
            vec![
                BeatState::Normal,
                BeatState::Normal,
                BeatState::Normal,
                BeatState::Accent
            ]
        );
        assert_eq!(
            BeatPreset::HalfTime.pattern(4).beats,
            vec![
                BeatState::Accent,
                BeatState::Muted,
                BeatState::Normal,
                BeatState::Muted
            ]
        );
        assert_eq!(
            BeatPreset::HalfTime.pattern(2).beats,
            vec![BeatState::Accent, BeatState::Muted]
        );
        assert!(BeatPreset::Backbeat.available(4));
        assert!(!BeatPreset::Backbeat.available(1));
        assert!(!BeatPreset::Displaced.available(1));
        assert!(!BeatPreset::HalfTime.available(1));
        assert!(BeatPreset::HalfTime.available(2));
        assert!(BeatPreset::Standard.available(1));
    }

    #[test]
    fn beat_pattern_persists_and_defaults_leniently() {
        let pattern = BeatPattern {
            beats: vec![BeatState::Accent, BeatState::Muted],
        };
        let json = serde_json::to_string(&pattern).unwrap();
        assert_eq!(serde_json::from_str::<BeatPattern>(&json).unwrap(), pattern);
        let partial: BeatPattern = serde_json::from_str("{}").unwrap();
        assert_eq!(partial, BeatPattern::default());
    }

    #[test]
    fn count_in_configuration_is_independent_from_its_use() {
        assert_eq!(CountIn::from_bars(0), CountIn::Off);
        assert_eq!(CountIn::from_bars(1), CountIn::Bars(1));
        assert_eq!(CountIn::from_bars(9), CountIn::Bars(MAX_COUNT_IN_BARS));
        assert_eq!(CountIn::new(3), None);
        assert_eq!(CountIn::Bars(2).beats(4.0), 8.0);
        assert_eq!(CountIn::Off.beats(4.0), 0.0);
        assert!(CountIn::Off.is_off());
        assert_eq!(
            CountIn::ALL,
            [
                CountIn::Off,
                CountIn::HalfBar,
                CountIn::Bars(1),
                CountIn::Bars(2)
            ]
        );
    }

    fn gap(audible: u8, quiet: u8, volume: f64, hide: bool) -> GapCycle {
        GapCycle {
            audible_bars: audible,
            quiet_bars: quiet,
            enabled: quiet > 0,
            ever_active: quiet > 0,
            quiet_volume: volume,
            hide_visual: hide,
        }
    }

    #[test]
    fn gap_carry_transitions_pin_the_relaunch_invariants() {
        // Re-performing the SAME timeline bar (a failed retry) advances the
        // carry by one per attempt.
        assert_eq!(carry_after_retry(0), 1);
        assert_eq!(carry_after_retry(1), 2);
        assert_eq!(
            carry_after_retry(carry_after_retry(carry_after_retry(0))),
            3
        );
        // A completed chunk contributes every pass, so chunks accumulate
        // even when the cycle length does not divide the chunk size.
        assert_eq!(chunk_completed_bars(4, 239), 960);
        assert_eq!(chunk_completed_bars(1, 239), 240);
        let two_chunks = chunk_completed_bars(1, 239) + chunk_completed_bars(1, 239);
        assert_eq!(two_chunks, 480);
    }

    #[test]
    fn gap_seeding_applies_only_to_the_first_ever_enable() {
        // A fresh cycle seeds a reduced volume on first enable; afterwards
        // an explicit 0% quiet volume is never overwritten.
        let fresh = GapCycle::default();
        assert!(!fresh.ever_active);
        let enabled = GapCycle {
            quiet_bars: 2,
            enabled: true,
            ever_active: true,
            quiet_volume: 0.0,
            ..fresh
        };
        assert!(enabled.ever_active);
        assert_eq!(enabled.quiet_volume, 0.0);
        // clamped preserves the ever-active marker alongside the flag.
        assert!(enabled.clamped().ever_active);
        assert!(!GapCycle::default().clamped().ever_active);
    }

    #[test]
    fn gap_phase_follows_executed_bars() {
        let cycle = gap(4, 2, 0.25, false);
        // The cycle starts audible: N clicked bars then M quiet ones, and
        // the phase repeats over executed bars (loops and non-contiguous
        // selections included).
        assert!(!cycle.phase(0).is_quiet());
        assert!(!cycle.phase(3).is_quiet());
        assert!(cycle.phase(4).is_quiet());
        assert!(cycle.phase(5).is_quiet());
        assert!(!cycle.phase(6).is_quiet());
        assert!(cycle.phase(10).is_quiet());
        // A disabled cycle is always audible regardless of the index: the
        // stored counts survive a disable but do not run.
        assert!(!gap(4, 0, 0.0, false).phase(4).is_quiet());
    }

    #[test]
    fn gap_suppresses_display_beat_binds_feedback_to_its_owning_attempt() {
        // A non-contiguous selection of bars 2 and 5 in 4/4. Display
        // positions live on the notation axis (bar index times bar length);
        // executed bars are bar_origin + iteration * bars + local.
        let bars = [2usize, 5];
        let bar_beats = 4.0;
        let cycle = gap(2, 2, 0.0, true);
        // Bar 2's span, first pass, no carry: executed bar 0 -> audible.
        assert!(!cycle.suppresses_display_beat(0, &bars, bar_beats, 0, 8.5));
        // Bar 5's span, second pass: executed 0 + 1*2+1 = 3 -> quiet.
        assert!(cycle.suppresses_display_beat(0, &bars, bar_beats, 1, 20.5));
        // The same display position on the third pass is audible again.
        assert!(!cycle.suppresses_display_beat(0, &bars, bar_beats, 2, 8.5));
        // A carried origin shifts the classification exactly like the click
        // scheduler: with 3 executed bars already performed, the position
        // that was audible at origin 0 is quiet now (executed 3), and with
        // 4 it is audible again on the third pass (8 % 4 = 0).
        assert!(cycle.suppresses_display_beat(3, &bars, bar_beats, 0, 8.5));
        assert!(!cycle.suppresses_display_beat(4, &bars, bar_beats, 2, 8.5));
        // Positions between selected bars' spans (they cannot occur in
        // valid projections) stay visible rather than guessed.
        assert!(!cycle.suppresses_display_beat(0, &bars, bar_beats, 0, 14.0));
        // Quiet audio (hide option off) and a disabled cycle never
        // suppress, whatever the position.
        assert!(!gap(2, 2, 0.0, false).suppresses_display_beat(0, &bars, bar_beats, 1, 20.5));
        assert!(!gap(2, 0, 0.0, true).suppresses_display_beat(0, &bars, bar_beats, 1, 20.5));
        // Unusable mapping context stays visible rather than guessed.
        assert!(!cycle.suppresses_display_beat(0, &[], bar_beats, 1, 20.5));
        assert!(!cycle.suppresses_display_beat(0, &bars, 0.0, 1, 20.5));
    }

    #[test]
    fn gap_cycle_validates_bar_counts() {
        assert_eq!(GapCycle::new(0, 2), None);
        assert_eq!(GapCycle::new(9, 1), None);
        assert_eq!(GapCycle::new(4, 9), None);
        assert_eq!(
            GapCycle::new(1, 0),
            Some(GapCycle {
                audible_bars: 1,
                quiet_bars: 0,
                enabled: true,
                ever_active: true,
                quiet_volume: 0.0,
                hide_visual: false
            })
        );
        assert!(GapCycle::new(4, 2).is_some_and(|cycle| cycle.is_active()));
        assert!(!GapCycle::default().is_active());
        // Every preset's counts are constructible and inside the bound.
        for preset in GapPreset::ALL {
            let (audible, quiet) = preset.bars();
            assert!(
                GapCycle::new(audible, quiet).is_some(),
                "{}",
                preset.label()
            );
            assert!((audible + quiet) as usize <= 16);
        }
    }

    #[test]
    fn gap_stored_records_migrate_leniently() {
        // A pre-`enabled` legacy record with quiet bars was necessarily an
        // active cycle; the recovery boundary (settings.rs) infers that, so
        // clamped() must preserve the flag as-is rather than resurrect a
        // cycle the player explicitly disabled.
        let legacy: GapCycle = serde_json::from_str(
            r#"{"audibleBars":4,"quietBars":2,"quietVolume":0.25,"hideVisual":true}"#,
        )
        .unwrap();
        assert!(!legacy.enabled);
        assert!(!legacy.clamped().is_active());
        // An explicitly disabled configured cycle stays disabled across a
        // clamp — the round-2 regression this pins.
        let disabled = gap(4, 2, 0.25, true);
        assert!(
            !GapCycle {
                enabled: false,
                ..disabled
            }
            .clamped()
            .is_active()
        );
        // A malformed audible count cannot produce a cycle of only quiet
        // bars: clamping always keeps at least one audible bar.
        let zero_audible: GapCycle =
            serde_json::from_str(r#"{"audibleBars":0,"quietBars":2,"enabled":true}"#).unwrap();
        assert_eq!(zero_audible.clamped().audible_bars, 1);
        assert!(zero_audible.clamped().is_active());
        let full: GapCycle = serde_json::from_str(
            r#"{"audibleBars":4,"quietBars":2,"enabled":true,"everActive":true,"quietVolume":0.25,"hideVisual":true}"#,
        )
        .unwrap();
        assert_eq!(full, gap(4, 2, 0.25, true));
        // The ever-active marker is optional in stored records (older
        // writers omit it); its absence alone never re-enables anything.
        let no_marker: GapCycle = serde_json::from_str(
            r#"{"audibleBars":4,"quietBars":2,"enabled":true,"quietVolume":0.25,"hideVisual":true}"#,
        )
        .unwrap();
        assert!(no_marker.enabled);
        assert!(!no_marker.ever_active);
        // Missing fields keep the disabled default, so older records without
        // a gap section read as today's continuous click.
        let partial: GapCycle = serde_json::from_str("{}").unwrap();
        assert_eq!(partial, GapCycle::default());
        // Out-of-range bars clamp into a schedulable cycle instead of
        // producing something unschedulable; a missing volume field takes
        // serde's numeric default (0.0), which stays fully silent rather than
        // an unexpected full-level click. The absent enabled flag stays
        // absent for clamped() — recovery infers it, not the clamp.
        let raw: GapCycle = serde_json::from_str(r#"{"audibleBars":200,"quietBars":200}"#).unwrap();
        let clamped = raw.clamped();
        assert_eq!(clamped.audible_bars, GapCycle::MAX_BARS);
        assert_eq!(clamped.quiet_bars, GapCycle::MAX_BARS);
        assert_eq!(clamped.quiet_volume, 0.0);
        assert!(!clamped.is_active());
    }

    #[test]
    fn half_bar_count_in_uses_half_a_bar_and_keeps_stored_values() {
        // Two quarter-note beats in 4/4, and half of a three-beat bar.
        assert_eq!(CountIn::HalfBar.beats(4.0), 2.0);
        assert_eq!(CountIn::HalfBar.beats(3.0), 1.5);
        assert!(!CountIn::HalfBar.is_off());

        // Historical stored values keep their meaning; half a bar is an
        // additional value, not a renumbering of the existing options.
        assert_eq!(CountIn::from_stored(0), CountIn::Off);
        assert_eq!(CountIn::from_stored(1), CountIn::Bars(1));
        assert_eq!(CountIn::from_stored(2), CountIn::Bars(2));
        assert_eq!(CountIn::from_stored(3), CountIn::HalfBar);
        assert_eq!(CountIn::from_stored(9), CountIn::Bars(MAX_COUNT_IN_BARS));
        assert_eq!(
            CountIn::ALL.map(CountIn::stored),
            [0, 3, 1, 2],
            "selector and settings values preserve the historical encoding"
        );
        for count_in in CountIn::ALL {
            assert_eq!(CountIn::from_stored(count_in.stored()), count_in);
        }
    }

    #[test]
    fn execution_start_normalises_preparation_and_continuation() {
        let bar_beats = 4.0;
        let restart = ExecutionStart::resolve(CountIn::Bars(1), false);
        assert_eq!(
            restart,
            ExecutionStart::Restart {
                count_in: CountIn::Bars(1)
            }
        );
        assert_eq!(restart.preparation_beats(bar_beats), 4.0);
        assert_eq!(
            ExecutionStart::restart(CountIn::HalfBar).preparation_beats(bar_beats),
            2.0
        );
        assert!(!restart.continues_transport());

        // A continuation cannot also schedule preparation: the bridge adopts
        // the running clock and ignores a count-in grid.
        let seamless = ExecutionStart::resolve(CountIn::Bars(1), true);
        assert_eq!(seamless, ExecutionStart::Seamless);
        assert_eq!(seamless.count_in(), CountIn::Off);
        assert_eq!(seamless.preparation_beats(bar_beats), 0.0);
        assert!(seamless.continues_transport());

        assert_eq!(
            ExecutionStart::restart(CountIn::Off).preparation_beats(bar_beats),
            0.0
        );
    }
    #[test]
    fn musical_boundaries_accept_bar_and_repetition_boundaries() {
        let sequence = BarSequence::new(&exercise(4), &[1, 2]);
        assert!(sequence.is_musical_boundary(4.0)); // origin
        assert!(sequence.is_musical_boundary(8.0)); // bar boundary
        assert!(sequence.is_musical_boundary(12.0)); // repetition boundary
        assert!(!sequence.is_musical_boundary(5.0));
        assert!(!sequence.is_musical_boundary(3.999));
        assert!(!sequence.is_musical_boundary(0.0)); // before origin
    }
    #[test]
    fn seamless_transition_validates_the_boundary_and_keeps_target_scope() {
        let exercise = exercise(4);
        let running = BarSequence::new(&exercise, &[1, 2]);
        let tempo = Tempo::clamped(90.0);
        let target = BarSelection::from_bars(&[3, 2, 2]);
        let transition = SeamlessTransition::new(&exercise, &running, 8.0, &target, tempo)
            .expect("8.0 is a bar boundary");
        assert_eq!(transition.boundary(), 8.0);
        assert_eq!(transition.target_bars(), &[2, 3]);
        assert_eq!(transition.tempo(), tempo);
        assert_eq!(transition.execution_start(), ExecutionStart::Seamless);
        assert_eq!(
            transition
                .execution_start()
                .preparation_beats(running.bar_beats()),
            0.0
        );
        assert_eq!(
            SeamlessTransition::new(&exercise, &running, 5.0, &target, tempo),
            Err(TransitionError::NotAMusicalBoundary)
        );
        assert_eq!(
            SeamlessTransition::new(&exercise, &running, 0.0, &target, tempo),
            Err(TransitionError::BeforeOrigin)
        );
    }
}
