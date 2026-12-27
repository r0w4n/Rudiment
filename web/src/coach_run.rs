//! Runtime boundary consumers for the focused-repetition trial.
//!
//! Trial decisions and pure helpers stay in `coach_trial`; this module wires
//! them to the existing playback/transport handles owned by `App`.

use leptos::prelude::*;
use rudiment_core::learning::{
    AttemptObservation, CanonicalWindows, CountInChoice, DiagnosisRecommendation,
    PracticeConditions, SupportProgressionConfig, TempoProgressionConfig, TrialAcceptanceCriteria,
    TrialEvent, TrialRestoration, TrialSession, TrialStage, bar_patterns, baseline_accuracy_pct,
};
use rudiment_core::practice::{CountIn, ExecutionStart, total_bars};
use rudiment_core::precision::context_cap_ms;
use rudiment_core::{DEFAULT_MATCH_MS, Exercise, SCORING_VERSION};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen_futures::spawn_local;

use crate::coach_observation::{
    attempt_metronome_support, diagnosis_metronome_support, diagnosis_observation,
};
use crate::coach_trial::{
    TrialBoundaryAction, TrialPrompt, apply_metronome_support, resolve_practice_tolerance,
    restore_metronome_support, trial_boundary_action,
};
use crate::midi::input_setup_revision;
use crate::{AdaptiveAdvance, StartRun, TrialBegin, selected_midi_input_id, stop_audio};

/// Input/setup identity associated with the scoring ledger currently in flight.
/// A resumed transport keeps the same ledger, so its contamination must also
/// survive resume; only a genuinely fresh attempt may clear it.
#[derive(Clone, Copy, Default)]
pub(super) struct InputSetupEvidence {
    revision: u64,
    contaminated: bool,
}

impl InputSetupEvidence {
    pub(super) fn launch(mut self, revision: u64, resuming: bool) -> Self {
        if !resuming {
            self.revision = revision;
            self.contaminated = false;
        }
        self
    }

    pub(super) fn mark_changed(mut self) -> Self {
        self.contaminated = true;
        self
    }

    pub(super) fn revision(self) -> Option<u64> {
        (!self.contaminated).then_some(self.revision)
    }
}

/// A setup change can affect both the running successor and an outgoing scorer
/// still settling on its frames. Neither ledger may be treated as a clean pass.
pub(super) fn invalidate_input_setup_ledgers(
    active: &mut InputSetupEvidence,
    draining: Option<&mut InputSetupEvidence>,
) {
    *active = active.mark_changed();
    if let Some(draining) = draining {
        *draining = draining.mark_changed();
    }
}

pub(super) fn input_setup_change_invalidates_attempt(phase: &str) -> bool {
    matches!(phase, "starting" | "count_in" | "running" | "paused")
}

/// Free handles the focused-trial observer reads from `App`.
pub(super) struct TrialObserverInputs {
    pub(super) trial_session: Rc<RefCell<Option<TrialSession>>>,
    pub(super) trial_prompt: RwSignal<Option<TrialPrompt>>,
    pub(super) selected_bars: RwSignal<Vec<usize>>,
    pub(super) loops: RwSignal<u8>,
    pub(super) repeat_bar_until_good: RwSignal<bool>,
    pub(super) bpm: RwSignal<f64>,
    pub(super) trial_precision_hold: RwSignal<Option<f64>>,
    pub(super) precision_tolerance: RwSignal<f64>,
    pub(super) phase: RwSignal<String>,
    pub(super) selection_changed: RwSignal<bool>,
    pub(super) metronome: RwSignal<bool>,
    pub(super) subdivision: RwSignal<u8>,
}

/// #362: build the one consumer of a settled attempt for the focused trial.
///
/// The ordinary done path and the pre-boundary handoff drain both use it, so a
/// seamless trial continuation makes the same decision as a restarted one. It
/// only updates trial state, its prompt and the settings the trial owns; it
/// never changes tempo or metronome.
pub(super) fn build_trial_observer(inputs: TrialObserverInputs) -> Rc<dyn Fn(&AttemptObservation)> {
    let TrialObserverInputs {
        trial_session,
        trial_prompt,
        selected_bars,
        loops,
        repeat_bar_until_good,
        bpm,
        trial_precision_hold,
        precision_tolerance,
        phase,
        selection_changed,
        metronome,
        subdivision,
    } = inputs;
    Rc::new(move |observation| {
        let mut trial = trial_session.borrow_mut();
        let Some(session) = trial.as_mut() else {
            return;
        };
        let required = session.acceptance().required_clean_attempts;
        let range = session.focus();
        match session.observe(observation) {
            TrialEvent::Familiarising { remaining } => {
                trial_prompt.set(Some(TrialPrompt::Practising {
                    range,
                    clean_streak: 0,
                    required,
                    note: format!(
                        "Familiarising: {remaining} attempt(s) before the section is assessed."
                    ),
                }));
            }
            TrialEvent::Practising {
                clean_streak,
                required,
                effective_tolerance_ms,
            } => {
                trial_prompt.set(Some(TrialPrompt::Practising {
                    range,
                    clean_streak,
                    required,
                    note: format!(
                        "Focused bars {}-{} · {clean_streak}/{required} clean repetitions · tolerance {effective_tolerance_ms:.0} ms held",
                        range.start + 1,
                        range.end + 1
                    ),
                }));
            }
            TrialEvent::NotComparable {
                effective_tolerance_ms,
                requested_tolerance_ms,
            } => {
                trial_prompt.set(Some(TrialPrompt::NotComparable {
                    range,
                    note: format!(
                        "Conditions changed: effective tolerance {effective_tolerance_ms:.0} ms versus the held {requested_tolerance_ms:.0} ms. This attempt is not comparable, so the clean streak restarted."
                    ),
                }));
            }
            TrialEvent::Competent {
                clean_attempts,
                mean_accuracy_pct,
                restoration,
            } => {
                // Return to the original context before reassessment, but
                // keep the trial's precision ownership through the
                // reassessment pass: autonomous adjustments would change
                // the conditions being compared. The pass is also
                // single-pass: a continuous loop would never settle it.
                selected_bars.set(restoration.selection.clone());
                loops.set(session.single_pass_loops());
                repeat_bar_until_good.set(false);
                // Competence is only concluded at the original target.
                bpm.set(restoration.bpm);
                let cap = observation.conditions.context_cap_ms;
                trial_precision_hold.set(Some(restoration.tolerance_ms));
                precision_tolerance.set(
                    resolve_practice_tolerance(Some(restoration.tolerance_ms), None, cap)
                        .unwrap_or(restoration.tolerance_ms),
                );
                if phase.get_untracked() == "paused" {
                    selection_changed.set(true);
                }
                trial_prompt.set(Some(TrialPrompt::Competent {
                    range,
                    note: format!(
                        "{clean_attempts} clean repetitions at {mean_accuracy_pct:.0}% mean accuracy. Original selection restored: run the full exercise once to reassess."
                    ),
                }));
            }
            TrialEvent::TempoAdvanced {
                from_bpm,
                to_bpm,
                count_in,
                target_reached,
            } => {
                // Apply the tempo at this musical boundary. A changed tempo
                // is a new attempt, so the execution layer's configured
                // count-in governs it.
                bpm.set(to_bpm);
                if phase.get_untracked() == "paused" {
                    selection_changed.set(true);
                }
                let count_in = match count_in {
                    CountInChoice::Configured => "configured count-in",
                    CountInChoice::Seamless => "seamless",
                };
                trial_prompt.set(Some(TrialPrompt::Practising {
                    range,
                    clean_streak: 0,
                    required,
                    note: format!(
                        "Tempo advanced {from_bpm:.0} → {to_bpm:.0} BPM after sustained success ({count_in}).{}",
                        if target_reached {
                            " Original target reached: rebuild three clean repetitions to conclude competence."
                        } else {
                            " Conditions stay fixed."
                        }
                    ),
                }));
            }
            TrialEvent::RecoveryOffered { at_bpm, attempts } => {
                // Bounded recovery: the tempo never keeps dropping. The
                // existing prompt actions offer a restart at the same tempo
                // or an exit that restores the original settings.
                trial_prompt.set(Some(TrialPrompt::Practising {
                    range,
                    clean_streak: 0,
                    required,
                    note: format!(
                        "{attempts} difficult attempts at the {at_bpm:.0} BPM floor. Practise again at the same tempo or exit; the tempo will not keep dropping."
                    ),
                }));
            }
            TrialEvent::Reassessed(reassessment) => {
                // The reassessment pass is over: give the learner back
                // their original loop, repeat, tempo and tolerance settings
                // while keeping the session available for an explicit retry.
                let restored = session.restoration().clone();
                loops.set(restored.loops);
                repeat_bar_until_good.set(restored.repeat_until_good);
                bpm.set(restored.bpm);
                precision_tolerance.set(restored.tolerance_ms);
                restore_metronome_support(
                    restored.metronome,
                    restored.subdivision,
                    metronome,
                    subdivision,
                );
                trial_precision_hold.set(None);
                trial_prompt.set(Some(TrialPrompt::Reassessed {
                    range,
                    verdict: reassessment.verdict,
                    note: reassessment.explanation,
                }));
            }
            TrialEvent::SupportChanged { change } => {
                // #365: apply exactly one support dimension at this
                // boundary. The trial stays the single tolerance owner;
                // the metronome controls are presentation only and the
                // existing audio layer still schedules the click.
                let cap = observation.conditions.context_cap_ms;
                trial_precision_hold.set(Some(change.to.tolerance_ms));
                precision_tolerance.set(
                    resolve_practice_tolerance(Some(change.to.tolerance_ms), None, cap)
                        .unwrap_or(change.to.tolerance_ms),
                );
                apply_metronome_support(change.to.metronome, metronome, subdivision);
                if phase.get_untracked() == "paused" {
                    selection_changed.set(true);
                }
                trial_prompt.set(Some(TrialPrompt::Practising {
                    range,
                    clean_streak: 0,
                    required,
                    note: change.explanation.clone(),
                }));
            }
            TrialEvent::Finished => {}
        }
    })
}

/// Free handles the focused-trial boundary consumer reads from `App`.
pub(super) struct TrialAdvanceInputs {
    pub(super) trial_session: Rc<RefCell<Option<TrialSession>>>,
    pub(super) observe: Rc<dyn Fn(&AttemptObservation)>,
    pub(super) diagnosis_attempt: Rc<Cell<u64>>,
    pub(super) diagnosis_state: Rc<RefCell<rudiment_core::learning::LearningState>>,
    pub(super) placeholder_stage: Rc<Cell<Option<TrialStage>>>,
    pub(super) pending: Rc<RefCell<Option<ExecutionStart>>>,
    pub(super) start: StartRun,
    pub(super) run_metronome: Rc<Cell<rudiment_core::learning::MetronomeSupport>>,
    pub(super) drained_metronome: Rc<Cell<Option<rudiment_core::learning::MetronomeSupport>>>,
    pub(super) input_setup_evidence: RwSignal<InputSetupEvidence>,
    pub(super) drained_input_revision: Rc<Cell<Option<Option<u64>>>>,
    pub(super) exercise: RwSignal<Exercise>,
    pub(super) bar_sequence: Memo<std::sync::Arc<rudiment_core::practice::BarSequence>>,
    pub(super) bpm: RwSignal<f64>,
    pub(super) precision_tolerance: RwSignal<f64>,
    pub(super) trial_precision_hold: RwSignal<Option<f64>>,
    pub(super) count_in: RwSignal<u8>,
    pub(super) excellent_ms: RwSignal<f64>,
    pub(super) on_time_ms: RwSignal<f64>,
    pub(super) subdivision: RwSignal<u8>,
}

/// #362: boundary consumer for the focused trial.
///
/// A handoff whose results are complete calls it before the boundary; a
/// retained ledger calls it from the successor's drain. It records exactly the
/// observation the ordinary done path would, then starts the next focused pass
/// or, on competence, hands the restored full context to the reassessment.
pub(super) fn build_trial_advance(inputs: TrialAdvanceInputs) -> AdaptiveAdvance {
    let TrialAdvanceInputs {
        trial_session,
        observe,
        diagnosis_attempt,
        diagnosis_state,
        placeholder_stage,
        pending,
        start,
        run_metronome,
        drained_metronome,
        input_setup_evidence,
        drained_input_revision,
        exercise,
        bar_sequence,
        bpm,
        precision_tolerance,
        trial_precision_hold,
        count_in,
        excellent_ms,
        on_time_ms,
        subdivision,
    } = inputs;
    Rc::new(move |summary, placeholder_running, _completed_timing| {
        // Consume any retained-attempt conditions first so an early return
        // can never leave them to be attributed to a later attempt.
        let drained_metronome = drained_metronome.take();
        let input_revision = drained_input_revision
            .take()
            .unwrap_or_else(|| input_setup_evidence.get_untracked().revision());
        let current_exercise = exercise.get_untracked();
        let sequence = bar_sequence.get_untracked();
        let bars = sequence.bars();
        if bars.is_empty() {
            stop_audio();
            return;
        }
        let current_bpm = bpm.get_untracked();
        let cap = context_cap_ms(
            &current_exercise.hits,
            current_bpm,
            &current_exercise.tempo_map,
        );
        // Re-apply the frozen practice tolerance (safety cap included)
        // before recording the attempt, exactly as the done path does, so
        // the observation describes the conditions actually used.
        if let Some(held) = trial_precision_hold.get_untracked()
            && let Some(effective) = resolve_practice_tolerance(Some(held), None, cap)
        {
            precision_tolerance.set(effective);
        }
        let conditions = PracticeConditions {
            bpm: current_bpm,
            // A drained attempt is observed with the metronome it
            // launched with, not support applied while its successor runs.
            metronome: attempt_metronome_support(drained_metronome, run_metronome.get()),
            practice_tolerance_ms: precision_tolerance.get_untracked(),
            context_cap_ms: cap,
            canonical: CanonicalWindows {
                perfect_ms: excellent_ms.get_untracked(),
                good_ms: on_time_ms.get_untracked(),
                match_ms: DEFAULT_MATCH_MS,
            },
            tempo_map_hash: current_exercise.tempo_map.iter().fold(0u64, |h, c| {
                h.wrapping_mul(31)
                    .wrapping_add(c.tick)
                    .wrapping_mul(31)
                    .wrapping_add(c.beat.to_bits())
                    .wrapping_mul(31)
                    .wrapping_add(c.bpm.to_bits())
            }),
            click_subdivision: subdivision.get_untracked(),
            input_revision,
            scoring_version: SCORING_VERSION,
        };
        let attempt = diagnosis_attempt.get() + 1;
        diagnosis_attempt.set(attempt);
        let mut observation = diagnosis_observation(
            attempt,
            &current_exercise.id,
            bars,
            conditions,
            sequence.bar_beats(),
            &summary,
        );
        observation.content_hash = current_exercise.content_hash.clone();
        observation.selected_track = current_exercise.selected_track;
        observation.patterns = bar_patterns(&current_exercise, bars);
        diagnosis_state.borrow_mut().record(&observation, 0);
        observe(&observation);
        let awaiting_choice = trial_session
            .borrow()
            .as_ref()
            .is_some_and(|session| session.tempo().awaiting_choice());
        let stage = trial_session.borrow().as_ref().map(TrialSession::stage);
        let start_choice = ExecutionStart::resolve(
            CountIn::from_stored(count_in.get_untracked()),
            CountIn::from_stored(count_in.get_untracked()).is_off(),
        );
        match trial_boundary_action(
            stage,
            awaiting_choice,
            placeholder_running,
            placeholder_stage.get(),
        ) {
            TrialBoundaryAction::KeepPlaceholder => {}
            TrialBoundaryAction::DeferLaunch => {
                // The placeholder performs the stage we just left; adopt
                // the decided stage at its own boundary.
                *pending.borrow_mut() = Some(start_choice);
            }
            TrialBoundaryAction::Launch => {
                let start = start.clone();
                spawn_local(async move { start(start_choice) });
            }
            TrialBoundaryAction::Stop => {
                // A recovery offer stops the transport even without a
                // placeholder; a finished trial stops a leftover one.
                if placeholder_running || awaiting_choice {
                    stop_audio();
                }
            }
        }
    })
}

/// Free handles the focused-trial starter reads from `App`.
pub(super) struct TrialBeginInputs {
    pub(super) start_run: StartRun,
    pub(super) save: Rc<dyn Fn()>,
    pub(super) diagnosis_state: Rc<RefCell<rudiment_core::learning::LearningState>>,
    pub(super) selected_bars: RwSignal<Vec<usize>>,
    pub(super) loops: RwSignal<u8>,
    pub(super) precision_tolerance: RwSignal<f64>,
    pub(super) exercise: RwSignal<Exercise>,
    pub(super) midi_bindings: RwSignal<Vec<rudiment_core::MidiBinding>>,
    pub(super) bpm: RwSignal<f64>,
    pub(super) metronome: RwSignal<bool>,
    pub(super) subdivision: RwSignal<u8>,
    pub(super) excellent_ms: RwSignal<f64>,
    pub(super) on_time_ms: RwSignal<f64>,
    pub(super) repeat_bar_until_good: RwSignal<bool>,
    pub(super) phase: RwSignal<String>,
    pub(super) selection_changed: RwSignal<bool>,
    pub(super) trial_precision_hold: RwSignal<Option<f64>>,
    pub(super) trial_session_view: StoredValue<Rc<RefCell<Option<TrialSession>>>, LocalStorage>,
    pub(super) trial_prompt: RwSignal<Option<TrialPrompt>>,
    pub(super) diagnosis_prompt: RwSignal<Option<DiagnosisRecommendation>>,
    pub(super) count_in: RwSignal<u8>,
}

/// #444: the one implementation of "accept a diagnosis".
///
/// Both an idle prompt and a boundary-deferred prompt during looping use it, so
/// the focused cycle always enters through the existing execution start.
pub(super) fn build_trial_begin(inputs: TrialBeginInputs) -> TrialBegin {
    let TrialBeginInputs {
        start_run,
        save,
        diagnosis_state,
        selected_bars,
        loops,
        precision_tolerance,
        exercise,
        midi_bindings,
        bpm,
        metronome,
        subdivision,
        excellent_ms,
        on_time_ms,
        repeat_bar_until_good,
        phase,
        selection_changed,
        trial_precision_hold,
        trial_session_view,
        trial_prompt,
        diagnosis_prompt,
        count_in,
    } = inputs;
    Rc::new(move |recommendation: DiagnosisRecommendation| {
        let original_selection = selected_bars.get_untracked();
        let original_loops = loops.get_untracked();
        let tolerance = precision_tolerance.get_untracked();
        let current_exercise = exercise.get_untracked();
        let current_bpm = bpm.get_untracked();
        let cap = context_cap_ms(
            &current_exercise.hits,
            current_bpm,
            &current_exercise.tempo_map,
        );
        let conditions = PracticeConditions {
            bpm: current_bpm,
            metronome: diagnosis_metronome_support(
                metronome.get_untracked(),
                subdivision.get_untracked(),
            ),
            practice_tolerance_ms: tolerance,
            context_cap_ms: cap,
            canonical: CanonicalWindows {
                perfect_ms: excellent_ms.get_untracked(),
                good_ms: on_time_ms.get_untracked(),
                match_ms: DEFAULT_MATCH_MS,
            },
            tempo_map_hash: current_exercise.tempo_map.iter().fold(0u64, |h, c| {
                h.wrapping_mul(31)
                    .wrapping_add(c.tick)
                    .wrapping_mul(31)
                    .wrapping_add(c.beat.to_bits())
                    .wrapping_mul(31)
                    .wrapping_add(c.bpm.to_bits())
            }),
            click_subdivision: subdivision.get_untracked(),
            input_revision: Some(input_setup_revision(
                selected_midi_input_id().as_deref(),
                &midi_bindings.get_untracked(),
            )),
            scoring_version: SCORING_VERSION,
        };
        // An empty selection is "all bars"; expand it so the baseline and
        // reassessment compare against the actual full context instead of
        // the empty sentinel.
        let original_context = if original_selection.is_empty() {
            (0..total_bars(&current_exercise)).collect::<Vec<_>>()
        } else {
            original_selection.clone()
        };
        let baseline = baseline_accuracy_pct(&diagnosis_state.borrow(), &original_context);
        if let Ok(session) = TrialSession::start(
            TrialAcceptanceCriteria::default(),
            recommendation.range,
            conditions,
            TrialRestoration {
                selection: original_selection,
                loops: original_loops,
                repeat_until_good: repeat_bar_until_good.get_untracked(),
                tolerance_ms: tolerance,
                bpm: current_bpm,
                metronome: conditions.metronome,
                subdivision: subdivision.get_untracked(),
            },
            baseline,
        )
        .and_then(|session| {
            session
                .with_material(
                    current_exercise.id.clone(),
                    current_exercise.content_hash.clone(),
                )
                .with_original_context(original_context)
                .with_tempo_progression(TempoProgressionConfig::default())
                .and_then(|session| session.with_support(SupportProgressionConfig::default()))
        }) {
            let range = session.focus();
            let required = session.acceptance().required_clean_attempts;
            let effective = session.effective_tolerance(cap).tolerance_ms;
            trial_precision_hold.set(Some(effective));
            precision_tolerance.set(effective);
            // Start at the achievable tempo when evidence warranted it;
            // the original target stays in the session.
            let start_bpm = session.current_bpm();
            *trial_session_view.get_value().borrow_mut() = Some(session);
            bpm.set(start_bpm);
            selected_bars.set(range.bars().collect());
            // Trial passes are single-pass and never use
            // repeat-until-good: either would keep one attempt from
            // settling. The originals are restored when the trial ends.
            loops.set(1);
            repeat_bar_until_good.set(false);
            if phase.get_untracked() == "paused" {
                selection_changed.set(true);
            }
            trial_prompt.set(Some(TrialPrompt::Practising {
                range,
                clean_streak: 0,
                required,
                note: format!(
                    "Focused bars {}-{} started at {start_bpm:.0} BPM; metronome and tolerance support may change one step at a time on sustained evidence, with the reason shown, while tempo rises only on sustained success.",
                    range.start + 1,
                    range.end + 1
                ),
            }));
            diagnosis_prompt.set(None);
            save();
            start_run(ExecutionStart::resolve(
                CountIn::from_stored(count_in.get_untracked()),
                false,
            ));
        }
    })
}

#[cfg(test)]
mod input_setup_evidence_tests {
    use super::{
        InputSetupEvidence, PracticeConditions, input_setup_change_invalidates_attempt,
        invalidate_input_setup_ledgers,
    };
    use rudiment_core::learning::MetronomeSupport;

    #[test]
    fn mixed_setup_evidence_survives_pause_and_resume_until_a_fresh_attempt() {
        let mut evidence = InputSetupEvidence::default().launch(10, false);
        assert_eq!(evidence.revision(), Some(10));

        evidence = evidence.mark_changed();
        assert_eq!(evidence.revision(), None);

        // Resume uses the existing scorer/ledger. A new live setup cannot
        // relabel its accumulated observations as a clean pass.
        evidence = evidence.launch(20, true);
        assert_eq!(evidence.revision(), None);
        let mut resumed_conditions =
            PracticeConditions::new(120.0, MetronomeSupport::Click, 60.0, 180.0);
        resumed_conditions.input_revision = evidence.revision();
        let mut clean_conditions =
            PracticeConditions::new(120.0, MetronomeSupport::Click, 60.0, 180.0);
        clean_conditions.input_revision = Some(20);
        assert!(!resumed_conditions.comparable_with(clean_conditions));

        // A port/mapping change made during the paused interval contaminates
        // the same retained ledger too; resume must not clear either change.
        evidence = evidence.mark_changed();
        evidence = evidence.launch(30, true);
        assert_eq!(evidence.revision(), None);
        let mut later_clean_conditions =
            PracticeConditions::new(120.0, MetronomeSupport::Click, 60.0, 180.0);
        later_clean_conditions.input_revision = Some(30);
        assert!(!resumed_conditions.comparable_with(later_clean_conditions));

        // Only a new scorer may establish a fresh setup identity.
        evidence = evidence.launch(30, false);
        assert_eq!(evidence.revision(), Some(30));
    }

    #[test]
    fn setup_changes_while_paused_invalidate_the_retained_attempt() {
        assert!(input_setup_change_invalidates_attempt("paused"));
        assert!(input_setup_change_invalidates_attempt("running"));
        assert!(!input_setup_change_invalidates_attempt("finished"));
    }

    #[test]
    fn setup_change_during_unsettled_handoff_invalidates_both_scoring_ledgers() {
        let mut outgoing = InputSetupEvidence::default().launch(10, false);
        // The outgoing scorer still has unsettled expected notes when its
        // successor starts. Launching the successor must not overwrite A.
        let mut successor = outgoing.launch(20, false);
        assert_eq!(outgoing.revision(), Some(10));
        assert_eq!(successor.revision(), Some(20));
        invalidate_input_setup_ledgers(&mut successor, Some(&mut outgoing));
        assert_eq!(outgoing.revision(), None);
        assert_eq!(successor.revision(), None);
        let mut drained_conditions =
            PracticeConditions::new(120.0, MetronomeSupport::Click, 60.0, 180.0);
        drained_conditions.input_revision = outgoing.revision();
        let mut clean_a = drained_conditions;
        clean_a.input_revision = Some(10);
        assert!(!drained_conditions.comparable_with(clean_a));
        // Switching back to A cannot restore the invalidated drain, but a
        // genuinely fresh attempt can use A for later comparisons.
        invalidate_input_setup_ledgers(&mut successor, Some(&mut outgoing));
        assert_eq!(outgoing.revision(), None);
        assert_eq!(successor.launch(10, false).revision(), Some(10));
    }
}
