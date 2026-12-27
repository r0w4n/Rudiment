//! Evidence for the one full-selection check after focused Coach practice.

use super::observation::{
    AttemptObservation, BarPattern, MetronomeSupport, NoteTimingOutcome, NoteTimingRecord,
    PatternSignature,
};
use super::recurrence::RepeatedTimingTarget;
use super::state::AttemptRecord;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct CoachRetestBaseline {
    pub(super) attempt: u64,
    pub(super) target: RepeatedTimingTarget,
    pub(super) original_metronome: MetronomeSupport,
    pub(super) original_subdivision: u8,
    pub(super) eighth_click_assisted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CoachRetest {
    Held,
    TargetUnresolved,
    OtherErrors,
    Inconclusive,
}

/// Whether a repeated late offbeat is supported by an explicitly classifiable
/// straight-eighth bar, with steady on-beat notes in the settled attempt.
///
/// Requiring a complete eighth-note grid deliberately rejects triplets,
/// rests, opaque/import classifications and ambiguous sparse material.
pub(super) fn straight_eighth_offbeat(
    observation: &AttemptObservation,
    target: RepeatedTimingTarget,
) -> bool {
    const MICRO_BEAT: i64 = 1_000_000;
    const EIGHTH: i64 = MICRO_BEAT / 2;
    if target.direction != NoteTimingOutcome::Late
        || target.offset_micro_beats.rem_euclid(MICRO_BEAT) != EIGHTH
    {
        return false;
    }

    let Some(BarPattern {
        signature: PatternSignature::Musical(pattern),
        ..
    }) = observation
        .patterns
        .iter()
        .find(|pattern| pattern.bar == target.bar)
    else {
        return false;
    };
    if pattern.meter_denominator != 4
        || pattern.bar_micro_beats <= 0
        || pattern.bar_micro_beats % EIGHTH != 0
        || pattern
            .notes
            .iter()
            .any(|note| note.offset_micro_beats.rem_euclid(EIGHTH) != 0)
    {
        return false;
    }

    let eighth_slots = (pattern.bar_micro_beats / EIGHTH) as usize;
    if eighth_slots == 0
        || (0..eighth_slots).any(|slot| {
            !pattern
                .notes
                .iter()
                .any(|note| note.offset_micro_beats == slot as i64 * EIGHTH)
        })
    {
        return false;
    }

    let target_is_late = observation.note_timing.iter().any(|note| {
        note.bar == target.bar
            && note.offset_micro_beats == target.offset_micro_beats
            && note.instrument == target.instrument
            && note.authored_order == target.authored_order
            && note.outcome == NoteTimingOutcome::Late
    });
    let downbeats = observation
        .note_timing
        .iter()
        .filter(|note| {
            note.bar == target.bar && note.offset_micro_beats.rem_euclid(MICRO_BEAT) == 0
        })
        .collect::<Vec<_>>();
    target_is_late
        && !downbeats.is_empty()
        && downbeats
            .iter()
            .all(|note| note.outcome == NoteTimingOutcome::OnTime)
}

fn note_position(note: &NoteTimingRecord) -> (usize, i64, crate::Instrument, usize) {
    (
        note.bar,
        note.offset_micro_beats,
        note.instrument,
        note.authored_order,
    )
}

impl CoachRetestBaseline {
    pub(super) fn compare(
        self,
        original: &AttemptRecord,
        check: &AttemptObservation,
    ) -> CoachRetest {
        if !check.outcome.is_settled()
            || !original.outcome.is_settled()
            || !original.matches_comparison(check)
            || check.canonical.expected != original.canonical.expected
            || check.canonical.matched() == 0
        {
            return CoachRetest::Inconclusive;
        }

        let target = self.target;
        let position = (
            target.bar,
            target.offset_micro_beats,
            target.instrument,
            target.authored_order,
        );
        let mut result = check
            .note_timing
            .iter()
            .filter(|note| note_position(note) == position)
            .peekable();
        if result.peek().is_none() {
            return CoachRetest::Inconclusive;
        }
        if result.any(|note| note.outcome != NoteTimingOutcome::OnTime) {
            return CoachRetest::TargetUnresolved;
        }

        let misses = check
            .note_timing
            .iter()
            .filter(|note| note.outcome.is_miss());
        let new_miss = check.canonical.missed > original.canonical.missed
            || misses.into_iter().any(|note| {
                !original.note_timing.iter().any(|prior| {
                    prior.outcome.is_miss()
                        && note_position(prior) == note_position(note)
                        && prior.count >= note.count
                })
            });
        let invalid =
            |counts: super::CanonicalAttemptResult| counts.extra + counts.wrong_instrument;
        if new_miss || invalid(check.canonical) > invalid(original.canonical) {
            return CoachRetest::OtherErrors;
        }
        CoachRetest::Held
    }
}
