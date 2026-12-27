//! Evidence for the one full-selection check after focused Coach practice.

use super::observation::{AttemptObservation, NoteTimingOutcome, NoteTimingRecord};
use super::recurrence::RepeatedTimingTarget;
use super::state::AttemptRecord;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct CoachRetestBaseline {
    pub(super) attempt: u64,
    pub(super) target: RepeatedTimingTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoachRetest {
    Held,
    TargetUnresolved,
    OtherErrors,
    Inconclusive,
}

/// Settled evidence for the check after focused practice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoachRetestResult {
    pub target: RepeatedTimingTarget,
    pub baseline: Option<super::CanonicalAttemptResult>,
    pub verdict: CoachRetest,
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
