use leptos::prelude::*;
use rudiment_core::learning::{
    BarRange, MetronomeSupport, PrecisionHold, ReassessmentVerdict, TrialRestoration, TrialSession,
    TrialStage,
};
use rudiment_core::practice::ExecutionStart;
use rudiment_core::precision::PrecisionTracker;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// #362: the focused-repetition trial's user-facing state.
#[derive(Clone, PartialEq)]
pub(super) enum TrialPrompt {
    Practising {
        range: BarRange,
        clean_streak: u32,
        required: u32,
        note: String,
    },
    NotComparable {
        range: BarRange,
        note: String,
    },
    Competent {
        range: BarRange,
        note: String,
    },
    Reassessed {
        range: BarRange,
        verdict: ReassessmentVerdict,
        note: String,
    },
}

impl TrialPrompt {
    pub(super) fn range(&self) -> BarRange {
        match self {
            Self::Practising { range, .. }
            | Self::NotComparable { range, .. }
            | Self::Competent { range, .. }
            | Self::Reassessed { range, .. } => *range,
        }
    }
}

/// #362: what a settled focused-trial attempt should do with the running
/// seamless placeholder, if there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TrialBoundaryAction {
    /// The placeholder already performs the decided stage; keep it running.
    KeepPlaceholder,
    /// The placeholder performs the stage just left; adopt the decision at its
    /// own musical boundary.
    DeferLaunch,
    /// No placeholder is running: launch the decided pass immediately.
    Launch,
    /// The trial consumption is over; stop a leftover placeholder.
    Stop,
}

pub(super) fn trial_boundary_action(
    stage: Option<TrialStage>,
    awaiting_choice: bool,
    placeholder_running: bool,
    placeholder_stage: Option<TrialStage>,
) -> TrialBoundaryAction {
    // #364: a bounded recovery offer is a choice point, not another pass. Stop
    // the transport and wait for the learner to restart at the same tempo or
    // exit, so persistent difficulty cannot loop or oscillate.
    if awaiting_choice {
        return TrialBoundaryAction::Stop;
    }
    match stage {
        Some(TrialStage::Focus | TrialStage::Reassess) => {
            if !placeholder_running {
                TrialBoundaryAction::Launch
            } else if placeholder_stage == stage {
                TrialBoundaryAction::KeepPlaceholder
            } else {
                TrialBoundaryAction::DeferLaunch
            }
        }
        _ => TrialBoundaryAction::Stop,
    }
}

/// #364: whether a settled focused-trial attempt may launch another pass
/// automatically.
///
/// A bounded recovery offer waits for the learner's restart or exit, and an
/// incomparable attempt is not evidence for continuing the cycle.
pub(super) fn trial_continues_after_attempt(
    stage: Option<TrialStage>,
    awaiting_choice: bool,
    last_comparable: bool,
) -> bool {
    !awaiting_choice
        && last_comparable
        && matches!(stage, Some(TrialStage::Focus | TrialStage::Reassess))
}

/// #364: apply the settings a cancelled focused trial must restore.
///
/// A trial may have started below the original target tempo, so the original
/// tempo is part of the restoration: leaving the slowed practice tempo behind
/// would make the next adaptive session adopt it as its target.
#[allow(clippy::too_many_arguments)]
pub(super) fn restore_trial_settings(
    restored: TrialRestoration,
    selected_bars: RwSignal<Vec<usize>>,
    loops: RwSignal<u8>,
    repeat_bar_until_good: RwSignal<bool>,
    precision_tolerance: RwSignal<f64>,
    bpm: RwSignal<f64>,
    metronome: RwSignal<bool>,
    subdivision: RwSignal<u8>,
) {
    selected_bars.set(restored.selection);
    loops.set(restored.loops);
    repeat_bar_until_good.set(restored.repeat_until_good);
    precision_tolerance.set(restored.tolerance_ms);
    bpm.set(restored.bpm);
    restore_metronome_support(
        restored.metronome,
        restored.subdivision,
        metronome,
        subdivision,
    );
}

/// #393: discard the focused trial when the whole exercise is restored.
///
/// A full reset supersedes the trial: applying its [`TrialRestoration`] would
/// put the pre-trial tempo, selection and loops back and silently undo the
/// reset. Only the exact metronome support the trial interrupted is restored,
/// together with the autonomous precision tolerance the trial had frozen.
#[allow(clippy::too_many_arguments)]
pub(super) fn discard_trial_for_exercise_reset(
    trial_session: &Rc<RefCell<Option<TrialSession>>>,
    trial_pending: &Rc<RefCell<Option<ExecutionStart>>>,
    trial_placeholder_stage: &Rc<Cell<Option<TrialStage>>>,
    trial_prompt: RwSignal<Option<TrialPrompt>>,
    trial_precision_hold: RwSignal<Option<f64>>,
    precision_tolerance: RwSignal<f64>,
    precision_tracker: &Rc<RefCell<PrecisionTracker>>,
    metronome: RwSignal<bool>,
    subdivision: RwSignal<u8>,
) {
    if let Some(mut session) = trial_session.borrow_mut().take() {
        let restored = session.cancel();
        // Deliberately ignore restored tempo/selection/loops: the full reset
        // already installed the exercise defaults. Support is presentation
        // state the reset does not otherwise own, so put the learner's own
        // metronome back exactly.
        restore_metronome_support(
            restored.metronome,
            restored.subdivision,
            metronome,
            subdivision,
        );
    }
    trial_pending.borrow_mut().take();
    trial_placeholder_stage.set(None);
    trial_prompt.set(None);
    trial_precision_hold.set(None);
    precision_tolerance.set(precision_tracker.borrow().tolerance_ms());
}

/// #365: map a practice-support level onto the existing metronome controls.
///
/// This is presentation integration only: the click itself is still scheduled
/// by the existing audio layer, and canonical scoring never sees it.
pub(super) fn apply_metronome_support(
    support: MetronomeSupport,
    metronome: RwSignal<bool>,
    subdivision: RwSignal<u8>,
) {
    match support {
        MetronomeSupport::Off => metronome.set(false),
        MetronomeSupport::Click => {
            metronome.set(true);
            subdivision.set(1);
        }
        MetronomeSupport::Subdivision => {
            metronome.set(true);
            subdivision.set(2);
        }
    }
}

/// Restore the exact metronome settings a trial interrupted.
///
/// [`apply_metronome_support`] describes a support *level* for the next
/// attempt, where any subdivision above a click is equivalent. Leaving the
/// trial is different: the learner's own subdivision (for example sixteenth
/// notes) must come back exactly, together with whether the click was on.
pub(super) fn restore_metronome_support(
    support: MetronomeSupport,
    subdivision_steps: u8,
    metronome: RwSignal<bool>,
    subdivision: RwSignal<u8>,
) {
    metronome.set(support != MetronomeSupport::Off);
    subdivision.set(subdivision_steps.max(1));
}

/// #362: the practice-only tolerance at an attempt boundary.
///
/// A focused trial owns it while held: an autonomous precision request is
/// ignored by [`PrecisionHold::request`] and only the material safety cap can
/// lower the frozen value. Without a hold the caller keeps its own value.
pub(super) fn resolve_practice_tolerance(
    held: Option<f64>,
    autonomous_request: Option<f64>,
    context_cap_ms: f64,
) -> Option<f64> {
    held.map(|held| {
        let hold = PrecisionHold::new(held);
        hold.request(autonomous_request)
            .unwrap_or_else(|| hold.effective(context_cap_ms).tolerance_ms)
    })
}
