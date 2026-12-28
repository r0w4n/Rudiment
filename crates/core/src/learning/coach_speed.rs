//! Explicit tempo offers for the next bounded Coach block.

use super::mechanisms::is_difficult;
use super::{AttemptObservation, LearningState, MetronomeSupport};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoachSpeedControls {
    pub min_bpm: f64,
    pub max_bpm: f64,
    pub increase_bpm: f64,
    pub slowdown_bpm: f64,
    pub failures_before_slowing: u32,
}

impl Default for CoachSpeedControls {
    fn default() -> Self {
        Self {
            min_bpm: 30.0,
            max_bpm: 250.0,
            increase_bpm: 10.0,
            slowdown_bpm: 5.0,
            failures_before_slowing: 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoachSpeedOffer {
    pub bpm: f64,
    /// A slower block offered early because the current lesson has ended.
    pub before_failure_threshold: bool,
    pub kind: CoachSpeedOfferKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CoachSpeedOfferKind {
    BuildSpeed { prior_bpm: f64 },
    SlowDown,
    Revisit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoachSpeedCheck {
    pub target_bpm: f64,
    pub prior_bpm: f64,
}

pub const SPEED_CHECK_CLEAN_PASSES: usize = 2;
pub const SPEED_CHECK_MAX_ATTEMPTS: usize = 3;

impl CoachSpeedControls {
    pub fn correction(self, bpm: f64) -> Option<String> {
        if self.min_bpm > self.max_bpm {
            return Some(
                "Set the Coach minimum at or below the maximum before a speed drill.".into(),
            );
        }
        if !(self.min_bpm..=self.max_bpm).contains(&bpm) {
            return Some(format!(
                "Choose {} BPM (within {}–{} BPM) before a speed drill.",
                bpm.clamp(self.min_bpm, self.max_bpm),
                self.min_bpm,
                self.max_bpm
            ));
        }
        None
    }

    pub(super) fn faster(self, bpm: f64) -> Option<CoachSpeedOffer> {
        let next = crate::practice::Tempo::clamped((bpm + self.increase_bpm).min(self.max_bpm));
        ((self.min_bpm..=self.max_bpm).contains(&bpm) && next.bpm() > bpm).then_some(
            CoachSpeedOffer {
                bpm: next.bpm(),
                before_failure_threshold: false,
                kind: CoachSpeedOfferKind::BuildSpeed { prior_bpm: bpm },
            },
        )
    }

    pub(super) fn slower(
        self,
        state: &LearningState,
        observation: &AttemptObservation,
        difficulty_pct: f64,
        lesson_ended: bool,
    ) -> Option<CoachSpeedOffer> {
        let conditions = observation.conditions;
        // Click support comes first. The bounded chosen-tempo check does not
        // silently change a player's setup to make a speed offer possible.
        if conditions.metronome == MetronomeSupport::Off
            || !(self.min_bpm..=self.max_bpm).contains(&conditions.bpm)
        {
            return None;
        }
        let next =
            crate::practice::Tempo::clamped((conditions.bpm - self.slowdown_bpm).max(self.min_bpm))
                .bpm();
        if next >= conditions.bpm {
            return None;
        }
        let mut seen = std::collections::BTreeSet::new();
        let failures = state
            .attempts()
            .iter()
            .rev()
            .filter(|record| seen.insert(record.attempt))
            .take_while(|record| {
                record.matches_comparison(observation)
                    && record.outcome.is_settled()
                    && record.canonical.matched() > 0
                    && is_difficult(
                        record.canonical.accuracy_pct(),
                        record.total_bar_failures().max(record.canonical.missed),
                        difficulty_pct,
                    )
            })
            .count() as u32;
        let ready = failures >= self.failures_before_slowing;
        (failures > 0 && (ready || lesson_ended)).then_some(CoachSpeedOffer {
            bpm: next,
            before_failure_threshold: !ready,
            kind: CoachSpeedOfferKind::SlowDown,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::{CanonicalAttemptResult, PracticeConditions};

    fn pass(attempt: u64, bpm: f64, on_time: usize) -> AttemptObservation {
        let mut observation = AttemptObservation::new(
            attempt,
            "exercise",
            vec![0],
            PracticeConditions::new(bpm, MetronomeSupport::Click, 60.0, 100.0),
        );
        observation.canonical = CanonicalAttemptResult {
            perfect: on_time,
            late: 10 - on_time,
            expected: 10,
            ..Default::default()
        };
        observation
    }

    #[test]
    fn independent_steps_hold_fixed_floor_and_ceiling() {
        let controls = CoachSpeedControls {
            min_bpm: 60.0,
            max_bpm: 100.0,
            failures_before_slowing: 1,
            ..Default::default()
        };
        assert_eq!(controls.faster(70.0).unwrap().bpm, 80.0);
        assert_eq!(controls.faster(96.0).unwrap().bpm, 100.0);
        assert!(controls.faster(100.0).is_none());
        assert!(controls.faster(101.0).is_none());
        assert!(controls.correction(59.0).unwrap().contains("Choose 60 BPM"));
        for (start, floor, want) in [(70.0, 60.0, 65.0), (62.0, 60.0, 60.0), (60.0, 30.0, 55.0)] {
            let controls = CoachSpeedControls {
                min_bpm: floor,
                ..controls
            };
            let difficult = pass(1, start, 7);
            let mut state = LearningState::new(8);
            state.record(&difficult, 0);
            assert_eq!(
                controls
                    .slower(&state, &difficult, 80.0, false)
                    .unwrap()
                    .bpm,
                want
            );
        }
    }

    #[test]
    fn counts_consecutive_eligible_failures_without_extending_the_lesson() {
        let mut controls = CoachSpeedControls::default();
        let mut state = LearningState::new(8);
        let first = pass(1, 60.0, 7);
        state.record(&first, 0);
        state.record(&first, 0);
        assert!(controls.slower(&state, &first, 80.0, false).is_none());
        assert!(
            controls
                .slower(&state, &first, 80.0, true)
                .unwrap()
                .before_failure_threshold
        );
        controls.failures_before_slowing = 1;
        assert!(controls.slower(&state, &first, 80.0, false).is_some());
        controls.failures_before_slowing = 3;
        let second = pass(2, 60.0, 7);
        state.record(&second, 0);
        assert!(controls.slower(&state, &second, 80.0, false).is_none());
        let mut third = pass(3, 60.0, 9);
        third.canonical.late = 0;
        third.canonical.missed = 1;
        state.record(&third, 0);
        assert!(
            !controls
                .slower(&state, &third, 80.0, false)
                .unwrap()
                .before_failure_threshold
        );

        state.record(&pass(4, 60.0, 10), 0);
        let next = pass(5, 60.0, 7);
        state.record(&next, 0);
        assert!(controls.slower(&state, &next, 80.0, false).is_none());
        let changed = pass(6, 61.0, 7);
        state.record(&changed, 0);
        assert!(controls.slower(&state, &changed, 80.0, false).is_none());
        let mut click_off = pass(7, 61.0, 7);
        click_off.conditions.metronome = MetronomeSupport::Off;
        state.record(&click_off, 0);
        assert!(controls.slower(&state, &click_off, 80.0, true).is_none());
    }
}
