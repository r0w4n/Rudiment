//! Selection of one recurring required-note issue across comparable passes
//! (#677–#678, Coach C05b1–C05b2).
//!
//! This is the decision owner for note-level timing recurrence. It consumes
//! only settled, comparable canonical attempt records — the same comparability
//! the diagnosis policy uses — and reports at most one target: the expected
//! note position that landed early or late in the most distinct completed
//! passes. Confirmed misses use the expected note identity; extras and
//! wrong-instrument hits never create an expected-beat candidate. It never
//! reads live feedback or changes transport, support or precision.
//!
//! The comparable-pass evidence deliberately includes familiarisation
//! attempts: a repeated note issue is a fact about the material and the
//! performance, not progression evidence, so it must not wait for
//! the policy's assessment window to open. Progression itself keeps its own
//! thresholds; nothing here gates on 80% or 95% accuracy.
//!
//! One definition of each teaching quantity lives here:
//!
//! * **affected pass** — one distinct completed comparable attempt in which
//!   the candidate expected note was missed or canonically matched late (or
//!   early) at least once. Several errors inside one pass are still one
//!   affected pass.
//! * **observed count** — total confirmed misses or canonically matched errors
//!   of the candidate across the comparable passes.
//! * **affected-note rate** — observed count divided by the candidate note's
//!   eligible required opportunities: its canonically matched occurrences
//!   across the same comparable passes.
//! * **minimum recurrence** — [`MIN_REPEATED_TIMING_PASSES`]: the candidate
//!   must have been affected in at least this many distinct passes. Two
//!   errors inside a single pass never earn "twice".

use super::observation::{AttemptObservation, NoteTimingOutcome, NoteTimingRecord};
use super::state::AttemptRecord;
use crate::Instrument;
use std::collections::{BTreeMap, BTreeSet};

/// Distinct completed passes required before one expected-note issue is called
/// repeated. Version-one default to calibrate; never one isolated error.
pub const MIN_REPEATED_TIMING_PASSES: u32 = 2;

/// The single selected repeated note issue at an attempt boundary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepeatedTimingTarget {
    /// Source bar (0-based) of the expected note.
    pub bar: usize,
    /// Position inside the bar as integer micro-beats.
    pub offset_micro_beats: i64,
    pub instrument: Instrument,
    /// The repeated outcome: Missed, Early or Late, never OnTime.
    pub direction: NoteTimingOutcome,
    /// Stable position in the authored expected-note sequence.
    pub authored_order: usize,
    /// Distinct comparable passes in which the note had this outcome.
    pub affected_passes: u32,
    /// Total misses or matched timing errors for this note across comparable
    /// passes.
    pub observed_count: u32,
    /// The note's required occurrences (any outcome) across the same passes.
    pub opportunities: u32,
    /// Comparable settled passes the selection was made from.
    pub comparable_passes: u32,
}

impl RepeatedTimingTarget {
    /// The affected-note rate over the note's matched opportunities.
    pub fn affected_rate(&self) -> f64 {
        if self.opportunities == 0 {
            return 0.0;
        }
        f64::from(self.observed_count) / f64::from(self.opportunities)
    }

    /// The 1-based beat number inside the bar, derived from the offset.
    pub fn beat_label(&self) -> String {
        beat_label(self.offset_micro_beats)
    }
}

/// The 1-based beat label for a within-bar offset in integer micro-beats. A
/// position exactly on a beat is shown as that beat; a fractional position
/// keeps its fraction (trailing zeros trimmed) so the text never claims an
/// on-beat placement the evidence does not show.
pub fn beat_label(offset_micro_beats: i64) -> String {
    let beats = offset_micro_beats as f64 / 1_000_000.0 + 1.0;
    let rounded = (beats * 1_000_000.0).round() / 1_000_000.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{}", rounded.round() as i64)
    } else {
        let text = format!("{rounded:.6}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Ordering key that restores original score order for equal candidates.
type PositionKey = (usize, i64, Instrument, usize);
type NoteKey = (usize, i64, Instrument, usize, NoteTimingOutcome);

/// Select the one recurring required-note issue to name at this boundary.
///
/// `attempts` is the retained attempt history (the current attempt included
/// when the caller records before deciding, as [`super::LearningSession`]
/// does). Only attempts comparable with `current` participate: same exercise,
/// material hash, track and performed bar sequence, and practice conditions
/// that are comparable in tempo, click support, practice tolerance, material
/// cap and canonical windows. A changed comparison key can never inherit a
/// recurrence. Selection is deterministic under any input enumeration order:
/// candidates are collected into ordered maps. Recurring misses outrank
/// recurring timing errors; within each class they are ranked by affected-pass
/// count, exact affected-note rate, then authored score order.
/// C05a: comparable-pass evidence contract (material/hash, track, ordered
/// source bars, conditions) is enforced below; a section pass cannot promote
/// a full-selection recurrence.
/// C05b3: localise conflicting timing advice over repeated timing errors (slice 3).
pub fn select_repeated_timing_target(
    attempts: &[AttemptRecord],
    current: &AttemptObservation,
) -> Option<RepeatedTimingTarget> {
    if !current.outcome.is_settled()
        || current.canonical.expected == 0
        || current.canonical.matched() == 0
    {
        return None;
    }
    // C04 recovery takes precedence for unusable cases (NoHits /
    // NoAttributableMatches). A pass with no canonically matched hit cannot
    // contribute recurring-miss evidence: the scorer reports every required
    // note as missed, but no attributable performance occurred.
    if current.note_timing.is_empty() {
        return None;
    }
    let comparable: Vec<&AttemptRecord> = attempts
        .iter()
        .filter(|record| {
            record.exercise == current.exercise
                && record.content_hash == current.content_hash
                && record.selected_track == current.selected_track
                && record.performed_bars == current.performed_bars
                && record.canonical.expected > 0
                && record.canonical.matched() > 0
                && record.outcome.is_settled()
                && record.conditions.comparable_with(current.conditions)
        })
        .collect();
    let comparable_passes = comparable.len() as u32;
    if comparable_passes < MIN_REPEATED_TIMING_PASSES {
        return None;
    }

    // Per distinct pass (attempt id), the aggregated per-note outcomes of that
    // pass. Deduplicating by attempt id first means a duplicate callback can
    // never inflate an affected-pass count. Same-id records are assumed to
    // agree (a duplicate boundary callback re-delivers identical content);
    // last-wins would otherwise make the aggregation depend on enumeration
    // order and break the reversal-invariance guarantee.
    let mut passes: BTreeMap<u64, &[NoteTimingRecord]> = BTreeMap::new();
    for record in &comparable {
        passes.insert(record.attempt, record.note_timing.as_slice());
    }

    // Errors per candidate key, and matched opportunities per note position.
    let mut errors: BTreeMap<NoteKey, (BTreeSet<u64>, u32)> = BTreeMap::new();
    let mut opportunities: BTreeMap<PositionKey, u32> = BTreeMap::new();
    for (attempt, records) in &passes {
        for record in records.iter() {
            let position = (
                record.bar,
                record.offset_micro_beats,
                record.instrument,
                record.authored_order,
            );
            *opportunities.entry(position).or_insert(0) += record.count;
            if record.outcome.is_timing_error() || record.outcome.is_miss() {
                let entry = errors
                    .entry((
                        record.bar,
                        record.offset_micro_beats,
                        record.instrument,
                        record.authored_order,
                        record.outcome,
                    ))
                    .or_default();
                entry.0.insert(*attempt);
                entry.1 += record.count;
            }
        }
    }

    let candidates = errors
        .into_iter()
        .filter(|(_, (passes, _))| passes.len() as u32 >= MIN_REPEATED_TIMING_PASSES)
        .map(|(key, (passes, observed_count))| {
            let (bar, offset_micro_beats, instrument, authored_order, direction) = key;
            RepeatedTimingTarget {
                bar,
                offset_micro_beats,
                instrument,
                direction,
                authored_order,
                affected_passes: passes.len() as u32,
                observed_count,
                opportunities: opportunities
                    .get(&(bar, offset_micro_beats, instrument, authored_order))
                    .copied()
                    .unwrap_or(0),
                comparable_passes,
            }
        })
        .collect::<Vec<_>>();
    candidates.into_iter().max_by(compare_targets)
}

/// Misses take precedence over timing faults once they independently qualify
/// as recurring. Within either class, rank distinct affected passes, then the
/// exact affected-note fraction, then authored score order. Cross-multiplying
/// integer counts avoids floating-point ties changing the selected target.
fn compare_targets(a: &RepeatedTimingTarget, b: &RepeatedTimingTarget) -> std::cmp::Ordering {
    let rate_order = (u64::from(a.observed_count) * u64::from(b.opportunities))
        .cmp(&(u64::from(b.observed_count) * u64::from(a.opportunities)));
    a.direction
        .is_miss()
        .cmp(&b.direction.is_miss())
        .then(a.affected_passes.cmp(&b.affected_passes))
        .then(rate_order)
        // Reverse of score order: max_by should retain the earliest authored
        // target when simultaneous candidates have otherwise equal evidence.
        .then(
            (
                b.bar,
                b.offset_micro_beats,
                b.authored_order,
                b.instrument,
                b.direction,
            )
                .cmp(&(
                    a.bar,
                    a.offset_micro_beats,
                    a.authored_order,
                    a.instrument,
                    a.direction,
                )),
        )
}

/// The player-facing name of an instrument. One definition for the Rust
/// domain: the web layer reuses this instead of keeping a second table.
pub fn instrument_label(instrument: Instrument) -> &'static str {
    match instrument {
        Instrument::Kick => "kick",
        Instrument::Snare => "snare",
        Instrument::ClosedHat | Instrument::PedalHat => "closed hi-hat",
        Instrument::OpenHat => "open hi-hat",
        Instrument::Tom1 => "tom 1",
        Instrument::Tom2 => "tom 2",
        Instrument::Tom3 => "floor tom",
        Instrument::Ride => "ride",
        Instrument::Crash => "crash",
        _ => "drum",
    }
}

/// How many times the error happened, in words: "twice", "three times".
pub fn times_word(count: u32) -> String {
    match count {
        2 => "twice".into(),
        other => format!("{} times", super::guidance::count_word(other as usize)),
    }
}

/// The playable placement instruction: with the click when one is audible,
/// otherwise with the pulse, which never claims an audible click.
pub fn placement_word(metronome: super::observation::MetronomeSupport) -> &'static str {
    if metronome == super::observation::MetronomeSupport::Off {
        "pulse"
    } else {
        "click"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::observation::{AttemptOutcome, MetronomeSupport};
    use crate::learning::observation::{CanonicalAttemptResult, PracticeConditions};

    fn conditions(bpm: f64, metronome: MetronomeSupport, tolerance: f64) -> PracticeConditions {
        PracticeConditions::new(bpm, metronome, tolerance, 100.0)
    }

    /// A 4-bar, 16-quarter-note selection performed in full.
    fn observation(
        attempt: u64,
        conditions: PracticeConditions,
        note_timing: Vec<NoteTimingRecord>,
    ) -> AttemptObservation {
        let mut observation =
            AttemptObservation::new(attempt, "exercise", (0..4).collect(), conditions);
        let matched = note_timing
            .iter()
            .map(|record| record.count as usize)
            .sum::<usize>();
        let late = note_timing
            .iter()
            .filter(|record| record.outcome == NoteTimingOutcome::Late)
            .map(|record| record.count as usize)
            .sum::<usize>();
        let early = note_timing
            .iter()
            .filter(|record| record.outcome == NoteTimingOutcome::Early)
            .map(|record| record.count as usize)
            .sum::<usize>();
        observation.canonical = CanonicalAttemptResult {
            expected: 16,
            perfect: matched - late - early,
            early,
            late,
            ..CanonicalAttemptResult::default()
        };
        observation.note_timing = note_timing;
        observation
    }

    fn record(observation: &AttemptObservation) -> AttemptRecord {
        AttemptRecord {
            attempt: observation.attempt,
            exercise: observation.exercise.clone(),
            content_hash: observation.content_hash.clone(),
            selected_track: observation.selected_track,
            performed_bars: observation.performed_bars.clone(),
            conditions: observation.conditions,
            canonical: observation.canonical,
            familiarisation: false,
            progression_eligible: true,
            bar_failures: Vec::new(),
            bar_timing: Vec::new(),
            note_timing: observation.note_timing.clone(),
            patterns: Vec::new(),
            outcome: observation.outcome,
        }
    }

    /// A matched snare timing record: 16 notes per pass, one per beat.
    fn timing(bar: usize, beat: f64, outcome: NoteTimingOutcome) -> NoteTimingRecord {
        NoteTimingRecord {
            bar,
            offset_micro_beats: ((beat - 1.0) * 1_000_000.0).round() as i64,
            instrument: Instrument::Snare,
            outcome,
            count: 1,
            authored_order: bar * 4 + beat as usize - 1,
        }
    }

    /// Full 16-note pass; `late` and `early` name the affected beat positions
    /// as (bar, beat-in-bar, 1-based).
    fn pass(
        attempt: u64,
        conditions: PracticeConditions,
        late: &[(usize, f64)],
        early: &[(usize, f64)],
    ) -> AttemptObservation {
        let mut records = Vec::new();
        for bar in 0..4 {
            for beat in 1..=4 {
                let position = (bar, beat as f64);
                let outcome = if late.contains(&position) {
                    NoteTimingOutcome::Late
                } else if early.contains(&position) {
                    NoteTimingOutcome::Early
                } else {
                    NoteTimingOutcome::OnTime
                };
                records.push(timing(bar, beat as f64, outcome));
            }
        }
        observation(attempt, conditions, records)
    }

    fn state_with(observations: &[AttemptObservation]) -> Vec<AttemptRecord> {
        observations.iter().map(record).collect()
    }

    fn late_target(
        attempts: &[AttemptRecord],
        current: &AttemptObservation,
    ) -> RepeatedTimingTarget {
        select_repeated_timing_target(attempts, current).unwrap()
    }

    const SAME: PracticeConditions = PracticeConditions {
        bpm: 80.0,
        metronome: MetronomeSupport::Click,
        practice_tolerance_ms: 60.0,
        context_cap_ms: 100.0,
        canonical: super::super::observation::CanonicalWindows {
            perfect_ms: 20.0,
            good_ms: 60.0,
            match_ms: 100.0,
        },
        tempo_map_hash: 0,
        click_subdivision: 1,
        input_revision: Some(1),
        scoring_version: "v4",
    };

    #[test]
    fn two_passes_with_the_same_two_late_positions_name_the_earlier_one() {
        let first = pass(1, SAME, &[(2, 3.0), (3, 2.0)], &[]);
        let second = pass(2, SAME, &[(2, 3.0), (3, 2.0)], &[]);
        let attempts = state_with(&[first.clone(), second.clone()]);
        let target = late_target(&attempts, &second);
        assert_eq!(target.bar, 2);
        assert_eq!(target.offset_micro_beats, 2_000_000);
        assert_eq!(target.instrument, Instrument::Snare);
        assert_eq!(target.direction, NoteTimingOutcome::Late);
        assert_eq!(target.affected_passes, 2);
        assert_eq!(target.observed_count, 2);
        assert_eq!(target.opportunities, 2);
        assert_eq!(target.beat_label(), "3");
        assert_eq!(times_word(target.observed_count), "twice");
    }

    #[test]
    fn reversing_input_enumeration_does_not_change_the_result() {
        let first = pass(1, SAME, &[(2, 3.0), (3, 2.0)], &[]);
        let second = pass(2, SAME, &[(2, 3.0), (3, 2.0)], &[]);
        let forward = state_with(&[first.clone(), second.clone()]);
        let reversed = state_with(&[second.clone(), first.clone()]);
        assert_eq!(
            select_repeated_timing_target(&forward, &second),
            select_repeated_timing_target(&reversed, &second)
        );
    }

    #[test]
    fn one_pass_with_two_errors_in_it_is_not_twice() {
        // Both errors inside a single pass, and no other pass.
        let only = pass(1, SAME, &[(2, 3.0), (2, 3.0)], &[]);
        let attempts = state_with(std::slice::from_ref(&only));
        assert!(select_repeated_timing_target(&attempts, &only).is_none());
    }

    #[test]
    fn disjoint_late_positions_never_earn_twice() {
        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let second = pass(2, SAME, &[(3, 2.0)], &[]);
        let attempts = state_with(&[first.clone(), second.clone()]);
        assert!(select_repeated_timing_target(&attempts, &second).is_none());
    }

    #[test]
    fn opposite_signs_on_the_same_note_do_not_earn_a_direction() {
        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let second = pass(2, SAME, &[], &[(2, 3.0)]);
        let attempts = state_with(&[first.clone(), second.clone()]);
        assert!(select_repeated_timing_target(&attempts, &second).is_none());
    }

    #[test]
    fn early_recurrence_is_selected_the_same_way() {
        let first = pass(1, SAME, &[], &[(0, 1.0)]);
        let second = pass(2, SAME, &[], &[(0, 1.0)]);
        let attempts = state_with(&[first.clone(), second.clone()]);
        let target = late_target(&attempts, &second);
        assert_eq!(target.bar, 0);
        assert_eq!(target.direction, NoteTimingOutcome::Early);
        assert_eq!(target.beat_label(), "1");
        assert_eq!(target.affected_passes, 2);
    }

    #[test]
    fn a_changed_comparison_key_cannot_inherit_the_recurrence() {
        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        // Different tempo: incomparable.
        let faster = pass(
            2,
            conditions(90.0, MetronomeSupport::Click, 60.0),
            &[(2, 3.0)],
            &[],
        );
        let attempts = state_with(&[first, faster.clone()]);
        assert!(select_repeated_timing_target(&attempts, &faster).is_none());

        // Different click support: incomparable.
        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let subdivided = pass(
            2,
            conditions(80.0, MetronomeSupport::Subdivision, 60.0),
            &[(2, 3.0)],
            &[],
        );
        let attempts = state_with(&[first, subdivided.clone()]);
        assert!(select_repeated_timing_target(&attempts, &subdivided).is_none());

        // Different practice tolerance: incomparable.
        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let wider = pass(
            2,
            conditions(80.0, MetronomeSupport::Click, 80.0),
            &[(2, 3.0)],
            &[],
        );
        let attempts = state_with(&[first, wider.clone()]);
        assert!(select_repeated_timing_target(&attempts, &wider).is_none());
    }

    #[test]
    fn changed_material_track_or_selection_cannot_inherit_the_recurrence() {
        let first = pass(1, SAME, &[(2, 3.0)], &[]);

        let mut other_material = pass(2, SAME, &[(2, 3.0)], &[]);
        other_material.content_hash = "changed".into();
        let attempts = state_with(&[first.clone(), other_material.clone()]);
        assert!(select_repeated_timing_target(&attempts, &other_material).is_none());

        let mut other_track = pass(2, SAME, &[(2, 3.0)], &[]);
        other_track.selected_track = 1;
        let attempts = state_with(&[first.clone(), other_track.clone()]);
        assert!(select_repeated_timing_target(&attempts, &other_track).is_none());

        let mut other_bars = pass(2, SAME, &[(2, 3.0)], &[]);
        other_bars.performed_bars = vec![0, 1, 2];
        let attempts = state_with(&[first.clone(), other_bars.clone()]);
        assert!(select_repeated_timing_target(&attempts, &other_bars).is_none());
    }

    #[test]
    fn an_unsettled_or_empty_current_pass_selects_nothing() {
        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let mut aborted = pass(2, SAME, &[(2, 3.0)], &[]);
        aborted.outcome = AttemptOutcome::Aborted;
        let attempts = state_with(&[first.clone(), aborted.clone()]);
        assert!(select_repeated_timing_target(&attempts, &aborted).is_none());

        let mut empty = observation(2, SAME, Vec::new());
        empty.canonical = CanonicalAttemptResult::default();
        let attempts = state_with(&[first, empty.clone()]);
        assert!(select_repeated_timing_target(&attempts, &empty).is_none());
    }

    #[test]
    fn a_duplicate_callback_cannot_inflate_the_affected_pass_count() {
        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let second = pass(2, SAME, &[(2, 3.0)], &[]);
        let mut duplicate = second.clone();
        duplicate.attempt = 2; // Same attempt id: a re-delivered boundary.
        let attempts = state_with(&[first, second.clone(), duplicate]);
        let target = late_target(&attempts, &second);
        assert_eq!(target.affected_passes, 2);
        assert_eq!(target.observed_count, 2);
    }

    #[test]
    fn more_affected_passes_outrank_earlier_score_order() {
        // Bar 4 beat 4 is late in three passes; bar 1 beat 1 only in two.
        let passes = [
            pass(1, SAME, &[(3, 4.0)], &[]),
            pass(2, SAME, &[(3, 4.0), (0, 1.0)], &[]),
            pass(3, SAME, &[(3, 4.0), (0, 1.0)], &[]),
        ];
        let attempts = state_with(&passes);
        let target = late_target(&attempts, &passes[2]);
        assert_eq!((target.bar, target.offset_micro_beats), (3, 3_000_000));
    }

    #[test]
    fn a_higher_affected_note_rate_outranks_earlier_score_order() {
        // Both positions are late in exactly two passes, but bar 1 beat 2 is
        // late every time it was matched while bar 4 beat 1 was matched four
        // times and late only twice.
        let mut first = pass(1, SAME, &[(0, 2.0)], &[]);
        first.note_timing.push(NoteTimingRecord {
            bar: 3,
            offset_micro_beats: 0,
            instrument: Instrument::Snare,
            outcome: NoteTimingOutcome::OnTime,
            count: 2,
            authored_order: 12,
        });
        let mut second = pass(2, SAME, &[(0, 2.0)], &[]);
        second.note_timing.push(NoteTimingRecord {
            bar: 3,
            offset_micro_beats: 0,
            instrument: Instrument::Snare,
            outcome: NoteTimingOutcome::OnTime,
            count: 2,
            authored_order: 12,
        });
        let attempts = state_with(&[first.clone(), second.clone()]);
        let target = late_target(&attempts, &second);
        assert_eq!((target.bar, target.offset_micro_beats), (0, 1_000_000));
        assert!((target.affected_rate() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_noncontiguous_selection_keeps_source_numbering() {
        // Performed bars are 1 and 3: source bar 3 keeps its number.
        let mut first = pass(1, SAME, &[], &[]);
        first.performed_bars = vec![1, 3];
        first.note_timing = vec![
            timing(3, 3.0, NoteTimingOutcome::Late),
            timing(1, 1.0, NoteTimingOutcome::OnTime),
        ];
        let mut second = pass(2, SAME, &[], &[]);
        second.performed_bars = vec![1, 3];
        second.note_timing = vec![
            timing(3, 3.0, NoteTimingOutcome::Late),
            timing(1, 1.0, NoteTimingOutcome::OnTime),
        ];
        let attempts = state_with(&[first.clone(), second.clone()]);
        let target = late_target(&attempts, &second);
        assert_eq!(target.bar, 3);
        assert_eq!(target.beat_label(), "3");
    }

    #[test]
    fn familiarisation_passes_still_count_as_completed_passes() {
        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let second = pass(2, SAME, &[(2, 3.0)], &[]);
        let mut attempts = state_with(&[first, second.clone()]);
        attempts[0].familiarisation = true;
        attempts[0].progression_eligible = false;
        let target = late_target(&attempts, &second);
        assert_eq!(target.affected_passes, 2);
    }

    #[test]
    fn two_errors_in_one_pass_at_one_position_are_not_twice() {
        // Two matched Late hits at bar 2 beat 3 inside a single pass
        // aggregate to one record with count 2 but only one affected pass.
        let mut only = pass(1, SAME, &[], &[]);
        only.note_timing = vec![NoteTimingRecord {
            bar: 2,
            offset_micro_beats: 2_000_000,
            instrument: Instrument::Snare,
            outcome: NoteTimingOutcome::Late,
            count: 2,
            authored_order: 11,
        }];
        let attempts = state_with(std::slice::from_ref(&only));
        assert!(select_repeated_timing_target(&attempts, &only).is_none());
    }

    #[test]
    fn off_beat_positions_keep_an_honest_beat_label() {
        let mut record = timing(0, 1.0, NoteTimingOutcome::Late);
        record.offset_micro_beats = 500_000; // "and of 1"
        assert_eq!(record.beat_label(), "1.5");
        record.offset_micro_beats = 2_333_333; // a off-beat triplet position
        assert_eq!(record.beat_label(), "3.333333");
    }

    #[test]
    fn placement_word_never_claims_an_inaudible_click() {
        assert_eq!(placement_word(MetronomeSupport::Off), "pulse");
        assert_eq!(placement_word(MetronomeSupport::Click), "click");
        assert_eq!(placement_word(MetronomeSupport::Subdivision), "click");
    }

    #[test]
    fn count_word_scales_past_twice() {
        assert_eq!(times_word(2), "twice");
        assert_eq!(times_word(3), "three times");
        assert_eq!(times_word(5), "five times");
        assert_eq!(times_word(12), "12 times");
    }

    // The former `projected_tolerance_cannot_manufacture_recurrence` test
    // duplicated `a_changed_comparison_key_cannot_inherit_the_recurrence` and
    // is superseded by `projected_tolerance_cannot_manufacture_improvement`,
    // which invokes the canonical scorer directly.

    #[test]
    fn new_comparison_fields_independently_invalidate_recurrence() {
        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let mut other = pass(2, SAME, &[(2, 3.0)], &[]);
        other.conditions.tempo_map_hash = 1;
        let attempts = state_with(&[first.clone(), other.clone()]);
        assert!(select_repeated_timing_target(&attempts, &other).is_none());

        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let mut other = pass(2, SAME, &[(2, 3.0)], &[]);
        other.conditions.click_subdivision = 2;
        let attempts = state_with(&[first.clone(), other.clone()]);
        assert!(select_repeated_timing_target(&attempts, &other).is_none());

        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let mut other = pass(2, SAME, &[(2, 3.0)], &[]);
        other.conditions.input_revision = Some(2);
        let attempts = state_with(&[first.clone(), other.clone()]);
        assert!(select_repeated_timing_target(&attempts, &other).is_none());

        let first = pass(1, SAME, &[(2, 3.0)], &[]);
        let mut other = pass(2, SAME, &[(2, 3.0)], &[]);
        other.conditions.scoring_version = "v9";
        let attempts = state_with(&[first, other.clone()]);
        assert!(select_repeated_timing_target(&attempts, &other).is_none());
    }

    #[test]
    fn mixed_input_setup_attempts_are_never_comparable() {
        let clean = pass(1, SAME, &[(2, 3.0)], &[]);
        let mut mixed = pass(2, SAME, &[(2, 3.0)], &[]);
        mixed.conditions.input_revision = None;
        assert!(!mixed.conditions.comparable_with(clean.conditions));

        let attempts = state_with(&[clean, mixed.clone()]);
        assert!(select_repeated_timing_target(&attempts, &mixed).is_none());
    }

    #[test]
    fn confirmed_miss_recurrence_is_selectable() {
        // A NoteTimingRecord with Missed outcome is tracked as evidence and
        // can be selected as a repeated target across comparable passes.
        let mut first = pass(1, SAME, &[], &[]);
        first.note_timing = vec![NoteTimingRecord {
            bar: 2,
            offset_micro_beats: 0,
            instrument: Instrument::Kick,
            outcome: NoteTimingOutcome::Missed,
            count: 1,
            authored_order: 8,
        }];
        let mut second = pass(2, SAME, &[], &[]);
        second.note_timing = vec![NoteTimingRecord {
            bar: 2,
            offset_micro_beats: 0,
            instrument: Instrument::Kick,
            outcome: NoteTimingOutcome::Missed,
            count: 1,
            authored_order: 8,
        }];
        let attempts = state_with(&[first.clone(), second.clone()]);
        let target = select_repeated_timing_target(&attempts, &second).unwrap();
        assert_eq!(target.bar, 2);
        assert_eq!(target.instrument, Instrument::Kick);
        assert_eq!(target.direction, NoteTimingOutcome::Missed);
        assert_eq!(target.affected_passes, 2);
    }

    #[test]
    fn miss_recurrence_requires_distinct_passes_not_one() {
        // Two missed occurrences inside a single pass are not recurrence.
        let mut only = pass(1, SAME, &[], &[]);
        only.note_timing = vec![NoteTimingRecord {
            bar: 2,
            offset_micro_beats: 0,
            instrument: Instrument::Kick,
            outcome: NoteTimingOutcome::Missed,
            count: 2,
            authored_order: 8,
        }];
        let attempts = state_with(std::slice::from_ref(&only));
        assert!(select_repeated_timing_target(&attempts, &only).is_none());
    }

    fn add_kick_miss_evidence(pass: &mut AttemptObservation, missed: u32, on_time: u32) {
        let position = (3, 0, Instrument::Kick);
        if missed > 0 {
            pass.note_timing.push(NoteTimingRecord {
                bar: position.0,
                offset_micro_beats: position.1,
                instrument: position.2,
                outcome: NoteTimingOutcome::Missed,
                count: missed,
                authored_order: 12,
            });
        }
        if on_time > 0 {
            pass.note_timing.push(NoteTimingRecord {
                bar: position.0,
                offset_micro_beats: position.1,
                instrument: position.2,
                outcome: NoteTimingOutcome::OnTime,
                count: on_time,
                authored_order: 12,
            });
        }
    }

    #[test]
    fn recurring_required_miss_beats_timing_error_even_at_lower_exact_rate() {
        let mut first = pass(1, SAME, &[(2, 3.0)], &[]);
        let mut second = pass(2, SAME, &[(2, 3.0)], &[]);
        // One miss among four eligible kick notes on each pass: 2/8. The
        // repeated snare timing fault is 2/2, so miss priority is not a rate
        // accident.
        add_kick_miss_evidence(&mut first, 1, 3);
        add_kick_miss_evidence(&mut second, 1, 3);
        let attempts = state_with(&[first.clone(), second.clone()]);
        let target = select_repeated_timing_target(&attempts, &second).unwrap();
        assert_eq!(target.instrument, Instrument::Kick);
        assert_eq!(target.direction, NoteTimingOutcome::Missed);
        assert_eq!((target.observed_count, target.opportunities), (2, 8));
    }

    #[test]
    fn one_kick_miss_does_not_displace_repeated_snare_timing() {
        let mut first = pass(1, SAME, &[(2, 3.0)], &[]);
        let mut second = pass(2, SAME, &[(2, 3.0)], &[]);
        add_kick_miss_evidence(&mut first, 1, 3);
        add_kick_miss_evidence(&mut second, 0, 4);
        let attempts = state_with(&[first, second.clone()]);
        let target = select_repeated_timing_target(&attempts, &second).unwrap();
        assert_eq!(target.instrument, Instrument::Snare);
        assert_eq!(target.direction, NoteTimingOutcome::Late);
    }

    #[test]
    fn miss_candidates_compare_exact_rate_after_equal_pass_counts() {
        let mut passes = Vec::new();
        for attempt in 1..=2 {
            let mut current = pass(attempt, SAME, &[], &[]);
            current.note_timing.extend([
                NoteTimingRecord {
                    bar: 0,
                    offset_micro_beats: 0,
                    instrument: Instrument::Kick,
                    outcome: NoteTimingOutcome::Missed,
                    count: 1,
                    authored_order: 0,
                },
                NoteTimingRecord {
                    bar: 0,
                    offset_micro_beats: 0,
                    instrument: Instrument::Kick,
                    outcome: NoteTimingOutcome::OnTime,
                    count: 3,
                    authored_order: 0,
                },
                NoteTimingRecord {
                    bar: 1,
                    offset_micro_beats: 0,
                    instrument: Instrument::Snare,
                    outcome: NoteTimingOutcome::Missed,
                    count: 1,
                    authored_order: 4,
                },
                NoteTimingRecord {
                    bar: 1,
                    offset_micro_beats: 0,
                    instrument: Instrument::Snare,
                    outcome: NoteTimingOutcome::OnTime,
                    count: 1,
                    authored_order: 4,
                },
            ]);
            passes.push(current);
        }
        let attempts = state_with(&passes);
        let target = select_repeated_timing_target(&attempts, &passes[1]).unwrap();
        assert_eq!(target.instrument, Instrument::Snare);
        assert_eq!((target.observed_count, target.opportunities), (2, 6));
    }

    #[test]
    fn simultaneous_misses_use_authored_order_not_instrument_sort_order() {
        let mut passes = Vec::new();
        for attempt in 1..=2 {
            let mut current = pass(attempt, SAME, &[], &[]);
            current.note_timing = vec![
                NoteTimingRecord {
                    bar: 3,
                    offset_micro_beats: 0,
                    instrument: Instrument::Kick,
                    outcome: NoteTimingOutcome::Missed,
                    count: 1,
                    authored_order: 13,
                },
                NoteTimingRecord {
                    bar: 3,
                    offset_micro_beats: 0,
                    instrument: Instrument::Snare,
                    outcome: NoteTimingOutcome::Missed,
                    count: 1,
                    authored_order: 12,
                },
            ];
            passes.push(current);
        }
        let attempts = state_with(&passes);
        let target = select_repeated_timing_target(&attempts, &passes[1]).unwrap();
        assert_eq!(target.instrument, Instrument::Snare);
        assert_eq!(target.authored_order, 12);

        let reversed_passes = passes
            .iter()
            .rev()
            .cloned()
            .map(|mut pass| {
                pass.note_timing.reverse();
                pass
            })
            .collect::<Vec<_>>();
        let reversed_attempts = state_with(&reversed_passes);
        assert_eq!(
            select_repeated_timing_target(&reversed_attempts, &passes[1]),
            Some(target)
        );
    }

    #[test]
    fn miss_candidates_rank_by_pass_count_before_exact_rate_and_ignore_enumeration() {
        let mut passes = Vec::new();
        for attempt in 1..=3 {
            let mut current = pass(attempt, SAME, &[], &[]);
            // Earlier kick candidate affects all three passes, at 3/12.
            add_kick_miss_evidence(&mut current, 1, 3);
            if attempt <= 2 {
                // Later snare candidate has a perfect rate but only two
                // affected passes.
                current.note_timing.extend([NoteTimingRecord {
                    bar: 3,
                    offset_micro_beats: 1_000_000,
                    instrument: Instrument::Snare,
                    outcome: NoteTimingOutcome::Missed,
                    count: 1,
                    authored_order: 13,
                }]);
            } else {
                current.note_timing.push(NoteTimingRecord {
                    bar: 3,
                    offset_micro_beats: 1_000_000,
                    instrument: Instrument::Snare,
                    outcome: NoteTimingOutcome::OnTime,
                    count: 1,
                    authored_order: 13,
                });
            }
            passes.push(current);
        }
        let attempts = state_with(&passes);
        let forward = select_repeated_timing_target(&attempts, &passes[2]).unwrap();
        let reversed_attempts = state_with(&passes.iter().rev().cloned().collect::<Vec<_>>());
        let reversed = select_repeated_timing_target(&reversed_attempts, &passes[2]).unwrap();
        assert_eq!(forward.instrument, Instrument::Kick);
        assert_eq!(forward.affected_passes, 3);
        assert_eq!(reversed, forward);
    }

    #[test]
    fn unmatched_extras_do_not_supply_expected_location() {
        // Extras carry no expected beat and never become a recurrence candidate.
        let first = pass(1, SAME, &[], &[]);
        let second = pass(2, SAME, &[], &[]);
        let attempts = state_with(&[first.clone(), second.clone()]);
        // No note_timing records => no candidate.
        assert!(select_repeated_timing_target(&attempts, &second).is_none());
    }

    #[test]
    fn canonical_judgement_stays_fixed_when_practice_projection_changes() {
        use crate::precision::project_judgement;
        use crate::scoring::{ScoringConfig, score_session_with_config};
        use crate::{Articulation, ExpectedHit, InputSource, Instrument};

        let expected: Vec<ExpectedHit> = (0..2)
            .map(|i| ExpectedHit {
                id: format!("e{i}"),
                tick: (i as u64) * 480,
                beat: i as f64,
                notation_beat: i as f64,
                raw_duration_ticks: Some(120),
                notation_duration_beats: 1.0,
                instrument: Instrument::Snare,
                articulation: Articulation::Unspecified,
                velocity: 100,
                accent: false,
                grace: false,
                hand: crate::Hand::Unknown,
                channel: 9,
                note: 38,
            })
            .collect();
        let observed = vec![
            crate::scoring::ObservedHit {
                timestamp_ms: 0.0,
                instrument: Instrument::Snare,
                articulation: Articulation::Unspecified,
                velocity: 100,
                source: InputSource::Midi,
                raw_note: Some(38),
                raw_channel: Some(9),
            },
            crate::scoring::ObservedHit {
                // 90 ms late: canonically Late under the default 60ms good window.
                timestamp_ms: 1000.0 + 90.0,
                instrument: Instrument::Snare,
                articulation: Articulation::Unspecified,
                velocity: 100,
                source: InputSource::Midi,
                raw_note: Some(38),
                raw_channel: Some(9),
            },
        ];

        // Score this controlled input once through the canonical scorer.
        let canonical = score_session_with_config(
            &expected,
            &observed,
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
        );
        let canonical_judgement = canonical.results[1].judgement;
        assert_eq!(canonical_judgement, crate::scoring::Judgement::Late);

        // The real practice-only precision projection can vary independently:
        // at 40 ms this 90 ms hit remains Late, while at 95 ms it is displayed
        // as Good. Neither projection mutates the scorer's canonical result.
        let narrow = project_judgement(canonical_judgement, 90.0, 40.0, 100.0);
        let wide = project_judgement(canonical_judgement, 90.0, 95.0, 100.0);
        assert_eq!(narrow, crate::scoring::Judgement::Late);
        assert_eq!(wide, crate::scoring::Judgement::Good);
        assert_eq!(
            canonical.results[1].judgement,
            crate::scoring::Judgement::Late
        );
        assert_eq!(canonical.missed, 0);
    }
}
