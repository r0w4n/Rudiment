use leptos::prelude::*;
use rudiment_core::ScoringFeedback;
use rudiment_core::timing_cue::{TimingCue, TimingCueState};
use rudiment_core::timing_trend::{TimingTrendEstimator, TimingTrendSnapshot};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Attempt-lifecycle boundaries that must discard the live timing trend
/// (issue 532): a trend never spans attempts, tempos, count-ins, pauses,
/// selections, completion or a change of exercise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TimingTrendBoundary {
    AttemptStart,
    TempoChange,
    CountIn,
    Pause,
    Resume,
    SelectionChange,
    /// The attempt settled at its boundary, whether the transport stops or
    /// hands off seamlessly to the next pass, so the live cue must not span
    /// attempts.
    AttemptComplete,
    /// The player navigated: another exercise loaded, an import replaced the
    /// current one, or the current activity was stopped.
    Navigation,
}

/// The one completed-pass trend snapshot consumed by boundary guidance. It is
/// captured before the live estimator resets and contains no hit history.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct CompletedTimingTrend {
    /// Monotonic attempt-boundary identity used to make a duplicated settle
    /// callback idempotent without conflating two genuinely identical passes.
    pub(super) boundary_id: u64,
    pub(super) snapshot: TimingTrendSnapshot,
    pub(super) cue: TimingCue,
}

/// Shared handle to the pure core [`TimingTrendEstimator`] and its hysteretic
/// [`TimingCueState`] on the practice path. The estimator is fed exactly once
/// per confirmed scoring result and reset at every attempt-lifecycle boundary.
/// It is presentation/coaching state: it never changes scoring, precision
/// ownership or learning decisions. The optional cue signal is published only
/// when the cue actually changes, so a steady trend performs no DOM work.
#[derive(Clone, Default)]
pub(super) struct TimingTrendHandle {
    estimator: Rc<RefCell<TimingTrendEstimator>>,
    cue: Rc<RefCell<TimingCueState>>,
    cue_signal: Option<RwSignal<TimingCue>>,
    completed: Rc<Cell<Option<CompletedTimingTrend>>>,
    completed_boundary_id: Rc<Cell<u64>>,
}

impl TimingTrendHandle {
    #[cfg(test)]
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Production constructor: publish cue transitions to the overlay.
    pub(super) fn with_cue(cue_signal: RwSignal<TimingCue>) -> Self {
        Self {
            cue_signal: Some(cue_signal),
            ..Self::default()
        }
    }

    /// Feed one authoritative scoring update from `take_feedback_update`.
    ///
    /// The scorer delivers each newly confirmed result exactly once (its
    /// feedback cursor is pinned by the core test
    /// `v4_confirmed_updates_are_emitted_once_from_the_single_result_store`)
    /// plus the current provisional projection, so feeding every update counts
    /// a confirmed matched hit once and provisional hits are ignored by the
    /// estimator itself. `outgoing_attempt` marks results routed through the
    /// retained ledger of an attempt that already handed off: they settle the
    /// previous attempt and must never join the successor's trend.
    pub(super) fn observe_update(&self, feedback: &[ScoringFeedback], outgoing_attempt: bool) {
        if feedback.is_empty() || outgoing_attempt {
            return;
        }
        let mut estimator = self.estimator.borrow_mut();
        let mut cue = self.cue.borrow_mut();
        for item in feedback {
            if estimator.observe_feedback(item) {
                let next = cue.observe(estimator.snapshot());
                self.publish_cue(next);
            }
        }
    }

    /// Publish only real transitions. With no signal (unit tests) this is a
    /// no-op, so the pure handle needs no reactive runtime.
    pub(super) fn publish_cue(&self, next: TimingCue) {
        let Some(signal) = self.cue_signal else {
            return;
        };
        if signal.get_untracked() != next {
            signal.set(next);
        }
    }

    /// Discard all history at a lifecycle boundary. `boundary` documents the
    /// owner at the call site and keeps the reset rule in one place.
    pub(super) fn reset_for(&self, _boundary: TimingTrendBoundary) {
        if _boundary == TimingTrendBoundary::AttemptComplete {
            // A later completed pass may have been running as a seamless
            // placeholder and therefore had no AttemptStart reset after this
            // snapshot. Every completion creates its own identity.
            let boundary_id = self.completed_boundary_id.get().wrapping_add(1);
            self.completed_boundary_id.set(boundary_id);
            self.completed.set(Some(CompletedTimingTrend {
                boundary_id,
                snapshot: self.estimator.borrow().snapshot(),
                cue: self.cue.borrow().cue(),
            }));
        } else {
            self.completed.set(None);
        }
        self.estimator.borrow_mut().reset();
        self.reset_cue();
    }
    /// The completed attempt's last live trend, captured by `reset_for`.
    #[cfg(test)]
    pub(super) fn completed_context(&self) -> Option<CompletedTimingTrend> {
        self.completed.get()
    }

    /// Clear only the visible cue, keeping the estimator history. Used when the
    /// Coach mode is switched, so a stale cue can never reappear.
    pub(super) fn reset_cue(&self) {
        let next = self.cue.borrow_mut().reset();
        self.publish_cue(next);
    }

    /// Read-only snapshot for the coaching cue (slice 2/2).
    #[cfg(test)]
    pub(super) fn snapshot(&self) -> TimingTrendSnapshot {
        self.estimator.borrow().snapshot()
    }

    /// Current coaching cue (neutral when inactive or before enough hits).
    #[cfg(test)]
    pub(super) fn cue(&self) -> TimingCue {
        self.cue.borrow().cue()
    }
}
