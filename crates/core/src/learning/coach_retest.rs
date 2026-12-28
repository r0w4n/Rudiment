//! Evidence for the one full-selection check after focused Coach practice.

use super::observation::{
    AttemptObservation, BarPattern, BarRange, MetronomeSupport, NoteTimingOutcome,
    NoteTimingRecord, PatternSignature,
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
    pub(super) assisted_target_on_time: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoachRetest {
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
    previous: &[NoteTimingRecord],
    target: RepeatedTimingTarget,
    range: BarRange,
) -> bool {
    const MICRO_BEAT: i64 = 1_000_000;
    const EIGHTH: i64 = MICRO_BEAT / 2;
    if target.direction != NoteTimingOutcome::Late
        || target.offset_micro_beats.rem_euclid(MICRO_BEAT) != EIGHTH
    {
        return false;
    }
    let target_beat = (target.offset_micro_beats / MICRO_BEAT) as usize;
    if observation
        .click_audibility
        .as_ref()
        .is_some_and(|audibility| !audibility.half_beat_audible(target_beat))
    {
        return false;
    }

    let complete_grid = |bar| {
        let Some(BarPattern {
            signature: PatternSignature::Musical(pattern),
            ..
        }) = observation
            .patterns
            .iter()
            .find(|pattern| pattern.bar == bar)
        else {
            return false;
        };
        pattern.meter_denominator == 4
            && pattern.bar_micro_beats > 0
            && pattern.bar_micro_beats % MICRO_BEAT == 0
            && pattern
                .notes
                .chunk_by(|a, b| a.offset_micro_beats == b.offset_micro_beats)
                .map(|notes| notes[0].offset_micro_beats)
                .eq((0..pattern.bar_micro_beats).step_by(EIGHTH as usize))
    };
    if !range.bars().all(complete_grid) {
        return false;
    }

    [previous, observation.note_timing.as_slice()]
        .into_iter()
        .all(|notes| {
            let mut downbeats = notes
                .iter()
                .filter(|note| {
                    note.bar == target.bar && note.offset_micro_beats.rem_euclid(MICRO_BEAT) == 0
                })
                .peekable();
            downbeats.peek().is_some()
                && downbeats.all(|note| note.outcome == NoteTimingOutcome::OnTime)
                && notes.iter().any(|note| {
                    target_position(target) == note_position(note)
                        && note.outcome == NoteTimingOutcome::Late
                })
        })
}

fn target_position(target: RepeatedTimingTarget) -> (usize, i64, crate::Instrument, usize) {
    (
        target.bar,
        target.offset_micro_beats,
        target.instrument,
        target.authored_order,
    )
}

/// Settled evidence for the check after focused practice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoachRetestResult {
    pub target: RepeatedTimingTarget,
    pub baseline: Option<super::CanonicalAttemptResult>,
    pub verdict: CoachRetest,
    /// Whether the focused passes added a straight-eighth click that was not
    /// already part of the player's original click setup.
    pub eighth_click_assisted: bool,
    /// The player's own click setup that the focused passes were offered from
    /// and that the unassisted full-selection check restored.
    pub original_metronome: MetronomeSupport,
    pub original_subdivision: u8,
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
    pub(super) fn target_on_time(self, check: &AttemptObservation) -> Option<bool> {
        let position = target_position(self.target);
        let mut results = check
            .note_timing
            .iter()
            .filter(|note| note_position(note) == position)
            .peekable();
        results.peek()?;
        Some(results.all(|note| note.outcome == NoteTimingOutcome::OnTime))
    }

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

        match self.target_on_time(check) {
            None => return CoachRetest::Inconclusive,
            Some(false) => return CoachRetest::TargetUnresolved,
            Some(true) => {}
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::observation::{MusicalPattern, PatternNote};
    use crate::{Articulation, Hand, Instrument};

    fn target() -> RepeatedTimingTarget {
        RepeatedTimingTarget {
            bar: 2,
            offset_micro_beats: 500_000,
            instrument: Instrument::Snare,
            direction: NoteTimingOutcome::Late,
            authored_order: 1,
            affected_passes: 2,
            observed_count: 2,
            opportunities: 2,
            comparable_passes: 2,
        }
    }

    fn straight_eighth_observation() -> AttemptObservation {
        let mut observation = AttemptObservation::new(
            2,
            "fixture",
            vec![0, 1, 2, 3],
            super::super::observation::PracticeConditions::new(
                80.0,
                MetronomeSupport::Click,
                60.0,
                100.0,
            ),
        );
        observation.patterns = vec![BarPattern {
            bar: 2,
            signature: PatternSignature::Musical(MusicalPattern {
                meter_numerator: 4,
                meter_denominator: 4,
                bar_micro_beats: 4_000_000,
                notes: (0..8)
                    .map(|slot| PatternNote {
                        offset_micro_beats: slot * 500_000,
                        instrument: Instrument::Snare,
                        articulation: Articulation::Unspecified,
                        accent: false,
                        velocity: 96,
                        hand: Hand::Unknown,
                    })
                    .collect(),
            }),
        }];
        observation.note_timing = vec![
            NoteTimingRecord {
                bar: 2,
                offset_micro_beats: 0,
                instrument: Instrument::Snare,
                outcome: NoteTimingOutcome::OnTime,
                count: 1,
                authored_order: 0,
            },
            NoteTimingRecord {
                bar: 2,
                offset_micro_beats: 500_000,
                instrument: Instrument::Snare,
                outcome: NoteTimingOutcome::Late,
                count: 1,
                authored_order: 1,
            },
            NoteTimingRecord {
                bar: 2,
                offset_micro_beats: 1_000_000,
                instrument: Instrument::Snare,
                outcome: NoteTimingOutcome::OnTime,
                count: 1,
                authored_order: 2,
            },
            NoteTimingRecord {
                bar: 2,
                offset_micro_beats: 2_000_000,
                instrument: Instrument::Snare,
                outcome: NoteTimingOutcome::OnTime,
                count: 1,
                authored_order: 4,
            },
        ];
        observation
    }

    #[test]
    fn targeted_eighth_click_requires_late_offbeat_steady_beats_and_a_complete_grid() {
        let mut observation = straight_eighth_observation();
        let prior = observation.note_timing.clone();
        let eligible = |observation: &AttemptObservation| {
            straight_eighth_offbeat(observation, &prior, target(), BarRange::new(2, 2))
        };
        assert!(eligible(&observation));

        observation.note_timing[0].outcome = NoteTimingOutcome::Late;
        assert!(!eligible(&observation));
        observation.note_timing[0].outcome = NoteTimingOutcome::OnTime;

        {
            let PatternSignature::Musical(pattern) = &mut observation.patterns[0].signature else {
                unreachable!();
            };
            pattern
                .notes
                .retain(|note| note.offset_micro_beats != 2_500_000);
        }
        assert!(!eligible(&observation));
        {
            let PatternSignature::Musical(pattern) = &mut observation.patterns[0].signature else {
                unreachable!();
            };
            pattern.notes.push(PatternNote {
                offset_micro_beats: 333_333,
                instrument: Instrument::Snare,
                articulation: Articulation::Unspecified,
                accent: false,
                velocity: 96,
                hand: Hand::Unknown,
            });
        }
        assert!(!eligible(&observation));
    }

    #[test]
    fn targeted_eighth_click_rejects_opaque_imports_and_non_late_targets() {
        let mut observation = straight_eighth_observation();
        observation.patterns[0].signature = PatternSignature::Opaque(1);
        assert!(!straight_eighth_offbeat(
            &observation,
            &observation.note_timing,
            target(),
            BarRange::new(2, 2),
        ));

        let mut non_late = target();
        non_late.direction = NoteTimingOutcome::Early;
        assert!(!straight_eighth_offbeat(
            &straight_eighth_observation(),
            &observation.note_timing,
            non_late,
            BarRange::new(2, 2),
        ));
    }

    #[test]
    fn targeted_eighth_click_requires_an_audible_half_beat() {
        use crate::learning::ClickAudibility;
        use crate::practice::{BeatPattern, BeatState, ClickMix, GapCycle};

        let observation = straight_eighth_observation();
        let prior = observation.note_timing.clone();
        let eligible = |audibility: ClickAudibility| {
            let mut observation = observation.clone();
            observation.click_audibility = Some(audibility);
            straight_eighth_offbeat(&observation, &prior, target(), BarRange::new(2, 2))
        };
        assert!(eligible(ClickAudibility::default()));

        assert!(!eligible(ClickAudibility::new(
            ClickMix::default(),
            BeatPattern::default(),
            GapCycle::default(),
            0.0,
        )));

        let mut muted_mix = ClickMix::default();
        muted_mix.subdivisions[0] = 0.0;
        assert!(!eligible(ClickAudibility::new(
            muted_mix,
            BeatPattern::default(),
            GapCycle::default(),
            1.0,
        )));

        let mut muted_beat = BeatPattern::default();
        muted_beat.set(0, BeatState::Muted);
        assert!(!eligible(ClickAudibility::new(
            ClickMix::default(),
            muted_beat,
            GapCycle::default(),
            1.0,
        )));

        let quiet_gap = GapCycle::new(2, 1).expect("valid gap cycle");
        assert!(!eligible(ClickAudibility::new(
            ClickMix::default(),
            BeatPattern::default(),
            quiet_gap,
            1.0,
        )));
    }
}
