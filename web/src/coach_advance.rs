//! Runtime boundary consumer for an adaptive Coach attempt.
//!
//! The learning policy and session state live in `coach_session` and the core
//! learning modules; this module only wires one settled attempt to the existing
//! playback/transport decisions.

use leptos::prelude::*;
use rudiment_core::learning::{
    CanonicalWindows, MetronomeRequest, MetronomeSupport, PracticeConditions,
};
use rudiment_core::practice::{BarSequence, CountIn, ExecutionStart, Tempo};
use rudiment_core::precision::context_cap_ms;
use rudiment_core::{DEFAULT_MATCH_MS, Exercise, SCORING_VERSION};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use wasm_bindgen_futures::spawn_local;

use crate::coach_lesson::{CoachLesson, save_settled_lesson};
use crate::coach_observation::{attempt_metronome_support, diagnosis_metronome_support};
use crate::coach_run::InputSetupEvidence;
use crate::coach_session::{
    AdaptiveSession, PlaceholderChanges, adaptive_count_in_bars, placeholder_matches_decision,
};
use crate::coach_status::AdaptiveStatus;
use crate::{
    AdaptiveAction, AdaptiveAdvance, AdaptiveAttempt, AdaptivePhase, AdaptiveSplash,
    PendingAdaptiveLaunch, PendingLaunchSlot, StartRun, scroll_score_to_beat, set_practice_active,
    stop_audio,
};

/// Free handles the adaptive boundary consumer reads from `App`.
pub(super) struct AdaptiveAdvanceInputs {
    pub(super) start: StartRun,
    pub(super) controller: Rc<RefCell<Option<AdaptiveSession>>>,
    pub(super) bpm_signal: RwSignal<f64>,
    pub(super) adaptive_bars_signal: RwSignal<Option<Vec<usize>>>,
    pub(super) adaptive_status_signal: RwSignal<Option<AdaptiveStatus>>,
    pub(super) adaptive_splash_signal: RwSignal<Option<AdaptiveSplash>>,
    pub(super) phase: RwSignal<String>,
    pub(super) run_generation: RwSignal<u64>,
    pub(super) progress: RwSignal<f64>,
    pub(super) timeline_beat: RwSignal<f64>,
    pub(super) pending_launch_for_advance: PendingLaunchSlot,
    pub(super) filler_active_for_advance: Rc<Cell<bool>>,
    pub(super) metronome_for_advance: RwSignal<bool>,
    pub(super) subdivision_for_advance: RwSignal<u8>,
    pub(super) run_metronome_for_advance: Rc<Cell<MetronomeSupport>>,
    pub(super) drained_metronome_for_advance: Rc<Cell<Option<MetronomeSupport>>>,
    pub(super) precision_for_advance: RwSignal<f64>,
    pub(super) excellent_for_advance: RwSignal<f64>,
    pub(super) on_time_for_advance: RwSignal<f64>,
    pub(super) exercise_for_advance: RwSignal<Exercise>,
    pub(super) input_setup_evidence_for_advance: RwSignal<InputSetupEvidence>,
    pub(super) drained_input_revision_for_advance: Rc<Cell<Option<Option<u64>>>>,
    pub(super) bar_sequence: Memo<Arc<BarSequence>>,
    pub(super) count_in: RwSignal<u8>,
    pub(super) lesson_save: RwSignal<Option<crate::coach_lesson::CoachLessonSave>>,
}

/// The browser completion path can deliver the same settled boundary twice
/// when a retained scorer and transport completion converge. Claim each
/// completed-boundary identity once so observation and launch stay idempotent.
#[derive(Default)]
struct CompletedBoundaryClaim {
    last: Cell<Option<u64>>,
}

impl CompletedBoundaryClaim {
    fn claim(&self, boundary_id: u64) -> bool {
        if self.last.get() == Some(boundary_id) {
            return false;
        }
        self.last.set(Some(boundary_id));
        true
    }

    fn run_once(
        &self,
        completed_timing: Option<crate::coach_trend::CompletedTimingTrend>,
        advance: impl FnOnce(Option<crate::coach_trend::CompletedTimingTrend>),
    ) {
        if let Some(completed_timing) = completed_timing
            && !self.claim(completed_timing.boundary_id)
        {
            return;
        }
        advance(completed_timing);
    }
}

pub(super) fn build_adaptive_advance(inputs: AdaptiveAdvanceInputs) -> AdaptiveAdvance {
    let AdaptiveAdvanceInputs {
        start,
        controller,
        bpm_signal,
        adaptive_bars_signal,
        adaptive_status_signal,
        adaptive_splash_signal,
        phase,
        run_generation,
        progress,
        timeline_beat,
        pending_launch_for_advance,
        filler_active_for_advance,
        metronome_for_advance,
        subdivision_for_advance,
        run_metronome_for_advance,
        drained_metronome_for_advance,
        precision_for_advance,
        excellent_for_advance,
        on_time_for_advance,
        exercise_for_advance,
        input_setup_evidence_for_advance,
        drained_input_revision_for_advance,
        bar_sequence,
        count_in,
        lesson_save,
    } = inputs;
    let completed_boundary_claim = Rc::new(CompletedBoundaryClaim::default());
    let completed_boundary_claim_for_advance = completed_boundary_claim.clone();
    let advance: AdaptiveAdvance = Rc::new(move |summary, placeholder_running, timing| {
        let completed_timing = timing;
        // The completion path passes the outgoing scorer's own snapshot.
        // A seamless successor never supplies its live state to this decision.
        completed_boundary_claim_for_advance.run_once(completed_timing, |completed_timing| {
            // Consume any retained-attempt conditions first so an early return
            // can never leave them to be attributed to a later attempt.
            let drained_metronome = drained_metronome_for_advance.take();
            let input_revision = drained_input_revision_for_advance
                .take()
                .unwrap_or_else(|| input_setup_evidence_for_advance.get_untracked().revision());
            let mut controller_ref = controller.borrow_mut();
            let Some(controller) = controller_ref.as_mut() else {
                // No active session: nothing will launch a successor, so the
                // continuous adaptive transport must be stopped here.
                stop_audio();
                return;
            };
            if controller.phase() == AdaptivePhase::Finished {
                return;
            }
            let performed = bar_sequence.get_untracked().bars().to_vec();
            let performed_for_placeholder = performed.clone();
            let current_bpm = bpm_signal.get_untracked();
            let current_exercise = exercise_for_advance.get_untracked();
            // The conditions the completed attempt actually ran with are part
            // of the observation: a conclusion can never be detached from the
            // tempo, metronome support, tolerance and material cap that
            // produced its evidence.
            let conditions = PracticeConditions {
                bpm: current_bpm,
                // The support this attempt actually launched with: a drained
                // attempt keeps its own captured value, and support applied
                // while its seamless successor already runs is never
                // attributed to it.
                metronome: attempt_metronome_support(
                    drained_metronome,
                    run_metronome_for_advance.get(),
                ),
                practice_tolerance_ms: precision_for_advance.get_untracked(),
                context_cap_ms: context_cap_ms(
                    &current_exercise.hits,
                    current_bpm,
                    &current_exercise.tempo_map,
                ),
                canonical: CanonicalWindows {
                    perfect_ms: excellent_for_advance.get_untracked(),
                    good_ms: on_time_for_advance.get_untracked(),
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
                click_subdivision: subdivision_for_advance.get_untracked(),
                input_revision,
                scoring_version: SCORING_VERSION,
            };
            // The controller phase before `observe` is the phase the completed
            // attempt was performed in; it distinguishes a full-sheet attempt
            // ending in remediation entry (issue 193) from a repeat inside
            // remediation.
            let previous_phase = controller.phase();
            let step = controller.observe_with_timing(
                &AdaptiveAttempt {
                    summary: summary.clone(),
                    performed_bars: performed.clone(),
                },
                conditions,
                completed_timing.unwrap_or_default(),
            );
            let decision = step.decision;
            let metronome_request = step.metronome;
            // C11a: capture what the settled-outcome write needs before the
            // controller borrow ends. The session is not cloneable by design;
            // the lesson assembles from the observed evidence and conditions.
            let summary_for_lesson = summary.clone();
            let performed_for_lesson = performed.clone();
            let timing_for_lesson = completed_timing;
            let input_revision_for_lesson = input_revision;
            let performed_for_summary = performed.clone();
            let lesson_target_bpm = controller.target_bpm();
            let _ = performed_for_summary;
            let lesson_input_class = if input_revision.is_some() {
                "midi"
            } else {
                "keyboard"
            };
            let exercise_id_for_lesson = current_exercise.id.clone();
            // #514: the policy owns the practice-only tolerance in an adaptive
            // session. The mechanism has already applied its safety bounds,
            // context cap and tempo-change hold, so applying this value is the
            // only tolerance mutation at the boundary.
            let precision_changed =
                (step.precision.tolerance_ms - conditions.practice_tolerance_ms).abs()
                    > f64::EPSILON;
            precision_for_advance.set(step.precision.tolerance_ms);
            adaptive_status_signal.set(Some(AdaptiveStatus::from_decision(&decision)));
            drop(controller_ref);
            if decision.action == AdaptiveAction::Finish {
                pending_launch_for_advance.borrow_mut().take();
                filler_active_for_advance.set(false);
                adaptive_splash_signal.set(None);
                run_generation.update(|generation| *generation += 1);
                set_practice_active(false);
                stop_audio();
                if let Some(target) = decision
                    .guidance
                    .as_ref()
                    .and_then(|guidance| guidance.repeated_timing)
                {
                    let sequence = bar_sequence.get_untracked();
                    if let Some(index) = sequence.bars().iter().position(|bar| *bar == target.bar) {
                        let offset = target.offset_micro_beats as f64 / 1_000_000.0;
                        let beat = sequence.origin() + index as f64 * sequence.bar_beats() + offset;
                        // Position the stopped score at the next note to try;
                        // this is display state, not a transport seek.
                        progress.set(beat);
                        timeline_beat.set(beat);
                        scroll_score_to_beat(sequence.display_beat(beat));
                    }
                }
                // Keep the settled Coach result visible. Only an explicit
                // restart or Start may begin another check.
                phase.set("coach_finished".into());
                // C11a (#590): the settled check is the one compact personal
                // outcome. The storage contract owns deduplication, retention,
                // the owning profile and the forget epoch; this only assembles
                // the aggregate evidence actually observed.
                let lesson = CoachLesson::settled(
                    &current_exercise,
                    &summary_for_lesson,
                    &performed_for_lesson,
                    &decision,
                    timing_for_lesson.as_ref().unwrap_or(&Default::default()),
                    lesson_target_bpm,
                    conditions.bpm,
                    conditions.metronome != rudiment_core::learning::MetronomeSupport::Off,
                    conditions.click_subdivision,
                    conditions.canonical.perfect_ms,
                    conditions.canonical.good_ms,
                    lesson_input_class,
                    input_revision_for_lesson,
                    &format!(
                        "coach-{}-{}",
                        exercise_id_for_lesson,
                        run_generation.get_untracked()
                    ),
                );
                let lesson_save_signal = lesson_save;
                save_settled_lesson(lesson, move |result| lesson_save_signal.set(Some(result)));
                return;
            }
            // The learning policy's metronome request is applied through the
            // same bridge-backed controls the user owns; it never schedules
            // audio itself. A run's click is fixed when it launches, so a
            // support change is an execution change too: the seamless
            // placeholder shortcut below must not keep a run whose support the
            // decision just replaced.
            let metronome_before = diagnosis_metronome_support(
                metronome_for_advance.get_untracked(),
                subdivision_for_advance.get_untracked(),
            );
            let metronome_changed = matches!(
                metronome_request,
                MetronomeRequest::Set(support) if support != metronome_before
            );
            match metronome_request {
                MetronomeRequest::Hold => {}
                MetronomeRequest::Set(MetronomeSupport::Off) => {
                    metronome_for_advance.set(false);
                }
                MetronomeRequest::Set(MetronomeSupport::Click) => {
                    metronome_for_advance.set(true);
                    subdivision_for_advance.set(1);
                }
                MetronomeRequest::Set(MetronomeSupport::Subdivision) => {
                    metronome_for_advance.set(true);
                    if subdivision_for_advance.get_untracked() < 2 {
                        subdivision_for_advance.set(2);
                    }
                }
            }
            let start = start.clone();
            // Full-sheet attempts (the initial assessment, repeats, tempo
            // changes and the return from bar practice) always begin with the
            // configured count-in at the upcoming attempt's tempo. A tempo
            // change during the single-bar looping phase also counts in at
            // the new tempo (issue 194), and so does the unchanged-tempo
            // entry into remediation after a full-piece attempt (issues 193
            // and 230); only unchanged-tempo bar repetitions inside
            // remediation continue seamlessly without a count-in so focused
            // repetitions stay continuous.
            let count_bars =
                adaptive_count_in_bars(&decision, previous_phase, count_in.get_untracked());
            // The transition announcement shows during the count-in before
            // the upcoming attempt. Unchanged-tempo repetitions without a
            // count-in stay uninterrupted: no splash, only the status line.
            // A genuine entry into bar practice announces the upcoming
            // remedial bars instead of the plain phase heading (issue 230).
            if count_bars > 0 {
                let status = AdaptiveStatus::from_decision(&decision);
                let splash = if decision.action == AdaptiveAction::BeginDiagnostic {
                    // Issue 241: the diagnostic transition announces the
                    // progress check at the original tempo.
                    AdaptiveSplash::diagnostic_entry(&status)
                } else if decision.phase == AdaptivePhase::BarPractice
                    && previous_phase != AdaptivePhase::BarPractice
                {
                    AdaptiveSplash::bar_practice_entry(&status)
                } else {
                    AdaptiveSplash::from_status(&status)
                };
                adaptive_splash_signal.set(Some(splash));
            }
            // Placeholder successor (issue 158): when the drain hands back a
            // summary after the boundary, a seamless successor at the current
            // tempo, scope and metronome support is already running. If the
            // decision would launch exactly that attempt, keep it instead of
            // relaunching it; any different outcome (tempo, scope or support
            // change, configured count-in) replaces it with a fresh clock at
            // the upcoming attempt's parameters.
            if placeholder_running {
                // A non-filler placeholder already is the decided attempt
                // when the decision repeats it at the same tempo, scope and
                // support; an assessment filler never is (issue 158): the
                // decided attempt replaces the filler at the filler's own
                // boundary handoff.
                if placeholder_matches_decision(
                    count_bars,
                    filler_active_for_advance.get(),
                    PlaceholderChanges {
                        metronome: metronome_changed,
                        precision: precision_changed,
                    },
                    decision.bpm,
                    current_bpm,
                    &decision.bars,
                    &performed_for_placeholder,
                ) {
                    // The running placeholder already is the decided attempt.
                    return;
                }
                // The decision changed the upcoming attempt (tempo, scope or
                // metronome support).
                // Launching it immediately would restart the clock mid-bar and
                // pull its first downbeat ahead of the bar grid; instead defer
                // the launch to the placeholder's own boundary handoff, where
                // the still-running transport adopts the decided attempt
                // exactly at the musical boundary.
                *pending_launch_for_advance.borrow_mut() = Some(PendingAdaptiveLaunch {
                    start: ExecutionStart::resolve(
                        CountIn::from_stored(count_bars),
                        count_bars == 0,
                    ),
                    bpm: Tempo::clamped(decision.bpm),
                    bars: decision.bars,
                });
                return;
            }
            bpm_signal.set(decision.bpm);
            adaptive_bars_signal.set(Some(decision.bars));
            let boundary_generation = run_generation.get_untracked();
            spawn_local(async move {
                if run_generation.get_untracked() != boundary_generation {
                    return;
                }
                // An adaptive successor attempt adopts the still-running
                // transport so a repeated bar continues seamlessly at the
                // musical boundary (issue 127); full-sheet attempts (issue
                // 131) restart with the configured count-in at the upcoming
                // attempt's tempo.
                start(ExecutionStart::resolve(
                    CountIn::from_stored(count_bars),
                    count_bars == 0,
                ));
            });
        });
    });
    advance
}

#[cfg(test)]
mod tests {
    use super::CompletedBoundaryClaim;
    use crate::coach_trend::{CompletedTimingTrend, TimingTrendBoundary, TimingTrendHandle};
    use rudiment_core::timing_trend::TimingVoice;
    use rudiment_core::{HitResult, Instrument, Judgement, ScoringFeedback};

    fn confirmed(voice: Instrument, beat: f64, error_ms: f64) -> ScoringFeedback {
        ScoringFeedback {
            result: HitResult {
                expected_id: Some(format!("{voice:?}-{beat}")),
                expected_beat: Some(beat),
                expected_timestamp_ms: Some(beat * 1000.0),
                observed_ms: Some(beat * 1000.0 + error_ms),
                actual_timestamp_ms: Some(beat * 1000.0 + error_ms),
                error_ms: Some(error_ms),
                window_ms: 100.0,
                instrument: voice,
                midi_note: Some(if voice == Instrument::Kick { 36 } else { 42 }),
                judgement: Judgement::Perfect,
                excellent: false,
                note_score: 100.0,
                missed: false,
            },
            confirmed: true,
        }
    }

    #[test]
    fn unsettled_handoff_owns_the_early_kick_trend_through_successor_start() {
        // Count-in off: the placeholder starts at the handoff, *before* the
        // outgoing scorer settles. The ledger carries its completed context.
        let trend = TimingTrendHandle::new();
        for beat in 0..8 {
            trend.observe_update(
                &[
                    confirmed(Instrument::Kick, beat as f64 * 2.0, -24.0),
                    confirmed(Instrument::ClosedHat, beat as f64 * 2.0 + 1.0, 1.0),
                ],
                false,
            );
        }
        trend.reset_for(TimingTrendBoundary::AttemptComplete);
        let outgoing = trend.completed_context().expect("outgoing context");
        assert_eq!(outgoing.snapshot.voice_sample_count(TimingVoice::Kick), 8);
        assert_eq!(outgoing.snapshot.voice_sample_count(TimingVoice::HiHat), 8);
        assert!(outgoing.snapshot.voice_bias(TimingVoice::Kick) < -20.0);
        assert!(outgoing.snapshot.voice_bias(TimingVoice::HiHat).abs() < 5.0);

        // Exactly the production handoff/settlement order: AttemptStart clears
        // the live handle, while the retained ledger still owns the snapshot.
        let retained_ledger_timing = outgoing;
        trend.reset_for(TimingTrendBoundary::AttemptStart);
        assert_eq!(trend.completed_context(), None);
        trend.observe_update(&[confirmed(Instrument::Snare, 0.0, 25.0)], false);
        let claimed = retained_ledger_timing;
        assert_eq!(claimed, outgoing);

        let boundary = CompletedBoundaryClaim::default();
        let mut launches = 0;
        for _ in 0..2 {
            boundary.run_once(Some(claimed), |context| {
                let context = context.expect("voice advice must survive the drain");
                assert!(context.snapshot.voice_bias(TimingVoice::Kick) < -20.0);
                assert_eq!(context.snapshot.voice_sample_count(TimingVoice::Snare), 0);
                launches += 1;
            });
        }
        assert_eq!(launches, 1, "duplicate settle must not relaunch");
    }

    #[test]
    fn production_boundary_dispatch_launches_only_once_for_duplicate_callbacks() {
        let claim = CompletedBoundaryClaim::default();
        let mut launches = 0;
        for _ in 0..2 {
            claim.run_once(
                Some(CompletedTimingTrend {
                    boundary_id: 17,
                    ..CompletedTimingTrend::default()
                }),
                |_| {
                    launches += 1;
                },
            );
        }
        assert_eq!(launches, 1);
        claim.run_once(
            Some(CompletedTimingTrend {
                boundary_id: 18,
                ..CompletedTimingTrend::default()
            }),
            |_| launches += 1,
        );
        assert_eq!(launches, 2, "the next settled pass remains eligible");
    }
}
