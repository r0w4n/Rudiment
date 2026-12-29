use js_sys::{Array, Date, Function, Promise, Uint8Array};
use leptos::prelude::*;
use lucide_leptos::{
    ChartGantt, ChartNoAxesCombined, ListMusic, Pause, Pencil, Play, Plus, RotateCcw,
    Settings as SettingsIcon, Star, TrendingUp, UserRound, X,
};
#[cfg(test)]
use rudiment_core::learning::{
    BarRange, MetronomeRequest, ReassessmentVerdict, TrialAcceptanceCriteria, TrialEvent,
    TrialRestoration, baseline_accuracy_pct,
};
use rudiment_core::learning::{
    CanonicalWindows, ClickAudibility, CoachSpeedCheck, CoachSpeedOfferKind, DecisionGuidance,
    DiagnosisChoice, DiagnosisOutcome, DiagnosisPolicy, DiagnosisPolicyConfig, DiagnosisPreference,
    DiagnosisRecommendation, ExplanationCode, LearningState, MetronomeSupport, NoteTimingOutcome,
    PracticeConditions, PracticeMode, RepeatedTimingTarget, TrialSession, TrialStage, bar_patterns,
    instrument_label, placement_word, times_word,
};
use rudiment_core::practice::{
    BarSelection, BarSequence, BeatPattern, BeatState, ClickMix, CountIn, ExecutionCompletion,
    ExecutionStart, GapCycle, Repetition, ScoringHit, Subdivision, Tempo, beats_per_bar,
    carry_after_retry, chunk_completed_bars, exercise_beats, expanded_sequence_hits,
    expanded_sequence_scoring_hits, expanded_sequence_tempo_map, legacy_selected_bars,
    repeat_bar_segment, retime_tempo_map, scaled_sequence_tempo_map, scaled_tempo_map,
    scoring_hits_in_bar, total_bars,
};
#[cfg(test)]
use rudiment_core::practice::{
    TEMPO_MAX_BPM as TEMPO_MAX, TEMPO_MIN_BPM as TEMPO_MIN, hits_in_bar,
};
use rudiment_core::precision::{PrecisionState, PrecisionTracker, context_cap_ms};
#[cfg(test)]
use rudiment_core::score_session_with_tempo_map;
use rudiment_core::timing_cue::TimingCue;
use rudiment_core::{
    Articulation, DEFAULT_GOOD_MS, DEFAULT_MATCH_MS, DEFAULT_PERFECT_MS, DeliveryOutcome, Exercise,
    IncrementalScorer, InputSource, Instrument, MAX_MIDI_FILE_BYTES, MidiBinding, ObservedHit,
    SCORING_VERSION, ScoringConfig, SessionSummary, classify_midi, elapsed_ms_at_beat, paradiddle,
    parse_midi,
};
#[cfg(test)]
use rudiment_core::{ExpectedHit, Judgement, ScoringFeedback, TempoChange};
#[cfg(test)]
use rudiment_core::{HitResult, performance_rating};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    collections::{HashSet, VecDeque},
    rc::Rc,
    sync::Arc,
};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};

mod calibration;
mod catalogue;
mod coach_advance;
mod coach_clue;
mod coach_followup;
mod coach_lesson;
mod coach_observation;
mod coach_plan;
mod coach_preview;
mod coach_prompts;
mod coach_run;
mod coach_session;
mod coach_status;
mod coach_trend;
mod coach_trial;
mod coach_ui;
mod diagnostics;
mod dynamics_feedback;
mod execution;
/// Learning Paths domain/data layer (issue 165): pure path definitions and
/// selectors over the canonical built-in catalogue and saved performance
/// history. Stage 2 (navigation UI) will consume its public selectors, so the
/// domain surface is deliberately dormant (unused) until that stage lands.
#[allow(dead_code)]
mod learning_paths;
mod library_filters;
mod library_ui;
mod live_feedback;
mod midi;
mod pathway_advance;
mod pathway_ui;
mod presentation;
mod progress;
mod records;
mod settings;
#[allow(dead_code)]
mod stage_programme;
mod startup_session;
mod tempo_controls;
mod warm_up;

// Crate-root aliases for the extracted modules. Existing paths such as
// `crate::Difficulty` (learning paths, warm-up) and `crate::Favourites`
// (warm-up) keep resolving, and sibling modules reach catalogue metadata
// through these aliases rather than depending on each other directly.
use calibration::{
    CAL_BEAT_MS, CAL_COUNT_IN_BEATS, CAL_MEASURED_BEATS, CAL_PRACTICE_BEATS,
    CAL_WINDOW_CLOSE_MARGIN_MS, CAL_WINDOW_MS, CalibrationHit, CalibrationOutcome,
    CalibrationSection, CalibrationSession, CalibrationStage, CalibrationTimer,
    clear_calibration_timers, measured_cue_ordinal, schedule_calibration_timer,
};
#[cfg(test)]
use catalogue::builtin_count;
use catalogue::{
    BuiltinRudiment, Difficulty, browsable_builtin_catalogue, browsable_builtin_count,
    builtin_catalogue, canonical_library_exercise, library_display_order, parse_difficulty_label,
};
use coach_advance::{AdaptiveAdvanceInputs, build_adaptive_advance};
#[cfg(test)]
use coach_observation::diagnosis_bar_observations;
#[cfg(test)]
use coach_observation::diagnosis_note_timing;
use coach_observation::{
    AttemptClick, ContinuousRepetitionDiagnosis, DiagnosisPromptSignals,
    RepetitionDiagnosisContext, diagnosis_metronome_support, diagnosis_observation,
    diagnosis_prompt_suppressed, record_repetition_summaries,
};
#[cfg(test)]
use coach_observation::{diagnosis_prompt_key, diagnosis_recommendation_identity};
use coach_plan::CoachPlan;
use coach_preview::{
    coach_preview_code, coach_preview_fallback_status, coach_preview_recovery, coach_preview_status,
};
use coach_run::{
    TrialAdvanceInputs, TrialBeginInputs, TrialObserverInputs, build_trial_advance,
    build_trial_begin, build_trial_observer,
};
use coach_session::AdaptiveSession;
#[cfg(test)]
use coach_session::{PlaceholderChanges, adaptive_count_in_bars, placeholder_matches_decision};
use coach_status::AdaptiveStatus;
use coach_trend::{TimingTrendBoundary, TimingTrendHandle};
#[cfg(test)]
use coach_trial::{TrialBoundaryAction, trial_boundary_action};
use coach_trial::{
    TrialPrompt, discard_trial_for_exercise_reset, resolve_practice_tolerance,
    restore_trial_settings, trial_continues_after_attempt,
};
#[cfg(test)]
use diagnostics::format_stamp_audit_line;
#[cfg(test)]
use diagnostics::{
    DIAGNOSTICS_RING_LEN, FOREIGN_STAMP_DOMAIN_MS, StampDomain, diagnostics_entries_from_ring,
    stamp_audit_summary, wrapper_stamp_domain,
};
use diagnostics::{
    DeliveryNote, DiagnosticEntry, DiagnosticSample, DiagnosticsSnapshot, StampAuditSummary,
    publish_diagnostics, publish_ring_snapshot, push_diagnostic_sample,
};
#[cfg(test)]
use execution::{
    LiveTimingContext, bar_attempt_is_good, combined_summaries, include_failed_repeat_attempts,
    live_judgement_for_hit,
};
use execution::{
    RepeatAttemptAggregate, confirmed_attempt_is_good, count_in_hit_is_scorable,
    count_in_origin_shift, first_two_note_missed, frame_origin_ms, rebase_hits_for_resume,
    resumable_origin, retained_owns_boundary_hit, session_start_ms_at_beat,
    validated_handoff_start,
};
use library_filters::{
    Favourites, LIBRARY_INSTRUMENTS, LIBRARY_SOURCES, LIBRARY_TECHNIQUES, LIBRARY_TYPES,
    LibraryFilters, SavedLibraryFilters, builtin_instruments, builtin_type, persist_favourites,
    sanitise_library_facet,
};
use library_ui::LibraryBindings;
use live_feedback::{
    FeedbackPresenter, GapFeedbackContext, LiveJudgement, live_feedback_from_scoring,
    project_live_for_display,
};
#[cfg(test)]
use live_feedback::{merge_live_feedback, remove_drained_events};
#[cfg(test)]
use midi::ReferenceDrumNote;
use midi::{
    MidiConfigSection, MidiEnvelope, MidiPort, articulation_key, default_midi_bindings,
    input_setup_revision, instrument_key, learned_articulation, midi_learn_disarmed_by_close,
    reference_drum_notes,
};
use pathway_ui::restore_learning_paths_focus;
use presentation::{metronome_indicator_groups, presentation_exercise};
#[cfg(test)]
use progress::{
    BestAchievement, CANONICAL_PARADIDDLE_HASH, LEGACY_PARADIDDLE_HASH, is_white_mastery,
    progress_sessions, timing_hit_counts,
};
use progress::{
    achievement_copy, best_achievement, display_score, exercise_hash_matches, format_practice_time,
    is_new_high_score, percentage, progress_chart_points, progress_entries, timing_diagnostic,
    warm_up_comparison, warm_up_progress_entries,
};
#[cfg(test)]
use records::SessionAggregates;
use records::{
    HistoryImportSummary, SavedMidiImport, SavedMidiProfile, SessionRecord, WarmUpSessionRecord,
    js_error_message, reload_history,
};
use settings::{
    ProfilePrompt, ProfileRegistry, Settings, persist_settings, recover_settings, settings_json,
};
use tempo_controls::{MetronomeSettings, default_tempo_of};

type FrameCallback = Closure<dyn FnMut(f64, f64, f64, f64)>;
type DoneCallback = Closure<dyn FnMut()>;
type CallbackSlot<T> = Rc<RefCell<Option<T>>>;
type LaunchRun = Rc<dyn Fn(f64, f64, bool, bool)>;
type LaunchSlot = Rc<RefCell<Option<LaunchRun>>>;
type StartRun = Rc<dyn Fn(ExecutionStart)>;
type StartSlot = CallbackSlot<StartRun>;
/// Adaptive advance: consumes one completed attempt; the flag reports that a
/// seamless placeholder successor is already running (issue 158 drain path).
type AdaptiveAdvance = Rc<dyn Fn(SessionSummary, bool, Option<coach_trend::CompletedTimingTrend>)>;
type AdvanceSlot = Rc<RefCell<Option<AdaptiveAdvance>>>;
/// Starts the existing focused-practice cycle for one surfaced
/// recommendation. It is filled once the shared execution start exists.
type TrialBegin = Rc<dyn Fn(DiagnosisRecommendation)>;
/// A previous adaptive attempt's scoring ledger retained across the seamless
/// handoff (issue 158): its results are not complete at the handoff, so it
/// keeps event ownership through the boundary and drains on the successor's
/// transport frames. `origin_ms` is the retained attempt's scoring origin.
struct DrainLedger {
    scorer: IncrementalScorer,
    origin_ms: f64,
    sequence: Arc<BarSequence>,
    last_revision: Cell<u64>,
    /// Musical completion of the attempt that owns this ledger. Scoring may
    /// settle after this boundary; the decision waits for both.
    completion: ExecutionCompletion,
    /// The outgoing attempt's completed trend travels with its scorer until
    /// that scorer settles, even if a seamless successor starts meanwhile.
    completed_timing: Option<coach_trend::CompletedTimingTrend>,
    /// Metronome conditions the owning attempt launched with. The successor may
    /// already play different support, so the drain must not borrow its state.
    metronome: AttemptClick,
    /// Setup evidence belongs to this scorer until settlement. A setup change
    /// while it drains contaminates it independently of the successor.
    input_setup_evidence: coach_run::InputSetupEvidence,
    /// The owning attempt's frozen gap classification context (D5). Drained
    /// tail feedback is classified by the attempt that scheduled it, never
    /// by the successor.
    gap: GapFeedbackContext,
    /// Event ids of the judgements this ledger merged into the running
    /// successor's projection while it drained (issue 278 A). They are the
    /// outgoing attempt's settled tail feedback; once its summary is
    /// complete they are erased so they cannot persist as stale feedback
    /// into the repeated attempt.
    settled_event_ids: Vec<String>,
}
type DrainSlot = Rc<RefCell<Option<DrainLedger>>>;

fn invalidate_input_setup(active: RwSignal<coach_run::InputSetupEvidence>, drain: &DrainSlot) {
    let mut current = active.get_untracked();
    {
        let mut slot = drain.borrow_mut();
        coach_run::invalidate_input_setup_ledgers(
            &mut current,
            slot.as_mut().map(|ledger| &mut ledger.input_setup_evidence),
        );
    }
    active.set(current);
}
/// A decided attempt whose launch was deferred to the running placeholder's
/// own boundary handoff (issue 158): adopting there keeps consecutive
/// downbeats gap-free and applies the decision at a clean musical boundary.
/// Keep the decided tempo and scope with the launch so the displayed controls
/// describe the audible filler until its boundary.
struct PendingAdaptiveLaunch {
    /// Explicit preparation/continuation choice for the deferred attempt.
    start: ExecutionStart,
    bpm: Tempo,
    bars: Vec<usize>,
}
type PendingLaunchSlot = Rc<RefCell<Option<PendingAdaptiveLaunch>>>;

thread_local! {
    static ADAPTIVE_SAVE: RefCell<Option<Rc<dyn Fn()>>> = RefCell::new(None);
    /// Component-scoped adaptive-precision tracker handle for closures that
    /// cannot capture an `Rc` without losing `FnMut` (issue 209).
    static PRECISION_RESET: RefCell<Option<Rc<RefCell<PrecisionTracker>>>> =
        const { RefCell::new(None) };
}

fn save_adaptive_settings() {
    if let Some(save) = ADAPTIVE_SAVE.with(|cell| cell.borrow().clone()) {
        save();
    }
}
type HitInput = Rc<dyn Fn(f64, Instrument, Articulation, u8, InputSource, Option<u8>, Option<u8>)>;
type MidiFileCallback = Closure<dyn FnMut(Uint8Array, String, String, JsValue, String)>;

const CONTINUOUS_LOOP_CHUNK: u8 = 240;

const RESULT_DISMISS_GRACE_MS: f64 = 500.0;
/// Issue 393: two activations of Reset within this window are one deliberate
/// double gesture (restoring the loaded exercise's defaults) rather than two
/// independent restarts. The first activation is deferred until the window
/// expires so a double gesture never starts playback in between.
const RESTART_DOUBLE_ACTIVATION_MS: i32 = 400;

fn auto_reset_toggle_available(phase: &str, adaptive_session_active: bool) -> bool {
    !adaptive_session_active && matches!(phase, "idle" | "complete")
}

/// The monotonic deadline after which a drum hit may dismiss a freshly opened
/// result modal. The grace keeps the hit that completed the run from being
/// read as a dismissal of its own result.
fn result_dismiss_deadline() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| performance.now() + RESULT_DISMISS_GRACE_MS)
        .unwrap_or(Date::now() + RESULT_DISMISS_GRACE_MS)
}
const SCORING_DELIVERY_GRACE_MS: f64 = 32.0;
const SCORING_TAIL_MS: f64 = 2.0 * DEFAULT_MATCH_MS + SCORING_DELIVERY_GRACE_MS + 2.0;
const LIVE_UNMATCHED_FEEDBACK_LIMIT: usize = 256;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
enum AppMode {
    #[default]
    Practice,
    Performance,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
enum RepeatTolerance {
    Relaxed,
    #[default]
    Standard,
    Strict,
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = rudiment, js_name = ensureAudio)]
    fn ensure_audio() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = previewClick)]
    fn preview_click(timbre: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = playDrum)]
    fn play_drum(instrument: &str, articulation: &str, velocity: u8) -> bool;
    #[wasm_bindgen(js_namespace = rudiment, js_name = setVolumes)]
    fn set_volumes(snare: f64, click: f64);
    /// Apply the per-role click levels to the running scheduler (D3).
    #[wasm_bindgen(js_namespace = rudiment, js_name = setClickMix)]
    fn set_click_mix(accent: f64, main: f64, s1: f64, s2: f64, s3: f64, s4: f64, s5: f64);
    /// Apply the per-main-beat accent/mute pattern to the scheduler (D4).
    #[wasm_bindgen(js_namespace = rudiment, js_name = setBeatPattern)]
    fn set_beat_pattern(codes: &str);
    #[wasm_bindgen(js_namespace = rudiment, js_name = startAudio)]
    fn start_audio(
        options: JsValue,
        frame: &Function,
        done: &Function,
        handoff: &Function,
    ) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = setAudioTempo)]
    fn set_audio_tempo(bpm: f64) -> bool;
    #[wasm_bindgen(js_namespace = rudiment, js_name = stopAudio)]
    fn stop_audio();
    // Pause teardown: like stopAudio, but the bridge keeps the metronome's
    // visual beat position frozen instead of clearing the beat indicator.
    #[wasm_bindgen(js_namespace = rudiment, js_name = pauseAudio)]
    fn pause_audio();
    #[wasm_bindgen(js_namespace = rudiment, js_name = currentAudioBeat)]
    fn current_audio_beat() -> f64;
    #[wasm_bindgen(js_namespace = rudiment, js_name = settledAudioBeat)]
    fn settled_audio_beat() -> f64;
    #[wasm_bindgen(js_namespace = rudiment, js_name = audioOutputRunning)]
    fn audio_output_running() -> bool;
    #[wasm_bindgen(js_namespace = rudiment, js_name = bindPresentationSnapshot)]
    fn bind_presentation_snapshot(callback: &Function);
    #[wasm_bindgen(js_namespace = rudiment, js_name = unbindPresentation)]
    fn unbind_presentation();
    #[wasm_bindgen(js_namespace = rudiment, js_name = presentationActive)]
    fn presentation_active() -> bool;
    #[wasm_bindgen(js_namespace = rudiment, js_name = presentationExerciseChanged)]
    fn presentation_exercise_changed();
    #[wasm_bindgen(js_namespace = rudiment, js_name = presentationConfiguration)]
    fn presentation_configuration(value: JsValue);
    #[wasm_bindgen(js_namespace = rudiment, js_name = presentationJudgements)]
    fn presentation_judgements(value: JsValue);
    #[wasm_bindgen(js_namespace = rudiment, js_name = savedHighwayMode)]
    fn saved_highway_mode() -> bool;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveHighwayMode)]
    fn save_highway_mode(selected: bool);
    #[wasm_bindgen(js_namespace = rudiment, js_name = setHighwayMode)]
    fn set_highway_mode(selected: bool);
    #[wasm_bindgen(js_namespace = rudiment, js_name = savedNotationTheme)]
    fn saved_notation_theme() -> bool;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveNotationTheme)]
    fn save_notation_theme(dark: bool);
    #[wasm_bindgen(js_namespace = rudiment, js_name = savedOnboardingSkip)]
    fn saved_onboarding_skip() -> bool;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveOnboardingSkip)]
    fn save_onboarding_skip(skip: bool);
    #[wasm_bindgen(js_namespace = rudiment, js_name = savedLibraryFilters)]
    fn saved_library_filters() -> JsValue;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveLibraryFilters)]
    fn save_library_filters(value: JsValue);
    #[wasm_bindgen(js_namespace = rudiment, js_name = configuredMidiInputId)]
    fn configured_midi_input_id() -> Option<String>;
    #[wasm_bindgen(js_namespace = rudiment, js_name = selectedMidiInputId)]
    fn selected_midi_input_id() -> Option<String>;
    #[wasm_bindgen(js_namespace = rudiment, js_name = startCalibration)]
    fn start_calibration() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = stopCalibration)]
    fn stop_calibration();
    #[wasm_bindgen(js_namespace = rudiment, js_name = renderScore)]
    fn render_score(exercise: JsValue);
    #[wasm_bindgen(js_namespace = rudiment, js_name = setSelectedBars)]
    fn set_selected_bars(bars: JsValue);
    #[wasm_bindgen(js_namespace = rudiment, js_name = setAdaptiveFocusBar)]
    fn set_adaptive_focus_bar(bar: JsValue);
    #[wasm_bindgen(js_namespace = rudiment, js_name = setRepeatedTarget)]
    fn set_repeated_target(target: JsValue);
    #[wasm_bindgen(js_namespace = rudiment, js_name = bindScoreSelection)]
    fn bind_score_selection(callback: &Function);
    #[wasm_bindgen(js_namespace = rudiment, js_name = scrollScoreToBeat)]
    fn scroll_score_to_beat(beat: f64);
    #[wasm_bindgen(js_namespace = rudiment, js_name = queueScoreFeedback)]
    fn queue_score_feedback(judgements: JsValue);
    #[wasm_bindgen(js_namespace = rudiment, js_name = flushScoreFeedback)]
    fn flush_score_feedback();
    #[wasm_bindgen(js_namespace = rudiment, js_name = clearScoreFeedback)]
    fn clear_score_feedback();
    #[wasm_bindgen(js_namespace = rudiment, js_name = clearScoreFeedbackPreserveViewport)]
    fn clear_score_feedback_preserve_viewport();
    #[wasm_bindgen(js_namespace = rudiment, js_name = connectMidi)]
    fn connect_midi(callback: &Function) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = autoConnectMidi)]
    fn auto_connect_midi(callback: &Function) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = selectMidi)]
    fn select_midi(id: &str);
    #[wasm_bindgen(js_namespace = rudiment, js_name = chooseMidi)]
    fn choose_midi(callback: &Function, max_file_bytes: usize);
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadBundled)]
    fn load_bundled(url: &str, callback: &Function, save_to_library: bool, display_name: &str);
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadBundledFromLibrary)]
    fn load_bundled_from_library(url: &str, display_name: &str, builtin_id: &str);
    #[wasm_bindgen(js_namespace = rudiment, js_name = cancelExerciseLoad)]
    fn cancel_exercise_load();
    #[wasm_bindgen(js_namespace = rudiment, js_name = fetchBundledMidi)]
    fn fetch_bundled_midi(url: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = bindDrop)]
    fn bind_drop(callback: &Function, max_file_bytes: usize);
    #[wasm_bindgen(js_namespace = rudiment, js_name = trapDialogTab)]
    fn trap_dialog_tab(event: &web_sys::KeyboardEvent, selector: &str);
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveSession)]
    fn save_session(value: JsValue) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveWarmUpSession)]
    fn save_warm_up_session(value: JsValue) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadWarmUpSessions)]
    fn load_warm_up_sessions() -> Promise;
    // Issue 380 revision: startup pages through the sessions store so a legacy
    // record's inline detail is materialised one page at a time, never all at
    // once. `after` is the last key of the previous page (exclusive).
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadSessionPage)]
    fn load_session_page(after: Option<String>, limit: usize) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadSessionDetail)]
    fn load_session_detail(id: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = clearHistory)]
    fn clear_history() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = setPracticeActive)]
    fn set_practice_active(active: bool);
    // Issue 244: the bridge keeps the screen awake via the Screen Wake Lock
    // API while the exercise view is open; unsupported or denied locks are
    // handled there without affecting practice.
    #[wasm_bindgen(js_namespace = rudiment, js_name = setWakeLockActive)]
    fn set_wake_lock_active(exercise_open: bool);
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadPracticeTime)]
    fn load_practice_time() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = exportHistory)]
    fn export_history() -> Promise;
    // Issue 463: merge a validated JSON export into this player's history.
    // Resolves to null when the file picker is cancelled.
    #[wasm_bindgen(js_namespace = rudiment, js_name = importHistory)]
    fn import_history() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveSettings)]
    fn save_settings(value: JsValue) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadSettings)]
    fn load_settings() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveProfile)]
    fn save_profile(value: JsValue) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadProfiles)]
    fn load_profiles() -> Promise;
    // Issue 391: local player profiles. Personal data lives in the selected
    // profile's own store; MIDI configuration stays installation-wide.
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadProfileRegistry)]
    fn load_profile_registry() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = selectProfile)]
    fn select_profile(id: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = enableMultiUser)]
    fn enable_multi_user(name: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = addProfile)]
    fn add_profile(name: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = renameProfile)]
    fn rename_profile(id: &str, name: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = deleteProfile)]
    fn delete_profile(id: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = resetLocalSetup)]
    fn reset_local_setup() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = setDiagnostic)]
    fn set_diagnostic(name: &str, value: bool);
    #[wasm_bindgen(js_namespace = rudiment, js_name = diagnosticsSnapshot)]
    fn diagnostics_snapshot() -> JsValue;
    #[wasm_bindgen(js_namespace = rudiment, js_name = bridgeBuild)]
    fn bridge_build() -> String;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveImport)]
    fn save_import(hash: &str, name: &str, bytes: &Uint8Array, metadata: JsValue) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadImports)]
    fn load_imports() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadImport)]
    fn load_import(hash: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = deleteImport)]
    fn delete_import(hash: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadSavedImport)]
    fn load_saved_import(hash: &str) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveLastImport)]
    fn save_last_import(hash: JsValue) -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadFavourites)]
    fn load_favourites() -> Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveFavourites)]
    fn save_favourites(value: JsValue) -> Promise;
}

/// User-configurable Coach behaviour, persisted with the other settings.
///
/// Every field defaults when older persisted settings lack it, so saved
/// configurations from the previous algorithm keep loading. Values are
/// clamped by [`AdaptiveSettings::normalized`] before a session uses them.
/// Prior player context saved when accepting C09 Build speed, restored when
/// the speed check is cancelled.
#[derive(Clone, Debug, PartialEq)]
struct SpeedPriorContext {
    bpm: f64,
    selected_bars: Vec<usize>,
    loops: u8,
    tolerance: f64,
    metronome: bool,
    subdivision: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AdaptiveSettings {
    /// Lowest tempo the session may reach through slowdowns.
    min_bpm: f64,
    /// Highest tempo the next speed block may use.
    max_bpm: f64,
    /// Tempo added when a clean check offers a faster block.
    tempo_increase_bpm: f64,
    /// Consecutive eligible difficult passes needed to recommend slowing.
    failures_before_slowdown: u32,
    /// Tempo removed when Coach offers a slower block.
    slowdown_bpm: f64,
}

impl Default for AdaptiveSettings {
    fn default() -> Self {
        Self {
            min_bpm: 30.0,
            max_bpm: 250.0,
            tempo_increase_bpm: 10.0,
            failures_before_slowdown: 3,
            slowdown_bpm: 5.0,
        }
    }
}

impl AdaptiveSettings {
    /// Clamp every field to its documented range.
    fn normalized(self) -> Self {
        Self {
            min_bpm: self.min_bpm.clamp(10.0, 200.0),
            max_bpm: self.max_bpm.clamp(50.0, 300.0),
            tempo_increase_bpm: self.tempo_increase_bpm.clamp(1.0, 20.0),
            failures_before_slowdown: self.failures_before_slowdown.clamp(1, 10),
            slowdown_bpm: self.slowdown_bpm.clamp(1.0, 30.0),
        }
    }
}

/// Presentation phase for a Coach decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AdaptivePhase {
    Inactive,
    Finished,
    Assessment,
    BarPractice,
    Consolidation,
    Acceleration,
    Deceleration,
    Reassessment,
    Diagnostic,
}

/// The concrete action the playback layer takes at an attempt boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AdaptiveAction {
    Start,
    Repeat,
    Finish,
    ReduceTempo,
    AdvanceBar,
    BeginConsolidation,
    BeginReassessment,
    IncreaseTempo,
    BeginDiagnostic,
}

/// A completed attempt presented to the Coach session.
#[derive(Debug, Clone)]
struct AdaptiveAttempt {
    summary: SessionSummary,
    /// The concrete bars that were played for this attempt, in score order.
    performed_bars: Vec<usize>,
}

/// The next Coach step. Playback applies this only at an attempt boundary.
#[derive(Debug, Clone, PartialEq)]
struct AdaptiveDecision {
    phase: AdaptivePhase,
    action: AdaptiveAction,
    bpm: f64,
    bars: Vec<usize>,
    explanation: String,
    /// Typed policy explanation code (#771). `Some(Complete)` marks a
    /// successful conclusion such as a held speed check, which earns its tempo.
    explanation_code: Option<ExplanationCode>,
    /// Structured facts and the single next action from the learning policy.
    guidance: Option<DecisionGuidance>,
    /// Accuracy of the just-completed whole-selection attempt, if any.
    attempt_accuracy: Option<f64>,
    /// Tempo the just-completed attempt was performed at.
    attempt_bpm: f64,
    /// Improvement in percentage points versus a comparable attempt.
    improvement_points: Option<f64>,
    /// Accuracy of the diagnostic baseline when this concludes a diagnostic.
    baseline_accuracy: Option<f64>,
}

/// The brief centrally positioned phase announcement shown during the
/// count-in before the upcoming adaptive attempt (issue 208). It carries the
/// completed attempt's accuracy and tempo, the upcoming phase and tempo, and
/// a comparable improvement when one exists — factual data only, no praise.
#[derive(Debug, Clone, PartialEq)]
struct AdaptiveSplash {
    heading: String,
    detail: String,
}

fn performance_now_ms() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| performance.now())
        .unwrap_or(0.0)
}

/// Issue 764: synchronous startup hint from the boot mirror that storage.mjs
/// keeps in localStorage. Multi-player startup waits for MIDI resolution even
/// when a player is already active, so an unconfigured shared device cannot
/// briefly reveal that player's workspace before setup is selected.
fn mirrored_multi_player_startup() -> bool {
    let Some(raw) = browser_storage_get("localStorage", "rudiment-profiles") else {
        return false;
    };
    let Some(mirror) = js_sys::JSON::parse(&raw)
        .ok()
        .and_then(|value| serde_wasm_bindgen::from_value::<ProfileRegistry>(value).ok())
    else {
        return false;
    };
    if !mirror.multi_user || mirror.profiles.len() <= 1 {
        return false;
    }
    true
}

fn browser_storage_get(storage_name: &str, key: &str) -> Option<String> {
    let window = web_sys::window()?;
    let storage = js_sys::Reflect::get(&window, &JsValue::from_str(storage_name)).ok()?;
    if !storage.is_object() {
        return None;
    }
    let get_item = js_sys::Reflect::get(&storage, &JsValue::from_str("getItem"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    get_item
        .call1(&storage, &JsValue::from_str(key))
        .ok()?
        .as_string()
}

fn json_compatible<T: Serialize>(value: &T) -> Result<JsValue, serde_wasm_bindgen::Error> {
    value.serialize(&serde_wasm_bindgen::Serializer::json_compatible())
}

/// The repeated timing target's accessible instruction, identical to the
/// sentence the boundary guidance renders for it (C05b4, #680). Notation
/// reads this string verbatim, so the marked note and the announced target
/// can never disagree.
fn repeated_target_sentence(target: RepeatedTimingTarget, metronome: MetronomeSupport) -> String {
    if target.direction == NoteTimingOutcome::Missed {
        format!(
            "Bar {}: The {} on beat {} was missed {}. Play it on beat {}.",
            target.bar + 1,
            instrument_label(target.instrument),
            target.beat_label(),
            times_word(target.observed_count),
            target.beat_label(),
        )
    } else {
        format!(
            "Bar {}: The {} on beat {} landed {} {}. Place it with the {}.",
            target.bar + 1,
            instrument_label(target.instrument),
            target.beat_label(),
            target.direction.direction_word(),
            times_word(target.observed_count),
            placement_word(metronome),
        )
    }
}

fn restore_stats_focus() {
    if let Some(button) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("stats-trigger"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

fn focus_stats_close() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("stats-close"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

fn restore_settings_focus() {
    if let Some(button) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("settings-trigger"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

fn restore_restart_focus() {
    if let Some(button) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("restart-button"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

fn focus_settings_close() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("settings-close"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

/// Restore Settings focus after the workspace leaves its inert state; focusing
/// while the setup page is still open would target an inert subtree and fail.
fn restore_settings_focus_deferred() {
    let callback = Closure::once_into_js(restore_settings_focus);
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

/// Moving from the Settings drawer to the setup page drops focus from the
/// clicked control, so place it on the setup heading once the page is shown.
fn focus_onboarding_heading() {
    let callback = Closure::once_into_js(|| {
        if let Some(heading) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("onboarding-title"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = heading.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

fn restore_result_focus() {
    if let Some(button) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.query_selector(".start-button").ok().flatten())
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

fn focus_result_close() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("result-modal-close"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContextPopup {
    Bars,
    Metronome,
    Loops,
}

fn focus_popup_trigger(popup: ContextPopup) {
    let id = match popup {
        ContextPopup::Bars => "bar-selection-trigger",
        ContextPopup::Metronome => "visual-metronome",
        ContextPopup::Loops => "loop-control-trigger",
    };
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(id))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = element.focus();
    }
}

fn keyboard_targets_control(event: &web_sys::KeyboardEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
        .and_then(|element| element.closest("button, summary, a[href]").ok().flatten())
        .is_some()
}

// Keyboard demo kit: every kit element has a shortcut. `j` keeps its
// established snare role; the rest use letter mnemonics and follow the drum
// kit's physical layout — T/Y/U sit left to right like high/mid/floor toms
// descending in pitch. `r`, Space and dialog-local shortcuts stay reserved,
// and a held key never repeats (the handler ignores synthetic key repeats).
// A keyboard strike is scored at the time the key event happened, not at the
// time this busy main thread got to its handler (issue 769). Browsers report
// `KeyboardEvent.timeStamp` on the same high-resolution timeline as
// `performance.now()`. Stamps from another domain (an epoch timestamp, or a
// future value from a skewed clock) cannot be compared with the transport, so
// receipt time is used instead. Keyboard-tap calibration reads the same value
// through the hit path, so both conventions stay identical.
fn keyboard_event_time_ms(stamp: f64, receipt_ms: f64) -> f64 {
    if stamp.is_finite() && stamp > 0.0 && stamp <= receipt_ms + 1.0 {
        stamp
    } else {
        receipt_ms
    }
}

fn keyboard_drum_binding(key: &str) -> Option<(Instrument, Articulation)> {
    match key {
        "k" => Some((Instrument::Kick, Articulation::Center)),
        "j" => Some((Instrument::Snare, Articulation::Center)),
        "h" => Some((Instrument::ClosedHat, Articulation::Closed)),
        "o" => Some((Instrument::OpenHat, Articulation::Open)),
        "n" => Some((Instrument::PedalHat, Articulation::Pedal)),
        "t" => Some((Instrument::Tom1, Articulation::Unspecified)),
        "y" => Some((Instrument::Tom2, Articulation::Unspecified)),
        "u" => Some((Instrument::Tom3, Articulation::Unspecified)),
        "p" => Some((Instrument::Ride, Articulation::Unspecified)),
        "c" => Some((Instrument::Crash, Articulation::Unspecified)),
        _ => None,
    }
}

// Library search and filter controls accept free typing, so dialog-level
// shortcuts (j/r/space) must not swallow their keystrokes.
fn keyboard_targets_form_field(event: &web_sys::KeyboardEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
        .and_then(|element| element.closest("input, select, textarea").ok().flatten())
        .is_some()
}

fn dismiss_result(
    result_modal_open: RwSignal<bool>,
    result_dismiss_after_ms: RwSignal<f64>,
    historical_result: RwSignal<Option<SessionRecord>>,
    stats_open: RwSignal<bool>,
    cancel_path_advance: &Rc<dyn Fn()>,
) {
    // Issue 181: any dismissal also disarms a pending automatic pathway
    // advancement; a countdown must never load an exercise behind the
    // player's back after the results modal has gone.
    cancel_path_advance();
    result_modal_open.set(false);
    result_dismiss_after_ms.set(f64::INFINITY);
    if historical_result.get_untracked().is_some() {
        historical_result.set(None);
        stats_open.set(true);
        focus_stats_close();
    } else {
        // The completed attempt's note feedback stays on the score so the
        // player can review it while idle. The next performance start clears
        // it before collecting the new attempt's feedback.
        restore_result_focus();
    }
}

/// Push a click mix to the browser scheduler: one level per click role.
fn apply_click_mix(mix: ClickMix) {
    set_click_mix(
        mix.accent,
        mix.main,
        mix.subdivisions[0],
        mix.subdivisions[1],
        mix.subdivisions[2],
        mix.subdivisions[3],
        mix.subdivisions[4],
    );
}

#[component]
fn App() -> impl IntoView {
    let exercise = RwSignal::new(paradiddle());
    let imported_bytes = RwSignal::new(Vec::<u8>::new());
    let imported_name = RwSignal::new(String::new());
    let saved_imports = RwSignal::new(Vec::<SavedMidiImport>::new());
    let selected_import = RwSignal::new(None::<String>);
    let restoring_import = RwSignal::new(false);
    let phase = RwSignal::new("idle".to_string());
    let bpm = RwSignal::new(60.0);
    // #238: the metronome default tracks the loaded exercise's own tempo
    // (built-in or imported), independent of the current practice tempo.
    let default_bpm = Memo::new(move |_| default_tempo_of(&exercise.get()));
    let count_in = RwSignal::new(1u8);
    let subdivision = RwSignal::new(1u8);
    // The beat-light strip's groups are read by its width variable, its data
    // attribute and its rendered lights; derive them once so they cannot drift.
    let metronome_groups = Memo::new(move |_| {
        metronome_indicator_groups(beats_per_bar(&exercise.get()), subdivision.get())
    });
    // The strip reserves a cell per whole quarter beat regardless of the
    // selected grid, so a fractional bar (3/8, 5/16) cannot move its anchors
    // when the subdivision changes and leaves an empty trailing cell instead.
    let metronome_cells =
        Memo::new(move |_| beats_per_bar(&exercise.get()).ceil().max(1.0) as usize);
    // The pattern editor edits the beats that actually have a light group and
    // therefore a main click; fractional metres (5/16) can reserve a trailing
    // strip cell without a group, which must not become an edit-only beat.
    let metronome_beats = Memo::new(move |_| metronome_groups.get().len().max(1));
    let timbre = RwSignal::new("woodblock".to_string());
    let metronome = RwSignal::new(true);
    let click_volume = RwSignal::new(0.72);
    // D3: per-role click levels. Defaults keep the existing full-level sound.
    let click_mix = RwSignal::new(ClickMix::default());
    // D4: per-main-beat accent/mute pattern; empty = standard.
    let beat_pattern = RwSignal::new(BeatPattern::default());
    // D5: repeating audible/quiet bar cycle for manual practice. Disabled by
    // default; a launch freezes its copy so a mid-run edit applies on the
    // next start, exactly like the count-in.
    let gap_cycle = RwSignal::new(GapCycle::default());
    // The frozen cycle and carried bar origin of the active attempt,
    // mirroring `run_metronome_for_launch`: the hit turn reads them so
    // feedback is classified by the attempt that owns the hit, never by a
    // later launch.
    let active_gap = RwSignal::new(GapFeedbackContext {
        cycle: GapCycle::default(),
        bar_origin: 0,
    });
    let snare_volume = RwSignal::new(0.72);
    let snare_muted = RwSignal::new(false);
    let snare_reference_mode = RwSignal::new("hits".to_string());
    let app_mode = RwSignal::new(AppMode::Practice);
    // PAS04 (and future technique-drill guidance) can run an unscored drill:
    // the transport and notation run normally, but strikes are not scored,
    // no result is shown and no session history is saved.
    let technique_drill = RwSignal::new(false);
    let highway = RwSignal::new(saved_highway_mode());
    let notation_dark = RwSignal::new(saved_notation_theme());
    let loops = RwSignal::new(1u8);
    let repeat_bar_until_good = RwSignal::new(false);
    let repeat_tolerance = RwSignal::new(RepeatTolerance::Standard);
    let selected_bars = RwSignal::new(Vec::<usize>::new());
    let pending_legacy_selection = RwSignal::new(None::<(String, usize, usize)>);
    // Session mode: true while the Adaptive transport toggle selects adaptive
    // training (issue 138). Deliberately not persisted; a legacy saved toggle
    // value is ignored when settings load.
    let adaptive_mode = RwSignal::new(false);
    let adaptive_settings = RwSignal::new(AdaptiveSettings::default());
    let adaptive_session_active = RwSignal::new(false);
    let adaptive_bars = RwSignal::new(None::<Vec<usize>>);
    let adaptive_status = RwSignal::new(None::<AdaptiveStatus>);
    let coach_retry_with_eighth_click = RwSignal::new(false);
    // The brief phase announcement (issue 208), shown only while the
    // configured count-in precedes the upcoming attempt and cleared the
    // moment the transport starts running so it never obscures playing notes
    // or adds playback delay.
    let adaptive_splash = RwSignal::new(None::<AdaptiveSplash>);
    // Diagnostic-only explanation preview (`?coach-preview=<Code>`): it feeds
    // a real policy decision into the ordinary status/splash rendering and is
    // dormant without the parameter. It never touches practice state or saved
    // settings.
    let coach_preview = coach_preview_code()
        .and_then(coach_preview_status)
        .or_else(coach_preview_fallback_status)
        .or_else(coach_preview_recovery);
    let coach_preview_active = coach_preview.is_some();
    // The splash signal is cleared by the ordinary session lifecycle, so the
    // preview keeps its own immutable announcement as a dormant fallback.
    let coach_preview_splash = coach_preview.as_ref().map(AdaptiveSplash::from_status);
    let coach_preview_codes = ExplanationCode::ALL
        .iter()
        .map(|code| code.as_str())
        .chain(std::iter::once(coach_preview::FALLBACK_PREVIEW_NAME))
        .chain(coach_preview::RECOVERY_PREVIEW_NAMES.iter().copied())
        .collect::<Vec<_>>()
        .join(",");
    if let Some(status) = coach_preview {
        adaptive_status.set(Some(status));
    }
    let adaptive_original_bpm = RwSignal::new(60.0);
    let adaptive_original_loops = RwSignal::new(1u8);
    // C09 finite speed check accepted from Build speed, and the prior player
    // context restored when that speed check is cancelled.
    let pending_speed_check: Rc<RefCell<Option<CoachSpeedCheck>>> = Rc::new(RefCell::new(None));
    let speed_prior_context: Rc<RefCell<Option<SpeedPriorContext>>> = Rc::new(RefCell::new(None));
    let adaptive_controller = Rc::new(RefCell::new(None::<AdaptiveSession>));
    // Adaptive precision projection (issue 209): persistent, robust timing
    // capability estimate and practice-only Good tolerance. Canonical scoring
    // is never affected; the tolerance only changes at whole-attempt
    // boundaries and the displayed tolerance is frozen per attempt.
    let precision_tracker = Rc::new(RefCell::new(PrecisionTracker::new()));
    let precision_tolerance = RwSignal::new(DEFAULT_GOOD_MS);
    // #361 observation/diagnosis: bounded evidence plus an independently
    // editable policy. It only produces a dismissible prompt; it never changes
    // tempo, metronome support, precision or the adaptive controller, which
    // stays authoritative.
    let diagnosis_state = Rc::new(RefCell::new(LearningState::new(32)));
    let diagnosis_policy = Rc::new(RefCell::new(
        DiagnosisPolicy::new(DiagnosisPolicyConfig::default())
            .expect("the diagnosis policy defaults are valid"),
    ));
    let diagnosis_attempt = Rc::new(Cell::new(0u64));
    let diagnosis_prompt = RwSignal::new(None::<DiagnosisRecommendation>);
    // Persisted dismissal identity; unchanged evidence never re-prompts.
    let diagnosis_dismissed_key = RwSignal::new(None::<String>);
    // Run-scoped dismissal identity: while a continuous loop keeps producing
    // the same weakness, monotonically growing evidence counts must not
    // re-surface a prompt the learner already dismissed. It is cleared when a
    // new run starts, so a later run can still reconsider changed evidence.
    let diagnosis_run_dismissed = RwSignal::new(None::<String>);
    // #362 focused-repetition trial: one bounded cycle that owns the
    // practice-only tolerance while it runs. `trial_precision_hold` freezes the
    // existing autonomous precision adjustments; the session records the
    // effective tolerance with every attempt and restores the original
    // selection, loops and tolerance on exit.
    let trial_session = Rc::new(RefCell::new(None::<TrialSession>));
    let trial_prompt = RwSignal::new(None::<TrialPrompt>);
    let trial_precision_hold = RwSignal::new(None::<f64>);
    // The trial stage the running seamless placeholder was launched for, so a
    // drained attempt can tell whether that placeholder already is the next
    // pass or must be superseded (competence returning to the full context).
    let trial_placeholder_stage = Rc::new(Cell::new(None::<TrialStage>));
    // A trial stage change decided during a drain is deferred to the running
    // placeholder's own boundary, where the transport can adopt it exactly.
    let trial_pending: Rc<RefCell<Option<ExecutionStart>>> = Rc::new(RefCell::new(None));
    // Local (non-Send) handles for the view closures, following the existing
    // `StoredValue::new_local` pattern for Rc state.
    let diagnosis_policy_view = StoredValue::new_local(diagnosis_policy.clone());
    let diagnosis_state_view = StoredValue::new_local(diagnosis_state.clone());
    let trial_session_view = StoredValue::new_local(trial_session.clone());
    let adaptive_advance_holder: AdvanceSlot = Rc::new(RefCell::new(None));
    // The focused trial's own boundary consumer, kept separate from the
    // adaptive one so only the active owner's decision can run.
    let trial_advance_holder: AdvanceSlot = Rc::new(RefCell::new(None));
    // Retained previous attempt ledger across the adaptive handoff (issue
    // 158); empty whenever no attempt is draining across a boundary.
    let drain_slot: DrainSlot = Rc::new(RefCell::new(None));
    // Deferred changed-attempt launch (issue 158); empty while no decision is
    // waiting for the placeholder successor's boundary.
    let pending_launch: PendingLaunchSlot = Rc::new(RefCell::new(None));
    let pending_launch_for_launch = pending_launch.clone();
    // One-bar filler scope for an assessment attempt's placeholder successor
    // (issue 158): the assessment handoff cannot launch the decided attempt
    // (its results are still incomplete), so it retains the ledger and hands
    // the boundary to a one-bar filler at the current tempo; launch_run
    // consumes this override for that launch only, so the attempt that
    // replaces the filler keeps the decided scope.
    let filler_sequence_slot: Rc<RefCell<Option<Arc<BarSequence>>>> = Rc::new(RefCell::new(None));
    // Whether the running placeholder successor is an assessment filler
    // instead of the decided attempt, so the drained summary's decision
    // always replaces it instead of confirming the filler (issue 158).
    let placeholder_is_filler: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let start_holder: StartSlot = Rc::new(RefCell::new(None));
    let auto_restart_holder: CallbackSlot<Rc<dyn Fn()>> = Rc::new(RefCell::new(None));
    // #444: accepting a diagnosis while a run is looping must not mutate the
    // live attempt's selection. The request waits here for the next musical
    // boundary, where the existing execution start can take over safely.
    let trial_begin_holder: CallbackSlot<TrialBegin> = Rc::new(RefCell::new(None));
    let pending_trial_recommendation: Rc<RefCell<Option<DiagnosisRecommendation>>> =
        Rc::new(RefCell::new(None));
    let bar_sequence = Memo::new(move |_| {
        let bars = adaptive_bars.get().unwrap_or_else(|| selected_bars.get());
        Arc::new(BarSequence::from_selection(
            &exercise.get(),
            &BarSelection::from_bars(&bars),
        ))
    });
    // Coach C03: while Coach is on and idle, the inline plan names exactly what
    // the next Start will play. It reads the same resolved sequence and tempo
    // as the launch, so a tempo or selection change updates it immediately and
    // an active session replaces it with the live status.
    let coach_plan = Memo::new(move |_| {
        if !adaptive_mode.get() || adaptive_session_active.get() {
            return None;
        }
        let sequence = bar_sequence.get();
        Some(CoachPlan::for_selection(
            sequence.bars(),
            sequence.total_bars(),
            bpm.get(),
        ))
    });
    let selection_changed = RwSignal::new(false);
    let context_popup = RwSignal::new(None::<ContextPopup>);
    let progress = RwSignal::new(-1.0);
    // Per-frame `progress` updates re-ran the bar label and timeline views on
    // every transport frame even when the displayed bar had not changed.
    // `displayed_bar` memoises the label's one-based bar index (its closure
    // re-evaluates per frame but only notifies the view when the bar changes);
    // `timeline_beat` samples the same beat on every ~30 Hz transport tick
    // for the thin progress bar. Scoring, pause/resume and the transport
    // keep using `progress`.
    let displayed_bar = Memo::new(move |_| {
        let sequence = bar_sequence.get();
        let beat: f64 = progress.get();
        (sequence.display_beat(beat.max(sequence.origin())) / sequence.bar_beats()).floor() as usize
            + 1
    });
    let timeline_beat = RwSignal::new(-1.0);
    let run_start_ms = RwSignal::new(0.0);
    let paused_run_start_ms = RwSignal::new(None::<f64>);
    // D5: executed bars already performed by this session before the current
    // attempt's timeline. Re-performing the same timeline bar (a failed
    // repeat-until-good retry) and completed continuous chunks accumulate
    // into it; timeline-advancing launches (a passed bar, a fresh start, a
    // reset, navigation) leave it unchanged or zero it; a resume keeps it.
    // The launch READS it without consuming, so accumulated history survives
    // across attempts. A seamless continuation adopts the transport with its
    // own range beginning at the boundary and restarts its cycle there by
    // design (its first bar is audible, keeping the seam safe).
    let carried_gap_bars = RwSignal::new(0usize);
    // Metronome conditions captured when the current run was launched. The
    // click is scheduled at launch, so an attempt must be observed with what
    // it actually played even if support changes while it is still running.
    let run_metronome = Rc::new(Cell::new((
        diagnosis_metronome_support(metronome.get_untracked(), subdivision.get_untracked()),
        subdivision.get_untracked(),
    )));
    // Input identity is an attempt condition just like the scheduled click:
    // freeze it when the attempt launches, never when its scoring tail settles.
    // Input/setup evidence follows the scoring ledger across pause/resume. A
    // setup change is sticky until a genuinely fresh ledger is launched.
    let input_setup_evidence = RwSignal::new(coach_run::InputSetupEvidence::default());
    // A retained attempt's launch-time metronome, set just before its drained
    // summary is handed to the advance callback.
    let drained_metronome = Rc::new(Cell::new(None));
    // Consume the retained attempt's setup evidence with its drained summary;
    // changes during its scoring tail have already invalidated that evidence.
    let drained_input_revision: Rc<Cell<Option<Option<u64>>>> = Rc::new(Cell::new(None));
    // Monotonic launch token for transport callbacks. Each launch owns a
    // generation, and a frame or done callback that outlives its run (a
    // deferred scoring tick flushed during teardown, or a transport callback
    // Tone had already scheduled) must not score, commit or consume resume
    // state on behalf of a run that was replaced.
    let run_generation = RwSignal::new(0u64);
    let run_expected = RwSignal::new(Arc::<[ScoringHit]>::from(Vec::new()));
    let active_segment_start = RwSignal::new(0.0);
    let visible_loop_index = RwSignal::new(0usize);
    // The loop readout mirrors the bar label's memoisation: the view closure
    // re-evaluates cheaply, but `visible_loop_index` only changes at launch
    // and at actual loop boundaries, so the label notifies the view once per
    // pass rather than on every bar transition or transport frame.
    let displayed_loop =
        Memo::new(move |_| Repetition::from_loops(loops.get()).label(visible_loop_index.get()));
    let observed = RwSignal::new(Vec::<ObservedHit>::new());
    let accepted_observed = RwSignal::new(Vec::<ObservedHit>::new());
    let practice_origin_ms = RwSignal::new(0.0);
    let bar_attempt = RwSignal::new(1usize);
    let failed_repeat_attempts = RwSignal::new(Vec::<(usize, Vec<LiveJudgement>)>::new());
    let repeat_attempt_aggregate = RwSignal::new(RepeatAttemptAggregate::default());
    let live = RwSignal::new(Vec::<LiveJudgement>::new());
    // Live signed timing trend (issue 532) and its hysteretic rushing/dragging
    // cue (issue 533): fixed-size coaching state fed by confirmed scoring
    // results and reset at every attempt-lifecycle boundary. The cue signal
    // changes only on a transition, never per hit.
    let coach_cue = RwSignal::new(TimingCue::Neutral);
    let timing_trend = TimingTrendHandle::with_cue(coach_cue);
    // Keyed, revisioned presentation state over `live`: see FeedbackPresenter.
    let presenter = Rc::new(FeedbackPresenter::new(live));
    {
        // Adaptive precision: project the visible feedback to the combined
        // Good category only while adaptive mode is on (issue 209). Standard
        // practice/performance feedback is untouched.
        presenter.set_projector(move |entries| {
            if adaptive_mode.get_untracked() {
                project_live_for_display(entries, precision_tolerance.get_untracked())
            } else {
                entries.to_vec()
            }
        });
    }
    let live_matched_expected = RwSignal::new(HashSet::<String>::new());
    let input_mode = RwSignal::new(InputSource::Demo);
    let result = RwSignal::new(None::<SessionRecord>);
    let historical_result = RwSignal::new(None::<SessionRecord>);
    let attempt_dynamics_feedback = RwSignal::new(None::<String>);
    let displayed_result = Signal::derive(move || historical_result.get().or_else(|| result.get()));
    let history = RwSignal::new(Vec::<SessionRecord>::new());
    // A rejected IndexedDB write must not look like stored history (issue 776):
    // the optimistic record is rolled back and this message is surfaced with
    // the completed result.
    let history_write_error = RwSignal::new(None::<String>);
    // C10 only reads history detail after an explicit Coach entry. The token
    // invalidates delayed reads on profile changes, history clears and any
    // newer context request; compact history remains the startup path.
    let coach_clue = RwSignal::new(None::<String>);
    let coach_lesson_recap = RwSignal::new(None::<String>);
    // C11b: one actionable follow-up check from the latest lesson, occupying
    // the single entry slot ahead of the C10 Performance clue.
    let coach_followup = RwSignal::new(None::<String>);
    let coach_followup_context = RwSignal::new(None::<crate::coach_followup::FollowupHint>);
    let coach_followup_setup_change = RwSignal::new(false);
    let coach_followup_dismissed = RwSignal::new(false);
    let coach_followup_request = RwSignal::new(0u64);
    let coach_lesson_save = RwSignal::new(None::<coach_lesson::CoachLessonSave>);
    let coach_recap_request = RwSignal::new(0u64);
    let coach_history_forgetting = RwSignal::new(false);
    let coach_clue_entry_active = RwSignal::new(false);
    let coach_clue_request = Rc::new(Cell::new(0u64));
    let warm_up_active = RwSignal::new(false);
    let pending_warm_up_load = RwSignal::new(false);
    let warm_up_request = RwSignal::new(0u64);
    let warm_up_loading = RwSignal::new(false);
    let warm_up_error = RwSignal::new(None::<String>);
    let warm_up_history_ready = RwSignal::new(false);
    let warm_up_sessions_ready = RwSignal::new(false);
    let warm_up_favourites_ready = RwSignal::new(false);
    let warm_up_sessions = RwSignal::new(Vec::<WarmUpSessionRecord>::new());
    let warm_up_plan = RwSignal::new(None::<crate::warm_up::WarmUpPlan>);
    let startup_session_decided = RwSignal::new(false);
    let startup_session_chosen = RwSignal::new(false);
    let startup_session_loading = RwSignal::new(false);
    // Issue 279: the result modal shows the exercise's best-ever achievement
    // rather than the latest session's stars. The history signal already
    // contains the just-saved attempt when it was eligible, so a fresh
    // personal best is reflected immediately without a reload.
    let displayed_best = Signal::derive(move || {
        displayed_result
            .get()
            .map(|session| best_achievement(&session, &history.get()))
    });
    let incomplete_history = RwSignal::new(0usize);
    // A history read failure is surfaced explicitly instead of looking like
    // genuinely empty history (issue 778).
    let history_read_error = RwSignal::new(None::<String>);
    let practice_time_ms = RwSignal::new(None::<f64>);
    let comparison = RwSignal::new(None::<f64>);
    let settings_open = RwSignal::new(false);
    // Issue 297: advanced playhead diagnostics are progressively disclosed and
    // always start collapsed each time the global Settings drawer opens.
    let diagnostics_open = RwSignal::new(false);
    let stats_open = RwSignal::new(false);
    let library_open = RwSignal::new(false);
    // Learning paths (issue 166): the modal opens on the overview of every
    // committed path; opening one path's roadmap selects it and the retained
    // choice persists in the existing settings store.
    let learning_paths_open = RwSignal::new(false);
    let learning_paths_detail = RwSignal::new(false);
    let selected_learning_path = RwSignal::new(String::from("foundations"));
    let selected_learning_path_saved = RwSignal::new(false);
    // Issue 167: the path whose roadmap loaded the exercise that is currently
    // in the workspace. Session-only state (never persisted): it drives the
    // learning-path context shown in the result dialog after a path-initiated
    // performance, and it is replaced whenever another exercise is loaded.
    let learning_path_origin: RwSignal<Option<String>> = RwSignal::new(None);
    // Issue 180: the pathway the learner is currently following. Selecting a
    // pathway (or loading one of its steps) enters this active context, which
    // highlights the learning-paths trigger and makes it reopen that pathway's
    // roadmap directly. Only the explicit "Exit Pathway" action clears it, and
    // it never deletes saved pathway progress. Persisted through the existing
    // settings store so the active context survives ordinary navigation.
    let active_pathway: RwSignal<Option<String>> = RwSignal::new(None);
    // Handed from the modal's load action to the shared MIDI file callback
    // (which may resolve asynchronously) so exactly the load it initiated is
    // tagged with the originating path. A signal keeps the handoff copyable
    // into view closures like every other piece of shared app state here.
    let pending_path_load: RwSignal<Option<String>> = RwSignal::new(None);
    let pending_startup_path_load: RwSignal<Option<String>> = RwSignal::new(None);
    let pending_startup_warm_up_load = RwSignal::new(false);
    let cancel_startup_session: Rc<dyn Fn()> = Rc::new(move || {
        startup_session_chosen.set(true);
        if startup_session_loading.get_untracked() {
            startup_session_loading.set(false);
            pending_path_load.set(None);
            pending_startup_path_load.set(None);
            pending_startup_warm_up_load.set(false);
            warm_up_request.update(|request| *request += 1);
            warm_up_loading.set(false);
            cancel_exercise_load();
        }
    });
    // Z03b: the stage of the last loaded stage-map step (for returning from
    // results to the intended stage) and the stage to focus when the stage map
    // reopens. Session-only UI state; the journey itself still resumes through
    // the existing active_pathway setting.
    let learning_stage_index: RwSignal<Option<u8>> = RwSignal::new(None);
    let focused_stage: RwSignal<Option<u8>> = RwSignal::new(None);
    let pending_import_delete = RwSignal::new(None::<(String, String)>);
    let pending_clear_history = RwSignal::new(false);
    let history_import_status = RwSignal::new(None::<String>);
    let pending_reset_settings = RwSignal::new(false);
    // One unified list: a compact source filter replaces the former tabs.
    // Filter selections are restored from local storage before the derived
    // memos are created, so a reload reopens the library already filtered.
    let library = library_ui::init_library_filters(library_open, saved_imports);
    let LibraryBindings {
        library_source,
        library_search,
        library_difficulty,
        library_type,
        library_technique,
        library_instruments,
        library_favourites_only,
        favourites,
        ..
    } = library.clone();
    // The roadmap's scroll-into-view and close-to-overview watchers live with
    // the pathway UI that owns the dialog.
    pathway_ui::install_roadmap_effects(
        learning_paths_open,
        learning_paths_detail,
        selected_learning_path,
        focused_stage,
        history,
    );
    // Playhead-smoothness diagnostics: session-only switches seeded from the
    // bridge so URL parameters still work, while the Settings drawer toggles
    // them at runtime without URL editing. They are never persisted.
    let diagnostics_state: DiagnosticsSnapshot =
        serde_wasm_bindgen::from_value(diagnostics_snapshot()).unwrap_or_default();
    let diagnostic_reference_overlay = RwSignal::new(diagnostics_state.reference_overlay);
    let diagnostic_visual_feedback = RwSignal::new(diagnostics_state.visual_feedback);
    let diagnostic_metronome_visual = RwSignal::new(diagnostics_state.metronome_visual);
    let diagnostic_metronome_pulses = RwSignal::new(diagnostics_state.metronome_pulses);
    let diagnostic_state_tick = RwSignal::new(diagnostics_state.state_tick);
    let diagnostic_auto_scroll = RwSignal::new(diagnostics_state.auto_scroll);
    let diagnostic_highway_disabled = RwSignal::new(diagnostics_state.highway_disabled);
    let diagnostic_perf_counters = RwSignal::new(diagnostics_state.perf_counters);
    // A run whose scoring/UI tick was disabled — from its start or part-way —
    // is a diagnostic run: its summary is not a valid performance and must
    // not be saved or compared.
    let diagnostic_run_invalid = RwSignal::new(false);
    let result_modal_open = RwSignal::new(false);
    let result_dismiss_after_ms = RwSignal::new(f64::INFINITY);
    // The automatic-advancement countdown and its success announcement are
    // owned by the pathway-advance module; App keeps the handles the result
    // view, file callback and finish handler share.
    let pathway_advance::PathAdvanceBindings {
        path_advance_target,
        path_announcement,
        clear_path_announcement,
        show_path_announcement,
        clear_path_announcement_after,
        path_advance_load_flag,
        path_advance_paused,
        path_advance_remaining,
        cancel_path_advance,
        start_path_advance,
        pause_path_advance,
        resume_path_advance,
        fire_path_advance,
    } = pathway_advance::init_path_advance(pathway_advance::PathAdvanceInputs {
        result_modal_open,
        result_dismiss_after_ms,
        historical_result,
        stats_open,
        learning_paths_open,
        learning_paths_detail,
        pending_path_load,
        active_pathway,
        learning_stage_index,
    });
    let auto_show_statistics = RwSignal::new(true);
    let auto_reset_on_miss = RwSignal::new(false);
    // Dedicated first-run onboarding page. It is open from the first paint
    // (seeded synchronously from local preference storage), so returning users
    // who opted out never see it and fresh users never see the workspace
    // flash first. The skip choice only persists when "Don't show me this
    // again" is checked; otherwise the dismissal is session-only.
    let onboarding_open = RwSignal::new(!saved_onboarding_skip());
    let onboarding_skip = RwSignal::new(saved_onboarding_skip());
    // Issue 441: setup opened from Settings is a deliberate MIDI configuration
    // visit, not the startup gate. The startup auto-dismiss must not close it on
    // a MIDI state event (Retry connection, hotplug); the user leaves it
    // explicitly. The marker clears whenever setup closes.
    let onboarding_from_settings = RwSignal::new(false);
    // Issue 391: local player selection. The registry is loaded from the
    // bridge after first paint; the blocking picker opens only when several
    // players are active and none has been chosen for this launch.
    // Issue 764: arrival stays blank until the registry is read, so the
    // default workspace and notation cannot flash before the picker.
    let profile_registry = RwSignal::new(ProfileRegistry::default());
    // Issue 764: downstream effects must only react when a player choice is
    // actually pending, not every time the asynchronous registry read sets
    // the signal. A memo keeps the initial render and wake lock stable.
    let profile_selection_pending = Memo::new(move |_| profile_registry.get().selection_pending());
    let profile_registry_loaded = RwSignal::new(false);
    // The mirrored multi-player registry is synchronous, so a startup with no
    // pending player choice keeps the original immediate first render instead
    // of waiting for the asynchronous registry read.
    let profile_registry_ready = RwSignal::new(!mirrored_multi_player_startup());
    let profile_picker_open = RwSignal::new(false);
    let profile_error = RwSignal::new(None::<String>);
    let profile_prompt = RwSignal::new(None::<ProfilePrompt>);
    let profile_name = RwSignal::new(String::new());
    let profile_busy = RwSignal::new(false);
    // Issue 244: the screen stays awake while the exercise view is open —
    // through count-ins, playback, pauses, adaptive consolidation, looping
    // and result/retry transitions — and ordinary device power management
    // resumes on the first-run onboarding screen and while the library (or
    // other non-exercise screens) is open. Phase changes deliberately do not
    // touch this signal, so nothing in a session can drop the lock.
    let profile_input_setup_evidence = input_setup_evidence;
    let profile_drain = drain_slot.clone();
    Effect::new(move |_| {
        let exercise_open = profile_registry_ready.get()
            && !profile_selection_pending.get()
            && !onboarding_open.get()
            && !library_open.get()
            && !profile_picker_open.get();
        set_wake_lock_active(exercise_open);
    });
    let import_error = RwSignal::new(None::<String>);
    let settings_error = RwSignal::new(None::<String>);
    let metronome_preview_error = RwSignal::new(None::<String>);
    let midi_status = RwSignal::new("Checking for MIDI drums…".to_string());
    let midi_ports = RwSignal::new(Vec::<MidiPort>::new());
    let selected_midi = RwSignal::new(None::<String>);
    // Issue 764: the initial MIDI state must be known before startup settles a
    // blocking page, so a configured kit cannot flash the shared setup page.
    // If MIDI discovery stalls (for example an unanswered permission prompt),
    // settle as not-ready after a short grace period instead of staying blank.
    let midi_state_ready = RwSignal::new(false);
    let midi_state_timed_out = RwSignal::new(false);
    if let Some(window) = web_sys::window() {
        let callback = Closure::once_into_js(move || {
            if !midi_state_ready.get_untracked() {
                midi_state_timed_out.set(true);
            }
        });
        let _ = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), 1000);
    }
    // Issue 391: the player picker is the first blocking page when a choice is
    // pending. Shared MIDI readiness must not open a personal onboarding page
    // until a player has been selected.
    Effect::new(move |_| {
        if !profile_picker_open.get() {
            return;
        }
        // Reopening the chooser from Settings happens while a player is already
        // active, so it is a management visit, not the startup selection: do
        // not force the shared MIDI setup page over it.
        if profile_registry.get().active_id.is_some() {
            return;
        }
        onboarding_open.set(false);
    });
    // MIDI diagnostics publication state. The reactive list only publishes
    // while some diagnostics view actually observes (the setup page is open
    // AND its "MIDI diagnostics" disclosure is expanded);
    // otherwise raw messages are retained in a bounded non-reactive ring so
    // hidden views cost no formatting, reactive publication or DOM mutation.
    // A visible list is republished at a bounded rate with stable keys.
    let diagnostics = RwSignal::new(Vec::<DiagnosticEntry>::new());
    let diagnostics_ring = Rc::new(RefCell::new(VecDeque::<DiagnosticSample>::new()));
    // Recent wrapper-stamp audit summary, always derived from exactly the
    // samples currently published to the diagnostics list.
    let stamp_audit = RwSignal::new(None::<StampAuditSummary>);
    let diagnostics_next_id = Rc::new(Cell::new(0u64));
    let diagnostics_observers = RwSignal::new(0usize);
    let diagnostics_last_publish_ms = Rc::new(Cell::new(0.0f64));
    let diagnostics_flush_pending = Rc::new(Cell::new(false));
    let midi_learn = RwSignal::new(None::<Instrument>);
    let midi_bindings = RwSignal::new(default_midi_bindings());
    let midi_profiles = RwSignal::new(Vec::<SavedMidiProfile>::new());
    // MIDI Learn is a one-shot mode owned by the setup surface. Disarm it
    // whenever setup closes so the next ordinary hit is scored normally
    // instead of silently remapping a pad (issue 310).
    let midi_learn_surface_open = Rc::new(Cell::new(onboarding_open.get_untracked()));
    Effect::new({
        let midi_learn_surface_open = midi_learn_surface_open.clone();
        move |_| {
            let current = onboarding_open.get();
            let previous = midi_learn_surface_open.get();
            if midi_learn_disarmed_by_close(previous, current) {
                midi_learn.set(None);
            }
            midi_learn_surface_open.set(current);
            if !current {
                onboarding_from_settings.set(false);
            }
        }
    });
    // Wrapper version reported by the bridge so diagnostics can record exactly
    // which MIDI wrapper produced the audited timestamps.
    let midi_wrapper_version = RwSignal::new(None::<String>);
    let settings_loaded = RwSignal::new(false);
    // Only true when the stored record was understood well enough to rewrite.
    // A failed or unreadable load leaves it false so autosave cannot replace
    // the user's data with defaults.
    let settings_persist = RwSignal::new(false);
    let imports_restored = RwSignal::new(false);
    Effect::new(move |_| {
        if imports_restored.get() {
            warm_up_favourites_ready.set(true);
        }
    });
    let snare_note = RwSignal::new(38u8);
    let snare_channel = RwSignal::new(10u8);
    let latency_ms = RwSignal::new(0.0);
    let calibration_targets = RwSignal::new(Vec::<f64>::new());
    // Guided calibration state (issue 274): the session owns the audio-scheduled
    // cue times and their matching results; the signals below only drive the
    // settings UI. Timers close cue windows and refresh labels - they are never
    // the timing ground truth of a measurement.
    let calibration_session = Rc::new(RefCell::new(None::<CalibrationSession>));
    let calibration_stage = RwSignal::new(CalibrationStage::Idle);
    let calibration_count_in_left = RwSignal::new(CAL_COUNT_IN_BEATS);
    // Issue 286: the visible measurement ordinal is driven by the audio-
    // scheduled cue timers themselves. Matched hits, closed measurement
    // windows and result statistics stay in the session; no signal advances
    // on a hit or a window closure, so each ordinal changes exactly once at
    // its corresponding audible beat and never repeats or skips.
    let calibration_cue_number = RwSignal::new(0usize);
    let calibration_pulse = RwSignal::new(0usize);
    let calibration_result = RwSignal::new(None::<CalibrationOutcome>);
    let calibration_error = RwSignal::new(None::<String>);
    let calibration_epoch = Rc::new(Cell::new(0usize));
    let calibration_timers = Rc::new(RefCell::new(Vec::<CalibrationTimer>::new()));

    // Guided calibration control (issue 274). Finalisation is idempotent and
    // guarded by the session epoch, so a late window-closure timer or a
    // stale hit can never overwrite a finished result.
    let cal_finish_epoch = calibration_epoch.clone();
    let cal_finish_session = calibration_session.clone();
    let cal_finish = Rc::new(move |epoch: usize| {
        if cal_finish_epoch.get() != epoch {
            return;
        }
        // Apply, Retry or Cancel clears the session; a late window-closure
        // timer must never fabricate a result afterwards.
        if cal_finish_session.borrow().is_none() {
            return;
        }
        if calibration_stage.get_untracked() == CalibrationStage::Result {
            return;
        }
        let outcome = cal_finish_session
            .borrow()
            .as_ref()
            .map(|session| session.outcome())
            .unwrap_or_default();
        calibration_targets.set(Vec::new());
        *cal_finish_session.borrow_mut() = None;
        calibration_result.set(Some(outcome));
        calibration_stage.set(CalibrationStage::Result);
    });

    // Cancel, audio failure, MIDI disconnect and navigation all release the
    // same state: stop and silence the bridge clicks, invalidate pending
    // timers, clear the session and return to idle without touching the
    // previously saved offset.
    let cal_cancel_epoch = calibration_epoch.clone();
    let cal_cancel_timers = calibration_timers.clone();
    let cal_cancel_session = calibration_session.clone();
    let cal_cancel: Rc<dyn Fn()> = Rc::new(move || {
        let was_active = calibration_stage.get_untracked() != CalibrationStage::Idle;
        if !was_active {
            return;
        }
        stop_calibration();
        cal_cancel_epoch.set(cal_cancel_epoch.get() + 1);
        clear_calibration_timers(&cal_cancel_timers);
        calibration_targets.set(Vec::new());
        *cal_cancel_session.borrow_mut() = None;
        calibration_result.set(None);
        calibration_error.set(None);
        calibration_cue_number.set(0);
        calibration_stage.set(CalibrationStage::Idle);
    });

    // Leaving an active calibration surface stops a running calibration:
    // audio stops, state is released and the previous offset is preserved.
    // Calibration lives on the onboarding/MIDI setup surface (issue 345), so
    // closing onboarding is the only navigation that cancels an attempt.
    let cal_cancel_for_close = cal_cancel.clone();
    let cal_cancel_for_midi = cal_cancel.clone();
    Effect::new(move |_| {
        if !onboarding_open.get() {
            cal_cancel_for_close();
        }
    });

    // Start a guided attempt: unlock audio before arming the test, then rely
    // on the bridge's audio-scheduled cues. The synchronous Preparing stage
    // guards against double-starts; a stale pending start is dropped by the
    // epoch check when its promise resolves.
    let cal_finish_for_start = cal_finish.clone();
    let cal_start_epoch = calibration_epoch.clone();
    let cal_start_timers = calibration_timers.clone();
    let cal_start_session = calibration_session.clone();
    let cal_start: Rc<dyn Fn()> = Rc::new(move || {
        if calibration_stage.get_untracked() != CalibrationStage::Idle {
            return;
        }
        // Guard against retries that overlap still-scheduled clicks.
        stop_calibration();
        cal_start_epoch.set(cal_start_epoch.get() + 1);
        clear_calibration_timers(&cal_start_timers);
        calibration_result.set(None);
        calibration_error.set(None);
        calibration_cue_number.set(0);
        calibration_count_in_left.set(CAL_COUNT_IN_BEATS);
        calibration_stage.set(CalibrationStage::Preparing);
        let epoch = cal_start_epoch.get();
        let cal_finish = cal_finish_for_start.clone();
        let pending_epoch = cal_start_epoch.clone();
        let pending_session = cal_start_session.clone();
        let pending_timers = cal_start_timers.clone();
        spawn_local(async move {
            let cues: Vec<f64> = match JsFuture::from(start_calibration()).await {
                Ok(value) => Array::from(&value)
                    .iter()
                    .filter_map(|item| item.as_f64())
                    .collect(),
                Err(_) => Vec::new(),
            };
            if pending_epoch.get() != epoch {
                return;
            }
            if cues.len() != CAL_PRACTICE_BEATS + CAL_MEASURED_BEATS {
                calibration_stage.set(CalibrationStage::Idle);
                calibration_error.set(Some(
                    "Audio could not start — check the selected output device and try again."
                        .into(),
                ));
                return;
            }
            *pending_session.borrow_mut() = Some(CalibrationSession::new(cues.clone()));
            calibration_targets.set(cues.clone());
            let now = performance_now_ms();
            let first_cue = cues[0];
            // Count-in beats lead the first practice cue by one beat each;
            // their timers only refresh the visible countdown.
            for beat in 0..CAL_COUNT_IN_BEATS {
                let delay = first_cue - (CAL_COUNT_IN_BEATS - beat) as f64 * CAL_BEAT_MS - now;
                let timer_epoch = pending_epoch.clone();
                schedule_calibration_timer(&pending_timers, delay, move || {
                    if timer_epoch.get() != epoch {
                        return;
                    }
                    calibration_stage.set(CalibrationStage::CountIn);
                    calibration_count_in_left.set(CAL_COUNT_IN_BEATS - beat);
                    calibration_pulse.update(|pulse| *pulse += 1);
                });
            }
            for (index, &time) in cues.iter().enumerate() {
                let delay = time - now;
                let practice = index < CAL_PRACTICE_BEATS;
                let timer_epoch = pending_epoch.clone();
                schedule_calibration_timer(&pending_timers, delay, move || {
                    if timer_epoch.get() != epoch {
                        return;
                    }
                    // Issue 286: each audible cue timer drives the visible
                    // state — the two settling cues pulse unnumbered, and
                    // every measured cue presents its own ordinal exactly
                    // when the click sounds, never on a hit or a closed
                    // window.
                    if practice {
                        calibration_stage.set(CalibrationStage::Practice);
                    } else {
                        calibration_cue_number.set(measured_cue_ordinal(index));
                        calibration_stage.set(CalibrationStage::Measuring);
                    }
                    calibration_pulse.update(|pulse| *pulse += 1);
                });
            }
            // Window-closure timers: expire unmatched targets, keep the
            // counter honest and finish the attempt even when hits are
            // missing, so the duration stays finite.
            let last_cue = cues.len() - 1;
            for (index, &cue_time) in cues.iter().enumerate().skip(CAL_PRACTICE_BEATS) {
                let delay = cue_time + CAL_WINDOW_MS + CAL_WINDOW_CLOSE_MARGIN_MS - now;
                let session = pending_session.clone();
                let finished = index == last_cue;
                let cal_finish = cal_finish.clone();
                let timer_epoch = pending_epoch.clone();
                schedule_calibration_timer(&pending_timers, delay, move || {
                    if timer_epoch.get() != epoch {
                        return;
                    }
                    if let Some(session) = session.borrow_mut().as_mut() {
                        session.close_window(index);
                    }
                    if finished {
                        cal_finish(epoch);
                    }
                });
            }
        });
    });

    let on_time_ms = RwSignal::new(DEFAULT_GOOD_MS);
    let excellent_ms = RwSignal::new(DEFAULT_PERFECT_MS);
    let runtime_tempo_map = RwSignal::new(scaled_tempo_map(&paradiddle(), 1, 60.0));
    let scoring_engine = Rc::new(RefCell::new(None::<IncrementalScorer>));

    // The optional presentation renderer reads the same state as notation.
    // Its position is supplied by the existing Tone frame in the bridge, not
    // by a reactive per-frame effect or an additional transport subscription.
    let presentation_config = move || {
        let sequence = bar_sequence.get_untracked();
        let repetition = Repetition::from_loops(loops.get_untracked());
        let repetitions = repetition.transport_loops(CONTINUOUS_LOOP_CHUNK);
        let position = progress.get_untracked();
        let current_phase = phase.get_untracked();
        // Before a new run, show the same count-in position that Tone will
        // report on its first frame, rather than jumping there on Start.
        // A pause during a count-in freezes a negative beat in progress:
        // the highway must keep exactly that frozen beat while paused, and
        // a resumed run keeps only the remaining count-in, whose first
        // presented beat is that same frozen progress. A fresh count-in's
        // progress already equals the configured count-in start, so the
        // presented beat follows progress in every non-idle phase.
        let presentation_position = if current_phase == "idle" {
            sequence.origin()
                - CountIn::from_stored(count_in.get_untracked()).beats(sequence.bar_beats())
        } else if position < 0.0 && current_phase != "count_in" && current_phase != "paused" {
            sequence.origin()
        } else {
            position
        };
        serde_json::json!({
            "bars": sequence.bars(),
            "endBeat": sequence.origin() + sequence.length() * f64::from(repetitions),
            "position": presentation_position,
            "phase": current_phase,
            "tempoBpm": bpm.get_untracked(),
            "loops": loops.get_untracked(),
            "repeatUntilGood": repeat_bar_until_good.get_untracked(),
            "barAttempt": bar_attempt.get_untracked(),
        })
    };
    let snapshot = Closure::wrap(Box::new(move || -> JsValue {
        // Adaptive precision (issue 209): the highway presentation sees the
        // same practice-only projection as the feedback; canonical state is
        // untouched.
        let judgements = if adaptive_mode.get_untracked() {
            project_live_for_display(&live.get_untracked(), precision_tolerance.get_untracked())
        } else {
            live.get_untracked()
        };
        json_compatible(&serde_json::json!({
            "exercise": presentation_exercise(&exercise.get_untracked()),
            "config": presentation_config(),
            "judgements": judgements,
        }))
        .unwrap_or(JsValue::NULL)
    }) as Box<dyn FnMut() -> JsValue>);
    bind_presentation_snapshot(snapshot.as_ref().unchecked_ref());
    let _snapshot = StoredValue::new_local(snapshot);
    on_cleanup(unbind_presentation);
    // The highway toggle participates in the same effect so the renderer is
    // mounted and disposed through the single established path (no duplicate
    // animation loops or subscriptions when it is restored).
    Effect::new(move |_| set_highway_mode(highway.get() && !diagnostic_highway_disabled.get()));
    Effect::new(move |_| {
        exercise.track();
        if presentation_active() || highway.get_untracked() {
            presentation_exercise_changed();
        }
    });
    Effect::new(move |_| {
        selected_bars.track();
        exercise.track();
        loops.track();
        repeat_bar_until_good.track();
        bar_attempt.track();
        phase.track();
        bpm.track();
        count_in.track();
        if presentation_active()
            && let Ok(value) = json_compatible(&presentation_config())
        {
            presentation_configuration(value);
        }
    });
    Effect::new(move |_| {
        live.track();
        if presentation_active()
            && let Ok(value) = json_compatible(&if adaptive_mode.get_untracked() {
                project_live_for_display(&live.get_untracked(), precision_tolerance.get_untracked())
            } else {
                live.get_untracked()
            })
        {
            presentation_judgements(value);
        }
    });
    Effect::new(move |_| {
        if !settings_loaded.get() {
            return;
        }
        let Some(id) = selected_midi.get() else {
            return;
        };
        if let Some(profile) = midi_profiles
            .get()
            .into_iter()
            .find(|profile| profile.id == id && !profile.bindings.is_empty())
            && midi_bindings.get_untracked() != profile.bindings
        {
            if coach_run::input_setup_change_invalidates_attempt(&phase.get_untracked()) {
                invalidate_input_setup(profile_input_setup_evidence, &profile_drain);
            }
            midi_bindings.set(profile.bindings);
        }
    });

    let precision_for_snapshot = precision_tracker.clone();
    let diagnosis_policy_for_snapshot = diagnosis_policy.clone();
    let snapshot_settings: Rc<dyn Fn() -> Settings> = Rc::new(move || Settings {
        mode: Some(app_mode.get()),
        bpm: Some(bpm.get()),
        count_in_bars: Some(count_in.get()),
        subdivision: Some(subdivision.get()),
        timbre: Some(timbre.get()),
        metronome: Some(metronome.get()),
        click_volume: Some(click_volume.get()),
        click_mix: Some(click_mix.get()),
        beat_pattern: Some(beat_pattern.get()),
        gap: Some(gap_cycle.get()),
        snare_volume: Some(snare_volume.get()),
        snare_muted: Some(snare_muted.get()),
        snare_reference_mode: Some(snare_reference_mode.get()),
        loops: Some(loops.get()),
        repeat_bar_until_good: Some(repeat_bar_until_good.get()),
        repeat_tolerance: Some(repeat_tolerance.get()),
        selection_start_bar: None,
        selection_end_bar: None,
        selected_bars: Some(selected_bars.get()),
        latency_ms: Some(latency_ms.get()),
        on_time_ms: Some(on_time_ms.get()),
        excellent_ms: Some(excellent_ms.get()),
        snare_note: Some(snare_note.get()),
        snare_channel: Some(snare_channel.get()),
        midi_bindings: Some(midi_bindings.get()),
        last_import_hash: selected_import.get(),
        auto_show_statistics: Some(auto_show_statistics.get()),
        auto_reset_on_miss: Some(auto_reset_on_miss.get()),
        adaptive: Some(adaptive_settings.get()),
        selected_track: Some(exercise.get().selected_track),
        learning_path: selected_learning_path_saved
            .get()
            .then(|| selected_learning_path.get()),
        learning_path_explicit: Some(selected_learning_path_saved.get()),
        active_pathway: active_pathway.get(),
        precision: Some(precision_for_snapshot.borrow().state().clone()),
        diagnosis_enabled: Some(
            diagnosis_policy_for_snapshot.borrow().preference() == DiagnosisPreference::Enabled,
        ),
        diagnosis_dismissed: diagnosis_dismissed_key.get(),
    });

    // A field that has been explicitly edited must win even when the player
    // picked its startup value. The baseline also catches programmatic changes
    // that did not go through a control.
    let hydration_baseline = snapshot_settings();
    let hydration_edited = Rc::new(RefCell::new(HashSet::<&'static str>::new()));
    let touch_hydration: Rc<dyn Fn(&'static str)> = {
        let edited = hydration_edited.clone();
        Rc::new(move |field| {
            edited.borrow_mut().insert(field);
        })
    };

    let save_current_settings: Rc<dyn Fn()> = {
        let snapshot = snapshot_settings.clone();
        Rc::new(move || {
            if settings_persist.get_untracked() && imports_restored.get_untracked() {
                persist_settings(snapshot(), settings_error);
            }
        })
    };
    ADAPTIVE_SAVE.with(|cell| {
        *cell.borrow_mut() = Some(save_current_settings.clone());
    });
    PRECISION_RESET.with(|cell| {
        *cell.borrow_mut() = Some(precision_tracker.clone());
    });

    // Safety net for persistence: re-reads every persisted setting, so any
    // change - from a control without its own save trigger or from programmatic
    // updates such as MIDI profiles, adaptive sessions or imports - reaches the
    // stored settings. Interactive controls keep their immediate save triggers;
    // this debounce coalesces everything else, and `pagehide` flushes pending
    // state so closing the browser also retains the latest settings.
    let auto_save_timer: Rc<RefCell<Option<i32>>> = Rc::new(RefCell::new(None));
    Effect::new(move |_| {
        // Do not overwrite the saved exercise/track with the startup defaults
        // while the independent settings and library reads are still in flight.
        if !settings_persist.get() || !imports_restored.get() {
            return;
        }
        let snapshot = snapshot_settings();
        let Some(window) = web_sys::window() else {
            return;
        };
        if let Some(handle) = auto_save_timer.borrow_mut().take() {
            window.clear_timeout_with_handle(handle);
        }
        let commit = Closure::once_into_js(move || persist_settings(snapshot, settings_error));
        if let Ok(handle) = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(commit.unchecked_ref(), 300)
        {
            *auto_save_timer.borrow_mut() = Some(handle);
        }
    });
    {
        let flush = save_current_settings.clone();
        let listener = Closure::wrap(Box::new(move || {
            flush();
        }) as Box<dyn Fn()>);
        if let Some(window) = web_sys::window() {
            let _ = window
                .add_event_listener_with_callback("pagehide", listener.as_ref().unchecked_ref());
        }
        listener.forget();
    }

    let scoring_for_finish = scoring_engine.clone();
    // Issue 181: the finish handler arms (or cancels) the pathway advancement
    // countdown; issue 284 adds the success announcement. The Rc handles are
    // cloned for the closure.
    let cancel_for_finish = cancel_path_advance.clone();
    let start_for_finish = start_path_advance.clone();
    let show_for_finish = show_path_announcement.clone();
    let diagnosis_state_for_finish = diagnosis_state.clone();
    let diagnosis_policy_for_finish = diagnosis_policy.clone();
    let diagnosis_attempt_for_finish = diagnosis_attempt.clone();
    let trial_session_for_finish = trial_session.clone();
    // #362: one place consumes a settled attempt for the focused trial. The
    // ordinary done path and the pre-boundary handoff drain both use it, so a
    // seamless trial continuation makes the same decision as a restarted one.
    // It only updates trial state, its prompt and the settings the trial owns;
    // it never changes tempo or metronome.
    let trial_observe_boundary = build_trial_observer(TrialObserverInputs {
        trial_session: trial_session.clone(),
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
    });
    let trial_observe_for_finish = trial_observe_boundary.clone();
    let run_metronome_for_finish = run_metronome.clone();
    let input_setup_evidence_for_finish = input_setup_evidence;
    let timing_trend_for_finish = timing_trend.clone();
    let technique_drill_for_finish = technique_drill;
    let finish_run: Rc<dyn Fn()> = Rc::new(move || {
        // The attempt is over: clear the live drift cue and its trend before
        // any result is shown, so nothing presents a present-tense cue when
        // there is no music left to correct.
        timing_trend_for_finish.reset_for(TimingTrendBoundary::AttemptComplete);
        adaptive_splash.set(None);
        set_practice_active(false);
        phase.set("finishing".into());
        // Technique drills are deliberately unscored: discard any scorer
        // state, show no result and save no history.
        if technique_drill_for_finish.get_untracked() {
            scoring_for_finish.borrow_mut().take();
            result.set(None);
            comparison.set(None);
            clear_score_feedback();
            phase.set("complete".into());
            return;
        }
        // Diagnostic runs (scoring/UI tick disabled at any point) are not
        // performances: skip the scorer — which may never have been created —
        // never save or compare, and return to idle without an error.
        if diagnostic_run_invalid.get_untracked() || !diagnostic_state_tick.get_untracked() {
            scoring_for_finish.borrow_mut().take();
            result.set(None);
            comparison.set(None);
            phase.set("complete".into());
            return;
        }
        let attempt_aggregate = repeat_attempt_aggregate.get_untracked();
        let (summary, combined_aggregates) = if attempt_aggregate.is_empty() {
            let mut scoring = scoring_for_finish.borrow_mut();
            match scoring.as_mut().map(IncrementalScorer::finish) {
                Some(Ok(summary)) => (summary, None),
                Some(Err(error)) => {
                    import_error.set(Some(format!("Scoring could not finish safely: {error}")));
                    phase.set("error".into());
                    return;
                }
                None => {
                    import_error.set(Some("Scoring state was unavailable at completion.".into()));
                    phase.set("error".into());
                    return;
                }
            }
        } else {
            (
                attempt_aggregate.summary(),
                Some(attempt_aggregate.aggregates()),
            )
        };
        let dynamics_line = if attempt_aggregate.is_empty() {
            let current_exercise = exercise.get_untracked();
            let expected = expanded_sequence_hits(
                &current_exercise,
                &bar_sequence.get_untracked(),
                loops.get_untracked(),
            );
            dynamics_feedback::attempt_feedback_line(
                &current_exercise.id,
                input_mode.get_untracked(),
                &expected,
                &summary.results,
                &observed.get_untracked(),
            )
        } else {
            None
        };
        attempt_dynamics_feedback.set(dynamics_line);
        // #361: observe the settled attempt boundary. This only produces a
        // dismissible prompt from recorded evidence; it never changes the run,
        // tempo, metronome, precision or the adaptive controller. It is dormant
        // in performance mode and during the adaptive session.
        let diagnosis_enabled =
            diagnosis_policy_for_finish.borrow().preference() == DiagnosisPreference::Enabled;
        let trial_active = trial_session_for_finish
            .borrow()
            .as_ref()
            .is_some_and(|session| session.stage() != TrialStage::Finished);
        // A focused trial also observes its reassessment attempt when the
        // restored full selection makes the run a performance; the diagnosis
        // prompt itself stays practice-only.
        // #770: the settled-attempt diagnosis is a Coach pedagogical prompt.
        // With Coach off, ordinary isolated practice stays quiet; only an
        // already-running focused trial (which belongs to Coach) may observe
        // its reassessment here.
        if (app_mode.get_untracked() == AppMode::Practice || trial_active)
            && (adaptive_mode.get_untracked() || trial_active)
            && !adaptive_session_active.get_untracked()
            && (diagnosis_enabled || trial_active)
        {
            let sequence = bar_sequence.get_untracked();
            let bars = sequence.bars();
            if !bars.is_empty() {
                let current_exercise = exercise.get_untracked();
                let current_bpm = bpm.get_untracked();
                let conditions = PracticeConditions {
                    bpm: current_bpm,
                    // What this attempt actually launched with, not a support
                    // change applied while it was still playing.
                    metronome: run_metronome_for_finish.get().0,
                    practice_tolerance_ms: precision_tolerance.get_untracked(),
                    context_cap_ms: context_cap_ms(
                        &current_exercise.hits,
                        current_bpm,
                        &current_exercise.tempo_map,
                    ),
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
                    click_subdivision: run_metronome_for_finish.get().1,
                    input_revision: input_setup_evidence_for_finish.get_untracked().revision(),
                    scoring_version: SCORING_VERSION,
                };
                // #444: one run may contain several musical repetitions.
                // Ordinary practice observes each repetition as its own
                // settled attempt instead of folding the whole run into one.
                // The repeat-until-good aggregate retains no per-hit detail
                // and keeps its existing single observation.
                let expected_per_repetition =
                    expanded_sequence_scoring_hits(&current_exercise, &sequence, 1).len();
                let repetitions = if attempt_aggregate.is_empty()
                    && expected_per_repetition > 0
                    && summary.expected % expected_per_repetition == 0
                {
                    summary.expected / expected_per_repetition
                } else {
                    0
                };
                if !trial_active && repetitions > 1 {
                    let context = RepetitionDiagnosisContext {
                        exercise: current_exercise.id.clone(),
                        content_hash: current_exercise.content_hash.clone(),
                        selected_track: current_exercise.selected_track,
                        performed_bars: bars.to_vec(),
                        patterns: bar_patterns(&current_exercise, bars),
                        conditions,
                        bar_beats: sequence.bar_beats(),
                        sequence_origin: sequence.origin(),
                        sequence_length: sequence.length(),
                        expected_per_repetition,
                        origin_ms: run_start_ms.get_untracked(),
                        bpm: current_bpm,
                        tempo_map: runtime_tempo_map.get_untracked(),
                    };
                    let summaries = (0..repetitions)
                        .map(|repetition| context.summary_for(&summary, repetition, repetitions))
                        .collect::<Vec<_>>();
                    record_repetition_summaries(
                        &diagnosis_state_for_finish,
                        &diagnosis_policy_for_finish,
                        &diagnosis_attempt_for_finish,
                        &DiagnosisPromptSignals {
                            prompt: &diagnosis_prompt,
                            dismissed: &diagnosis_dismissed_key,
                            run_dismissed: &diagnosis_run_dismissed,
                            coach: &adaptive_mode,
                        },
                        &context,
                        &summaries,
                        true,
                    );
                } else {
                    let attempt = diagnosis_attempt_for_finish.get() + 1;
                    diagnosis_attempt_for_finish.set(attempt);
                    let mut observation = if attempt_aggregate.is_empty() {
                        diagnosis_observation(
                            attempt,
                            &current_exercise.id,
                            bars,
                            conditions,
                            sequence.bar_beats(),
                            &summary,
                        )
                    } else {
                        // A repeat run folded its attempts incrementally; the
                        // combined summary no longer carries per-hit results, so
                        // the diagnosis input comes from the same fold.
                        attempt_aggregate.observation(
                            attempt,
                            &current_exercise.id,
                            bars,
                            conditions,
                        )
                    };
                    observation.content_hash = current_exercise.content_hash.clone();
                    observation.selected_track = current_exercise.selected_track;
                    // Expected-content signatures let the diagnosis aggregate
                    // equivalent bars and localise transitions without inferring
                    // anything from the performer's errors.
                    observation.patterns = bar_patterns(&current_exercise, bars);
                    let mut state = diagnosis_state_for_finish.borrow_mut();
                    state.record(&observation, 0);
                    // #362: the focused trial consumes this settled attempt first.
                    // It never decides from an unsettled result and never changes
                    // tempo or metronome: only the frozen practice tolerance and
                    // the selection it owns are involved.
                    trial_observe_for_finish(&observation);
                    if !trial_active {
                        let mut policy = diagnosis_policy_for_finish.borrow_mut();
                        let outcome = policy.observe(&state, &observation, PracticeMode::Practice);
                        if let DiagnosisOutcome::Recommendation(recommendation) = outcome {
                            if diagnosis_prompt_suppressed(
                                &recommendation,
                                diagnosis_dismissed_key.get_untracked().as_deref(),
                                diagnosis_run_dismissed.get_untracked().as_deref(),
                            ) {
                                policy.choose(DiagnosisChoice::Dismiss, &recommendation);
                            } else {
                                diagnosis_prompt.set(Some(recommendation));
                            }
                        }
                    }
                }
            }
        }
        let current = SessionRecord {
            id: format!("{}-{:.0}", exercise.get_untracked().id, Date::now()),
            ended_at: Date::new_0().to_iso_string().into(),
            exercise_id: exercise.get_untracked().id.clone(),
            exercise_title: exercise.get_untracked().title.clone(),
            exercise_hash: exercise.get_untracked().content_hash.clone(),
            bpm: bpm.get_untracked(),
            input_mode: input_mode.get_untracked(),
            scoring_version: SCORING_VERSION.into(),
            tolerance_ms: on_time_ms.get_untracked(),
            latency_ms: latency_ms.get_untracked(),
            summary,
            observed: observed.get_untracked(),
            aggregates: combined_aggregates,
            schema_version: 1,
            mode: app_mode.get_untracked(),
        }
        .with_aggregates();
        if warm_up_active.get_untracked() {
            comparison.set(None);
            if let Some(plan) = warm_up_plan.get_untracked()
                && let Some(record) = WarmUpSessionRecord::from_session(&current, &plan)
            {
                let warm_up_id = record.id.clone();
                if let Ok(value) = serde_wasm_bindgen::to_value(&record) {
                    spawn_local(async move {
                        match JsFuture::from(save_warm_up_session(value)).await {
                            Ok(_) => history_write_error.set(None),
                            Err(error) => {
                                // Remove the point this run just added: the
                                // warm-up was not stored and must not be
                                // presented as a saved session.
                                warm_up_sessions
                                    .update(|items| items.retain(|item| item.id != warm_up_id));
                                history_write_error.set(Some(format!(
                                    "This warm-up was not saved: {}. It will be lost if you reload.",
                                    js_error_message(&error)
                                )));
                            }
                        }
                    });
                }
                // Rendering the dialog again (or a retried finish) must not add
                // a second point for the same completed run.
                warm_up_sessions.update(|items| {
                    if !items.iter().any(|item| item.id == record.id) {
                        items.push(record);
                        items.sort_by(|left, right| {
                            left.ended_at
                                .cmp(&right.ended_at)
                                .then_with(|| left.id.cmp(&right.id))
                        });
                    }
                });
            }
            result.set(Some(current));
            phase.set("complete".into());
            if auto_show_statistics.get_untracked() {
                // A warm-up is a live completed run, so its result dismisses
                // like any other performance result: a drum hit after the
                // grace dismisses it, and the next hit continues with the
                // established perform-again semantics.
                result_dismiss_after_ms.set(result_dismiss_deadline());
                result_modal_open.set(true);
                focus_result_close();
            }
            return;
        }
        if app_mode.get_untracked() == AppMode::Practice {
            result.set(None);
            phase.set("complete".into());
            return;
        }
        let previous = history
            .get_untracked()
            .iter()
            .filter(|session| {
                session.exercise_hash == current.exercise_hash
                    && (session.bpm - current.bpm).abs() < 0.01
                    && session.input_mode == current.input_mode
                    && session.scoring_version == current.scoring_version
                    && (session.tolerance_ms - current.tolerance_ms).abs() < 0.01
            })
            .max_by(|a, b| a.ended_at.cmp(&b.ended_at))
            .cloned();
        comparison
            .set(previous.and_then(|item| Some(current.summary.score? - item.summary.score?)));
        // Publish the record optimistically so the result view can compare it
        // with its own history, then reconcile with the durable store (issue
        // 776). A rejected write removes it again and reports the failure,
        // because an unsaved run must not be counted as stored history.
        history.update(|items| items.push(current.clone()));
        let fresh_stars = current.stars();
        let show_statistics = auto_show_statistics.get_untracked();
        let advance_cancel = cancel_for_finish.clone();
        let advance_show = show_for_finish.clone();
        let advance_start = start_for_finish.clone();
        let origin = learning_path_origin.get_untracked();
        match serde_wasm_bindgen::to_value(&current) {
            Ok(value) => {
                let saved_id = current.id.clone();
                spawn_local(async move {
                    match JsFuture::from(save_session(value)).await {
                        Ok(_) => {
                            history_write_error.set(None);
                            // A slow IndexedDB write must not resurrect a
                            // countdown after the player dismissed the result
                            // or loaded a different exercise in the meantime.
                            if show_statistics
                                && result_modal_open.get_untracked()
                                && result
                                    .get_untracked()
                                    .as_ref()
                                    .is_some_and(|record| record.id == saved_id)
                                && learning_path_origin.get_untracked() == origin
                            {
                                pathway_advance::arm_after_result(
                                    pathway_advance::PathAdvanceArmInputs {
                                        fresh_stars,
                                        history: history.get_untracked(),
                                        learning_path_origin: origin,
                                        cancel: advance_cancel,
                                        show: advance_show,
                                        target: path_advance_target,
                                        start: advance_start,
                                    },
                                );
                            }
                        }
                        Err(error) => {
                            history.update(|items| items.retain(|item| item.id != saved_id));
                            history_write_error.set(Some(format!(
                                "This performance was not saved: {}. It will be lost if you reload.",
                                js_error_message(&error)
                            )));
                        }
                    }
                });
            }
            Err(error) => {
                history.update(|items| items.retain(|item| item.id != current.id));
                history_write_error.set(Some(format!(
                    "This performance could not be saved: {error}. It will be lost if you reload."
                )));
            }
        }
        result.set(Some(current));
        phase.set("complete".into());
        if show_statistics {
            result_dismiss_after_ms.set(result_dismiss_deadline());
            result_modal_open.set(true);
            focus_result_close();
        } else {
            result_dismiss_after_ms.set(f64::INFINITY);
            cancel_for_finish();
        }
    });

    let frame_holder: CallbackSlot<FrameCallback> = Rc::new(RefCell::new(None));
    let done_holder: CallbackSlot<DoneCallback> = Rc::new(RefCell::new(None));
    // Keeps the adaptive boundary-handoff callback alive for the active run
    // (issue 127); a dropped wasm closure would be garbage-collected before
    // the transport handoff fires.
    let handoff_holder: CallbackSlot<DoneCallback> = Rc::new(RefCell::new(None));
    let launch_holder: LaunchSlot = Rc::new(RefCell::new(None));
    // #362: the focused trial continues at the settled attempt boundary
    // through the shared execution start. These handles are cloned into the
    // launch/done closures so the originals stay available to the UI.
    let trial_session_for_done = trial_session.clone();
    let start_holder_for_done = start_holder.clone();
    let auto_restart_holder_for_launch = auto_restart_holder.clone();
    let adaptive_advance_holder_for_launch = adaptive_advance_holder.clone();
    let trial_advance_holder_for_launch = trial_advance_holder.clone();
    let trial_placeholder_stage_for_launch = trial_placeholder_stage.clone();
    let trial_pending_for_launch = trial_pending.clone();
    let adaptive_session_for_launch = adaptive_session_active;
    let filler_sequence_slot_for_launch = filler_sequence_slot.clone();
    let filler_active_for_launch = placeholder_is_filler.clone();
    let run_metronome_for_launch = run_metronome.clone();
    let drained_metronome_for_launch = drained_metronome.clone();
    let input_setup_evidence_for_launch = input_setup_evidence;
    let drained_input_revision_for_launch = drained_input_revision.clone();
    let launch_run: LaunchRun = {
        let finish_run = finish_run.clone();
        let frame_holder = frame_holder.clone();
        let done_holder = done_holder.clone();
        let launch_holder = launch_holder.clone();
        let scoring_for_launch = scoring_engine.clone();
        let presenter_frame = presenter.clone();
        let timing_trend_for_frame = timing_trend.clone();
        let timing_trend_for_done = timing_trend.clone();
        let timing_trend_for_handoff = timing_trend.clone();
        let drain_slot_for_launch = drain_slot.clone();
        let drain_slot_for_handoff = drain_slot.clone();
        let adaptive_controller_for_handoff = adaptive_controller.clone();
        let pending_launch_for_handoff = pending_launch.clone();
        let start_holder_for_handoff = start_holder.clone();
        let trial_session_for_launch = trial_session.clone();
        let diagnosis_state_for_launch = diagnosis_state.clone();
        let diagnosis_policy_for_launch = diagnosis_policy.clone();
        let diagnosis_attempt_for_launch = diagnosis_attempt.clone();
        let diagnosis_prompt_for_launch = diagnosis_prompt;
        let diagnosis_dismissed_for_launch = diagnosis_dismissed_key;
        let diagnosis_run_dismissed_for_launch = diagnosis_run_dismissed;
        let trial_session_for_launch_diagnosis = trial_session_for_launch.clone();
        let trial_begin_for_launch = trial_begin_holder.clone();
        let pending_trial_for_launch = pending_trial_recommendation.clone();
        Rc::new(move |offset, count_beats, immediate, continuation| {
            // Claim the run before any callback registration: a stale
            // callback from the replaced run can already be queued (the
            // audio teardown inside start_audio flushes a pending scoring
            // tick synchronously), and it must see its own generation as
            // superseded.
            let generation = run_generation.get_untracked() + 1;
            run_generation.set(generation);
            phase.set(if count_beats > 0.0 {
                "count_in".into()
            } else {
                "starting".into()
            });
            // Each new run starts diagnostically clean; the flag is set when
            // the scoring/UI tick is disabled while a run is active.
            diagnostic_run_invalid.set(false);
            progress.set(offset - count_beats);
            timeline_beat.set(offset - count_beats);
            let current_exercise = exercise.get_untracked();
            let bar_beats = beats_per_bar(&current_exercise);
            let exercise_length = exercise_beats(&current_exercise);
            // An assessment placeholder successor (issue 158) is a one-bar
            // filler scope; launch_run consumes the override so the attempt
            // that replaces the filler keeps the decided scope.
            let sequence = filler_sequence_slot_for_launch
                .borrow_mut()
                .take()
                .unwrap_or_else(|| bar_sequence.get_untracked());
            let range_start = sequence.origin();
            let repetition = Repetition::from_loops(loops.get_untracked());
            let configured_loops = repetition.transport_loops(CONTINUOUS_LOOP_CHUNK);
            let total = range_start + sequence.length() * configured_loops as f64;
            let repeat_enabled = repeat_bar_until_good.get_untracked();
            let (segment_start, segment_end) = if repeat_enabled {
                repeat_bar_segment(offset, bar_beats, total)
            } else {
                (offset, total)
            };
            // Repeat the first source bar on the transport timeline directly
            // after this attempt. The filler occupies exactly one bar from
            // the old boundary, even when the assessment covered many bars.
            let filler_sequence = BarSequence::new(
                &current_exercise,
                &[(range_start / bar_beats).floor() as usize],
            );
            let filler_sequence = filler_sequence.with_origin(segment_end);
            let filler_sequence_for_handoff = Arc::new(filler_sequence);
            let filler_expected_for_handoff = Arc::<[ScoringHit]>::from(
                expanded_sequence_scoring_hits(&current_exercise, &filler_sequence_for_handoff, 1),
            );
            let scoring_expected: Arc<[ScoringHit]> = if repeat_enabled {
                Arc::from(scoring_hits_in_bar(
                    run_expected.get_untracked().as_ref(),
                    segment_start,
                    segment_end,
                ))
            } else {
                run_expected.get_untracked()
            };
            let resuming = paused_run_start_ms.get_untracked().is_some();
            if !resuming {
                scoring_for_launch.borrow_mut().take();
                // A fresh (non-resumed) run invalidates any retained ledger
                // from a previous attempt: its boundary drain no longer has a
                // transport frame owner. A seamless continuation keeps it: the
                // retained ledger belongs to the attempt that just handed off
                // and this launch is its placeholder successor (issue 158).
                if !continuation {
                    drain_slot_for_launch.borrow_mut().take();
                }
            }
            active_segment_start.set(segment_start);
            let tempo_map =
                expanded_sequence_tempo_map(&current_exercise, &sequence, configured_loops);
            if !immediate {
                runtime_tempo_map.set(scaled_sequence_tempo_map(
                    &current_exercise,
                    &sequence,
                    configured_loops,
                    bpm.get_untracked(),
                ));
            }
            let tempo_events = tempo_map
                .iter()
                .map(|change| serde_json::json!({"beat":change.beat,"bpm":change.bpm}))
                .collect::<Vec<_>>();
            let reference_notes = if !snare_muted.get_untracked()
                && snare_reference_mode.get_untracked() == "notes"
            {
                reference_drum_notes(run_expected.get_untracked().as_ref(), offset, segment_end)
            } else {
                Vec::new()
            };
            let final_source_bpm = tempo_map
                .iter()
                .take_while(|change| change.beat <= segment_end + 0.000_001)
                .last()
                .map(|change| change.bpm)
                .unwrap_or(current_exercise.tempo_bpm);
            let final_effective_bpm =
                final_source_bpm * bpm.get_untracked() / current_exercise.tempo_bpm.max(1.0);
            let scoring_tail_beats = (SCORING_TAIL_MS + latency_ms.get_untracked().max(0.0))
                * final_effective_bpm
                / 60_000.0;
            // A focused trial keeps the transport alive to the boundary so the
            // next pass can be adopted seamlessly instead of restarting on a
            // fresh clock.
            let trial_owns_transport = trial_session_for_launch
                .borrow()
                .as_ref()
                .is_some_and(|session| session.stage() != TrialStage::Finished);
            let continuation_candidate =
                adaptive_session_for_launch.get_untracked() || trial_owns_transport;
            // The click for this run is scheduled from these values; keep it
            // and the input identity with the run for honest attempt
            // observations. Input is captured here, not at settlement,
            // because the learner can change MIDI ports during playback.
            let click_audibility = ClickAudibility::new(
                click_mix.get_untracked(),
                beat_pattern.get_untracked(),
                gap_cycle.get_untracked(),
                click_volume.get_untracked(),
            );
            let coach_click = {
                let mut controller = adaptive_controller_for_handoff.borrow_mut();
                let adaptive = adaptive_session_for_launch.get_untracked();
                if adaptive && let Some(session) = controller.as_mut() {
                    session.set_click_audibility(click_audibility);
                }
                controller
                    .as_ref()
                    .filter(|_| adaptive)
                    .and_then(AdaptiveSession::requested_click)
            };
            let (click_enabled, click_subdivision) = if let Some((support, steps)) = coach_click {
                (support != MetronomeSupport::Off, steps.max(1))
            } else {
                (
                    metronome.get_untracked(),
                    Subdivision::from_stored(subdivision.get_untracked()).steps(),
                )
            };
            run_metronome_for_launch.set((
                diagnosis_metronome_support(click_enabled, click_subdivision),
                click_subdivision,
            ));
            input_setup_evidence_for_launch.set(
                input_setup_evidence_for_launch.get_untracked().launch(
                    input_setup_revision(
                        selected_midi_input_id().as_deref(),
                        &midi_bindings.get_untracked(),
                    ),
                    resuming,
                ),
            );
            // #444: ordinary continuous practice observes each musical
            // repetition as it settles. The tracker reads the authoritative
            // scorer; it adds no scheduler and no second ledger.
            let expected_per_repetition =
                expanded_sequence_scoring_hits(&current_exercise, &sequence, 1).len();
            let continuous_diagnosis = if !repeat_enabled
                && repetition == Repetition::Continuous
                && app_mode.get_untracked() == AppMode::Practice
                && adaptive_mode.get_untracked()
                && !adaptive_session_for_launch.get_untracked()
                && !trial_owns_transport
                && expected_per_repetition > 0
                && diagnosis_policy_for_launch.borrow().preference() == DiagnosisPreference::Enabled
            {
                let launch_bpm = bpm.get_untracked();
                Some(Rc::new(RefCell::new(ContinuousRepetitionDiagnosis {
                    context: RepetitionDiagnosisContext {
                        exercise: current_exercise.id.clone(),
                        content_hash: current_exercise.content_hash.clone(),
                        selected_track: current_exercise.selected_track,
                        performed_bars: sequence.bars().to_vec(),
                        patterns: bar_patterns(&current_exercise, sequence.bars()),
                        conditions: PracticeConditions {
                            bpm: launch_bpm,
                            metronome: run_metronome_for_launch.get().0,
                            practice_tolerance_ms: precision_tolerance.get_untracked(),
                            context_cap_ms: context_cap_ms(
                                &current_exercise.hits,
                                launch_bpm,
                                &current_exercise.tempo_map,
                            ),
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
                            click_subdivision,
                            input_revision: input_setup_evidence_for_launch
                                .get_untracked()
                                .revision(),
                            scoring_version: SCORING_VERSION,
                        },
                        bar_beats,
                        sequence_origin: sequence.origin(),
                        sequence_length: sequence.length(),
                        expected_per_repetition,
                        // The scorer's origin is only known once the run
                        // starts; the first frame fills it in.
                        origin_ms: 0.0,
                        bpm: launch_bpm,
                        tempo_map: runtime_tempo_map.get_untracked(),
                    },
                    next: 0,
                    match_ms: DEFAULT_MATCH_MS,
                })))
            } else {
                None
            };
            let continuous_diagnosis_for_frame = continuous_diagnosis.clone();
            let continuous_diagnosis_for_done = continuous_diagnosis.clone();
            // D5: the gap cycle is frozen per launch. The cycle is a function
            // of executed bars counted from the session's first bar
            // (displayRangeStart), which the bridge derives itself from the
            // launch options: fresh starts and resets begin at the first
            // bar, resumes and repeat relaunches continue from the bar they
            // begin in (a mid-bar resume keeps the paused bar's phase), and
            // a seamless continuation adopts the running transport at a
            // musical boundary with its own range beginning there, so its
            // cycle restarts at its first bar and the boundary click always
            // sounds.
            let gap = gap_cycle.get_untracked().clamped();
            // The session's carried executed bars: fresh starts and resets
            // zero it, repeat attempts and chunk relaunches accumulate into
            // it, and a resume keeps it. The launch reads it without
            // consuming, so accumulated history survives across attempts. A
            // seamless continuation adopts the transport with its own range
            // beginning at the boundary and restarts its cycle there by
            // design (its first bar is audible, keeping the seam safe).
            let gap_bar_origin = if continuation {
                0
            } else {
                carried_gap_bars.get_untracked()
            };
            let gap_launch = serde_json::json!({
                "audibleBars": gap.audible_bars,
                "quietBars": gap.quiet_bars,
                "enabled": gap.enabled,
                "quietVolume": gap.quiet_volume,
                "hideVisual": gap.hide_visual,
                "barOrigin": gap_bar_origin,
            });
            active_gap.set(GapFeedbackContext {
                cycle: gap,
                bar_origin: gap_bar_origin,
            });
            let options=json_compatible(&serde_json::json!({"bpm":bpm.get_untracked(),"sourceBpm":current_exercise.tempo_bpm,"tempoMap":tempo_events,"countInBeats":count_beats,"meter":bar_beats,"exerciseBeats":exercise_length,"displayRangeStart":range_start,"displayRangeBeats":sequence.length(),"displayBars":sequence.bars(),"totalBeats":segment_end,"offsetBeat":offset,"immediate":immediate,"continuation":continuation,"continuationCandidate":continuation_candidate,"subdivision":click_subdivision,"metronome":click_enabled,"timbre":timbre.get_untracked(),"clickMix":serde_json::to_value(click_mix.get_untracked()).unwrap_or(serde_json::Value::Null),"beatPattern":beat_pattern.get_untracked().codes(),"gap":gap_launch,"referenceNotes":reference_notes,"scoringTailBeats":scoring_tail_beats})).unwrap_or(JsValue::NULL);
            let origin_set = Rc::new(Cell::new(false));
            let tracking_started = Rc::new(Cell::new(false));
            let initial_visible_loop = sequence.repetition_at(offset);
            visible_loop_index.set(initial_visible_loop);
            let scoring_for_frame = scoring_for_launch.clone();
            let technique_drill_for_frame = technique_drill;
            let frame_sequence = sequence.clone();
            let gap_for_frame = GapFeedbackContext {
                cycle: gap,
                bar_origin: gap_bar_origin,
            };
            let last_scoring_revision = Cell::new(u64::MAX);
            let drain_for_frame = drain_slot_for_launch.clone();
            let pending_launch_for_frame = pending_launch_for_launch.clone();
            let advance_holder_for_drain = adaptive_advance_holder_for_launch.clone();
            let trial_for_drain = trial_session_for_launch.clone();
            let trial_advance_for_drain = trial_advance_holder_for_launch.clone();
            let drained_metronome_for_drain = drained_metronome_for_launch.clone();
            let drained_input_revision_for_drain = drained_input_revision_for_launch.clone();
            // One presenter clone per run: the frame and done closures own it
            // for the lifetime of the run.
            let presenter_frame = presenter_frame.clone();
            let presenter_done = presenter_frame.clone();
            let scoring_for_handoff = scoring_for_launch.clone();
            let presenter_for_handoff = presenter_done.clone();
            let advance_holder_for_handoff = adaptive_advance_holder_for_launch.clone();
            let diagnosis_state_for_frame = diagnosis_state_for_launch.clone();
            let diagnosis_policy_for_frame = diagnosis_policy_for_launch.clone();
            let diagnosis_attempt_for_frame = diagnosis_attempt_for_launch.clone();
            let trial_session_for_frame_diagnosis = trial_session_for_launch_diagnosis.clone();
            let trial_begin_for_frame = trial_begin_for_launch.clone();
            let pending_trial_for_frame = pending_trial_for_launch.clone();
            let timing_trend_for_frame = timing_trend_for_frame.clone();
            let auto_restart_for_frame = auto_restart_holder_for_launch.clone();
            let frame = Closure::wrap(Box::new(
                move |beat: f64, now: f64, start: f64, origin_correction_ms: f64| {
                    // Tone can still deliver a frame callback that was already
                    // scheduled when the pause stopped the transport. A paused
                    // run must score, commit or advance nothing; worse, treating
                    // such a straggler as a resume frame would consume the
                    // resume marker (paused_run_start_ms), so the actual resume
                    // launched as a fresh run, discarded the preserved scorer and
                    // re-scored already-decided notes over confirmed feedback.
                    if phase.get_untracked() == "paused" {
                        return;
                    }
                    // A callback from a replaced run must do nothing at all: the
                    // deferred scoring tick that stop_audio() flushes belongs to
                    // the old run, and a new launch may already have claimed the
                    // generation before that flush runs.
                    if run_generation.get_untracked() != generation {
                        return;
                    }
                    let score_tempo_map = runtime_tempo_map.get_untracked();
                    let scoring_bpm = score_tempo_map
                        .first()
                        .map(|change| change.bpm)
                        .unwrap_or(bpm.get_untracked());
                    // Retained previous attempt ledger (issue 158): drive the
                    // attempt that handed off across the boundary on the same
                    // transport frames. Its event frontier advances here, its
                    // settled notes emit feedback, and once every expected note
                    // is settled its summary finally drives the adaptive
                    // decision - never an incomplete one at the handoff itself.
                    if drain_for_frame.borrow().is_some() {
                        let Some(mut ledger) = drain_for_frame.borrow_mut().take() else {
                            return;
                        };
                        let watermark =
                            now - latency_ms.get_untracked().max(0.0) - SCORING_DELIVERY_GRACE_MS;
                        let mut scoring_error = None;
                        let mut drained = false;
                        match ledger.scorer.advance_event_time(watermark) {
                            Ok(()) => {
                                if ledger.scorer.revision() != ledger.last_revision.get() {
                                    ledger.last_revision.set(ledger.scorer.revision());
                                    match ledger.scorer.take_feedback_update() {
                                        Ok(feedback) => {
                                            let update = live_feedback_from_scoring(
                                                &feedback,
                                                &ledger.sequence,
                                                scoring_bpm,
                                                &score_tempo_map,
                                                ledger.origin_ms,
                                                latency_ms.get_untracked(),
                                                ledger.gap,
                                            );
                                            // The retained attempt settled these
                                            // notes now; show them even though the
                                            // running successor owns the visible
                                            // loop iteration. Every merged
                                            // judgement's event id is recorded so
                                            // the outgoing attempt's tail feedback
                                            // can be erased exactly when its
                                            // summary is complete (issue 278 A).
                                            ledger.settled_event_ids.extend(
                                                update.iter().filter_map(|judgement| {
                                                    judgement.event_id.clone()
                                                }),
                                            );
                                            presenter_frame.merge(update, |_| false);
                                        }
                                        Err(error) => scoring_error = Some(error),
                                    }
                                }
                                let scoring_settled = ledger.scorer.unsettled_expected() == 0;
                                // The musical boundary and settled scoring are
                                // separate signals: the transport may reach the
                                // attempt's end while its scoring tail still
                                // drains. Decide only when both hold.
                                let musical_boundary = beat >= offset - 0.000_001;
                                drained = ledger.completion.decision_ready(scoring_settled)
                                    && musical_boundary;
                            }
                            Err(error) => scoring_error = Some(error),
                        }
                        if let Some(error) = scoring_error {
                            set_practice_active(false);
                            phase.set("error".into());
                            import_error.set(Some(format!(
                                "Scoring stopped to preserve reliable results: {error}"
                            )));
                            stop_audio();
                            return;
                        }
                        if drained {
                            match ledger.scorer.finish() {
                                Ok(summary) => {
                                    let drained_ids = std::mem::take(&mut ledger.settled_event_ids);
                                    let drained_metronome = ledger.metronome;
                                    let completed_timing = ledger.completed_timing;
                                    let drained_input_revision =
                                        ledger.input_setup_evidence.revision();
                                    drop(ledger);
                                    let trial_owns_drain =
                                        trial_for_drain.borrow().as_ref().is_some_and(|session| {
                                            session.stage() != TrialStage::Finished
                                        }) && !adaptive_session_for_launch.get_untracked();
                                    let advance = if trial_owns_drain {
                                        trial_advance_for_drain.borrow().as_ref().cloned()
                                    } else {
                                        advance_holder_for_drain.borrow().as_ref().cloned()
                                    };
                                    if let Some(advance) = advance {
                                        // The attempt that just settled
                                        // launched with this support; its
                                        // successor may already be running
                                        // with another. Consuming it at the
                                        // start of either advance keeps the
                                        // observation attached to the right
                                        // attempt.
                                        drained_metronome_for_drain.set(Some(drained_metronome));
                                        drained_input_revision_for_drain
                                            .set(Some(drained_input_revision));
                                        advance(summary, true, completed_timing);
                                    }
                                    if phase.get_untracked() == "coach_finished" {
                                        return;
                                    }
                                    // A completed session stops the transport; no
                                    // closure of this superseded run may finish or
                                    // re-decide it afterwards.
                                    if !adaptive_session_for_launch.get_untracked()
                                        && !trial_owns_drain
                                    {
                                        run_generation.set(run_generation.get_untracked() + 1);
                                        return;
                                    }
                                    // Issue 278 (A): the outgoing attempt's settled
                                    // tail feedback was merged onto these frames
                                    // during the drain and the attempt that owns it
                                    // is now complete. On a same-bar repeat the
                                    // confirmed placeholder continues as the new
                                    // attempt, so erase exactly those judgements:
                                    // every note of the new attempt begins
                                    // unjudged, while the successor's own hits
                                    // (keyed separately) stay visible.
                                    presenter_frame.remove_event_ids(&drained_ids);
                                }
                                Err(error) => {
                                    set_practice_active(false);
                                    phase.set("error".into());
                                    import_error.set(Some(format!(
                                    "Scoring could not finish the adaptive attempt safely: {error}"
                                )));
                                    stop_audio();
                                    return;
                                }
                            }
                        } else {
                            // Not drained yet: the retained ledger keeps
                            // ownership of its remaining boundary events.
                            *drain_for_frame.borrow_mut() = Some(ledger);
                        }
                    }
                    let session_start =
                        session_start_ms_at_beat(start, offset, scoring_bpm, &score_tempo_map);
                    let mut origin_rebased = false;
                    if let Some(previous_start) = paused_run_start_ms.get_untracked() {
                        observed.update(|hits| {
                            rebase_hits_for_resume(hits, previous_start, session_start)
                        });
                        if let Some(scorer) = scoring_for_frame.borrow_mut().as_mut() {
                            scorer.rebase_origin(session_start);
                        }
                        paused_run_start_ms.set(None);
                        origin_rebased = true;
                    }
                    // One-shot cold-start origin reconciliation (issue 347 F1):
                    // the bridge re-projected the first practice beat from the now
                    // usable output correlation and reports the difference. The
                    // origin is corrected for the whole run (the scorer owns the
                    // authoritative expected-note timeline), so every expected
                    // target, the watermark and retained hits move together.
                    // A resume in this frame already rebased from the preserved
                    // origin; rebasing again from the stale run_start_ms would
                    // double-shift, and the resumed run was re-pinned warm.
                    let mut origin_corrected = false;
                    if !origin_rebased
                        && origin_correction_ms.is_finite()
                        && origin_correction_ms != 0.0
                    {
                        let previous_start = run_start_ms.get_untracked();
                        observed.update(|hits| {
                            rebase_hits_for_resume(hits, previous_start, session_start)
                        });
                        if let Some(scorer) = scoring_for_frame.borrow_mut().as_mut() {
                            scorer.rebase_origin(session_start);
                        }
                        origin_corrected = true;
                    }
                    // A tempo change during the count-in moves the transport's
                    // first practice beat (the bridge re-projects the remaining
                    // count on the output clock), and nothing has been played
                    // yet, so follow the anchor instead of pinning the origin to
                    // the pre-change projection. After beat `offset` the origin
                    // stays pinned for mid-run changes.
                    let mut count_in_rebased = false;
                    if !origin_rebased && !origin_corrected && beat < offset - 0.000_001 {
                        let scorer_origin = scoring_for_frame
                            .borrow()
                            .as_ref()
                            .map(IncrementalScorer::origin_ms);
                        if let Some(next_origin) =
                            count_in_origin_shift(true, scorer_origin, session_start)
                        {
                            let previous_origin = scorer_origin.unwrap_or(next_origin);
                            observed.update(|hits| {
                                rebase_hits_for_resume(hits, previous_origin, next_origin)
                            });
                            if let Some(scorer) = scoring_for_frame.borrow_mut().as_mut() {
                                scorer.rebase_origin(next_origin);
                            }
                            // The canonical origin of a repeated attempt follows
                            // the rebase so accepted hits are normalised to the
                            // same timeline as the scorer.
                            if repeat_enabled && origin_set.get() {
                                practice_origin_ms.update(|canonical| {
                                    *canonical += next_origin - previous_origin
                                });
                            }
                            count_in_rebased = true;
                        }
                    }
                    // One origin for the scorer, the watermark, the feedback
                    // mapping and run_start_ms. A tempo change only retimes the
                    // map; without an explicit rebase the origin stays pinned so
                    // all of them keep agreeing.
                    let scorer_origin = scoring_for_frame
                        .borrow()
                        .as_ref()
                        .map(IncrementalScorer::origin_ms);
                    let frame_origin = frame_origin_ms(
                        scorer_origin,
                        session_start,
                        origin_rebased || origin_corrected || count_in_rebased,
                    );
                    if !technique_drill_for_frame.get_untracked()
                        && scoring_for_frame.borrow().is_none()
                    {
                        *scoring_for_frame.borrow_mut() = Some(IncrementalScorer::from_shared(
                            scoring_expected.clone(),
                            scoring_bpm,
                            frame_origin,
                            ScoringConfig {
                                perfect_ms: excellent_ms.get_untracked(),
                                good_ms: on_time_ms.get_untracked(),
                                ..ScoringConfig::default()
                            },
                            &score_tempo_map,
                        ));
                    }
                    // The run origin is constant during a run: skip the signal
                    // write when unchanged so the 30 Hz tick does not churn
                    // reactivity on devices with a tight frame budget.
                    if run_start_ms.get_untracked() != frame_origin {
                        run_start_ms.set(frame_origin);
                    }
                    // A continuation run (issue 127) is live slightly before its
                    // first downbeat; its negative-axis beats are projected onto
                    // the previous bar's tail so the playhead continues through
                    // the bar end and wraps at the boundary instead of rewinding
                    // or freezing at the seam.
                    let visible_beat = if continuation && beat < 0.0 {
                        segment_end + beat
                    } else {
                        beat.min(segment_end - 0.000_001)
                    };
                    progress.set(visible_beat);
                    // Every ~30 Hz transport tick updates the timeline so the
                    // progress line advances continuously with the musical clock
                    // instead of stepping at the former 10 Hz throttle boundaries;
                    // the per-tick write costs one composited transform update.
                    timeline_beat.set(visible_beat);
                    if repeat_enabled
                        && !origin_set.replace(true)
                        && accepted_observed.get_untracked().is_empty()
                    {
                        practice_origin_ms.set(frame_origin);
                    }
                    if beat >= offset - 0.000_001
                        && matches!(phase.get_untracked().as_str(), "count_in" | "starting")
                    {
                        phase.set("running".into());
                    }
                    if beat >= offset - 0.000_001 && !tracking_started.replace(true) {
                        set_practice_active(true);
                    }
                    if !repeat_enabled && beat >= range_start {
                        let current_visible_loop = frame_sequence.repetition_at(beat);
                        if current_visible_loop > visible_loop_index.get_untracked()
                            && beat < total - 0.000_001
                        {
                            // A diagnosis accepted while looping starts at
                            // this musical boundary, never mid-bar. The live
                            // run is stopped first; the existing execution
                            // start then owns the focused cycle.
                            let pending = pending_trial_for_frame.borrow_mut().take();
                            if let Some(recommendation) = pending {
                                if let Some(begin) =
                                    trial_begin_for_frame.borrow().as_ref().cloned()
                                {
                                    stop_audio();
                                    spawn_local(async move { begin(recommendation) });
                                    return;
                                }
                                *pending_trial_for_frame.borrow_mut() = Some(recommendation);
                            }
                            visible_loop_index.set(current_visible_loop);
                            // The scorer continues across iterations; only reset
                            // the renderer projection so a previous loop cannot
                            // leave stale notation colours or unbounded markers.
                            presenter_frame.replace(vec![]);
                            presenter_frame.mark_clean();
                            clear_score_feedback_preserve_viewport();
                        }
                    }
                    if beat >= offset - 0.000_001 && !technique_drill_for_frame.get_untracked() {
                        let watermark = (frame_origin
                            + elapsed_ms_at_beat(beat, scoring_bpm, &score_tempo_map))
                        .min(now)
                            - latency_ms.get_untracked().max(0.0)
                            - SCORING_DELIVERY_GRACE_MS;
                        let scoring_result = {
                            let mut scoring = scoring_for_frame.borrow_mut();
                            let scorer = scoring.as_mut().expect("scorer initialized above");
                            scorer.advance_event_time(watermark).and_then(|_| {
                                let revision = scorer.revision();
                                if revision == last_scoring_revision.get() {
                                    Ok(None)
                                } else {
                                    last_scoring_revision.set(revision);
                                    scorer.take_feedback_update().map(Some)
                                }
                            })
                        };
                        match scoring_result {
                            Ok(Some(feedback)) => {
                                if auto_reset_on_miss.get_untracked()
                                    && observed.with_untracked(|hits| {
                                        first_two_note_missed(
                                            &feedback,
                                            run_expected.get_untracked().as_ref(),
                                            hits,
                                            latency_ms.get_untracked(),
                                        )
                                    })
                                    && let Some(restart) =
                                        auto_restart_for_frame.borrow().as_ref().cloned()
                                {
                                    restart();
                                    return;
                                }
                                // The successor's own settled results; the
                                // retained outgoing attempt drains separately
                                // above and is deliberately not fed here.
                                timing_trend_for_frame.observe_update(&feedback, false);
                                let mut update = live_feedback_from_scoring(
                                    &feedback,
                                    &frame_sequence,
                                    scoring_bpm,
                                    &score_tempo_map,
                                    frame_origin,
                                    latency_ms.get_untracked(),
                                    gap_for_frame,
                                );
                                if !repeat_enabled {
                                    let iteration = visible_loop_index.get_untracked();
                                    update.retain(|judgement| {
                                        judgement.iteration.is_none_or(|value| value >= iteration)
                                    });
                                }
                                // While a decided successor launch is deferred to
                                // the placeholder's own boundary (issue 158
                                // review), the placeholder's filler bar is
                                // unscored by design: its judgements would be
                                // shown for one bar and then erased by the
                                // decided attempt's start, so they are not
                                // merged.
                                let deferred_filler_bar =
                                    pending_launch_for_frame.borrow().is_some();
                                // Keyed merge into the authoritative projection;
                                // the serialized commit below is the only
                                // presentation work for this frame.
                                if !deferred_filler_bar {
                                    presenter_frame.merge(update, |visible| {
                                        if !repeat_enabled {
                                            let iteration = visible_loop_index.get_untracked();
                                            let before = visible.len();
                                            visible.retain(|judgement| {
                                                judgement
                                                    .iteration
                                                    .is_none_or(|value| value == iteration)
                                            });
                                            before != visible.len()
                                        } else {
                                            false
                                        }
                                    });
                                }
                            }
                            Ok(None) => {}
                            Err(error) => {
                                set_practice_active(false);
                                phase.set("error".into());
                                import_error.set(Some(format!(
                                    "Scoring stopped to preserve reliable results: {error}"
                                )));
                                stop_audio();
                                return;
                            }
                        }
                    }
                    // #444: consume every completed musical repetition whose
                    // scoring tail has settled. Diagnosis reads the same
                    // authoritative ledger; it never re-scores or re-schedules.
                    if let Some(tracker) = &continuous_diagnosis_for_frame
                        && !technique_drill_for_frame.get_untracked()
                        && !adaptive_session_for_launch.get_untracked()
                        && !trial_session_for_frame_diagnosis
                            .borrow()
                            .as_ref()
                            .is_some_and(|session| session.stage() != TrialStage::Finished)
                    {
                        let scoring = scoring_for_frame.borrow();
                        if let Some(scorer) = scoring.as_ref() {
                            let mut tracker = tracker.borrow_mut();
                            if tracker.context.origin_ms == 0.0 {
                                tracker.context.origin_ms = scorer.origin_ms();
                            }
                            let summaries = tracker.settled(scorer, configured_loops as usize);
                            if !summaries.is_empty() {
                                record_repetition_summaries(
                                    &diagnosis_state_for_frame,
                                    &diagnosis_policy_for_frame,
                                    &diagnosis_attempt_for_frame,
                                    &DiagnosisPromptSignals {
                                        prompt: &diagnosis_prompt_for_launch,
                                        dismissed: &diagnosis_dismissed_for_launch,
                                        run_dismissed: &diagnosis_run_dismissed_for_launch,
                                        coach: &adaptive_mode,
                                    },
                                    &tracker.context,
                                    &summaries,
                                    true,
                                );
                            }
                        }
                    }
                    // One visual commit per frame: confirmation ticks and any
                    // hits scored since the previous frame share this single
                    // serialization instead of cloning and serializing the whole
                    // projection per hit.
                    if beat >= offset - 0.000_001
                        && let Some(judgement_values) = presenter_frame.take_commit()
                    {
                        // Feedback only: the deferred scoring tick runs after the
                        // frame's commit, so it must not reposition the playhead
                        // (the transport frame owns position and scrolling, and a
                        // post-commit beat would rewind it visibly). Same pattern
                        // as the MIDI input turn.
                        queue_score_feedback(judgement_values);
                    }
                },
            ) as Box<dyn FnMut(f64, f64, f64, f64)>);
            let done_finish = finish_run.clone();
            let timing_trend_for_done = timing_trend_for_done.clone();
            let timing_trend_for_handoff = timing_trend_for_handoff.clone();
            let repeat_launch = launch_holder.clone();
            let carried_gap_bars_for_repeat = carried_gap_bars;
            let carried_gap_bars_for_continuous = carried_gap_bars;
            let repetition_at_launch = sequence.clone();
            let sequence_for_repeat = sequence.clone();
            let trial_session_for_done = trial_session_for_done.clone();
            let start_holder_for_done = start_holder_for_done.clone();
            let scoring_for_done = scoring_for_launch.clone();
            let value = adaptive_advance_holder_for_launch.clone();
            let diagnosis_state_for_done = diagnosis_state_for_launch.clone();
            let diagnosis_policy_for_done = diagnosis_policy_for_launch.clone();
            let diagnosis_attempt_for_done = diagnosis_attempt_for_launch.clone();
            let trial_begin_for_done = trial_begin_for_launch.clone();
            let pending_trial_for_done = pending_trial_for_launch.clone();
            let technique_drill_for_done = technique_drill;
            let done = Closure::wrap(Box::new(move || {
                // A replaced run's completion must not finish the successor.
                if run_generation.get_untracked() != generation {
                    return;
                }
                // The attempt has settled. Clear its live trend at every
                // boundary, including a seamless handoff to the next pass,
                // without touching the transport. Results drained from the
                // outgoing attempt are routed separately and cannot relight
                // the successor's cue.
                timing_trend_for_done.reset_for(TimingTrendBoundary::AttemptComplete);
                set_practice_active(false);
                if technique_drill_for_done.get_untracked() {
                    observed.set(vec![]);
                    presenter_done.replace(vec![]);
                    live_matched_expected.set(HashSet::new());
                    scoring_for_done.borrow_mut().take();
                    clear_score_feedback_preserve_viewport();
                    done_finish();
                    technique_drill_for_done.set(false);
                    return;
                }
                if adaptive_session_active.get_untracked() {
                    let attempt_summary = {
                        let mut scoring = scoring_for_done.borrow_mut();
                        match scoring.as_mut().map(IncrementalScorer::finish) {
                            Some(Ok(summary)) => summary,
                            Some(Err(error)) => {
                                phase.set("error".into());
                                import_error.set(Some(format!(
                                    "Scoring could not finish the adaptive attempt safely: {error}"
                                )));
                                // The bridge left the continuous adaptive transport
                                // running for a successor launch that will not
                                // happen now.
                                stop_audio();
                                return;
                            }
                            None => {
                                phase.set("error".into());
                                import_error.set(Some(
                                    "Scoring state was unavailable for the adaptive attempt."
                                        .into(),
                                ));
                                stop_audio();
                                return;
                            }
                        }
                    };
                    observed.set(vec![]);
                    live_matched_expected.set(HashSet::new());
                    scoring_for_done.borrow_mut().take();
                    // #514: precision is policy-owned in an adaptive session.
                    // The completed attempt is observed by the learning
                    // session, which resolves the tolerance through the single
                    // authority; the legacy tracker is never advanced here.
                    let advance = value.borrow().as_ref().cloned();
                    if let Some(advance) = advance {
                        advance(
                            attempt_summary,
                            false,
                            timing_trend_for_done.completed_context(),
                        );
                    }
                    if phase.get_untracked() == "coach_finished" {
                        if let Some(values) = presenter_done.take_commit() {
                            queue_score_feedback(values);
                        }
                        flush_score_feedback();
                    } else {
                        presenter_done.replace(vec![]);
                        clear_score_feedback_preserve_viewport();
                    }
                    save_adaptive_settings();
                    return;
                }
                if !repeat_enabled {
                    let trial_active_now = trial_session_for_done
                        .borrow()
                        .as_ref()
                        .is_some_and(|session| session.stage() != TrialStage::Finished);
                    if app_mode.get_untracked() == AppMode::Practice
                        && repetition.completion() == ExecutionCompletion::Continuous
                        && !trial_active_now
                    {
                        // #444: settle the chunk's remaining repetitions before
                        // the scorer is discarded for the next chunk. Loops
                        // already consumed by the frame path are not repeated.
                        if let Some(tracker) = &continuous_diagnosis_for_done {
                            let mut scoring = scoring_for_done.borrow_mut();
                            if let Some(scorer) = scoring.as_mut() {
                                let origin_unknown = tracker.borrow().context.origin_ms == 0.0;
                                if origin_unknown {
                                    let origin = scorer.origin_ms();
                                    tracker.borrow_mut().context.origin_ms = origin;
                                }
                                match scorer.finish() {
                                    Ok(summary) => {
                                        let mut tracker = tracker.borrow_mut();
                                        let remaining =
                                            tracker.remaining(&summary, configured_loops as usize);
                                        record_repetition_summaries(
                                            &diagnosis_state_for_done,
                                            &diagnosis_policy_for_done,
                                            &diagnosis_attempt_for_done,
                                            &DiagnosisPromptSignals {
                                                prompt: &diagnosis_prompt_for_launch,
                                                dismissed: &diagnosis_dismissed_for_launch,
                                                run_dismissed: &diagnosis_run_dismissed_for_launch,
                                                coach: &adaptive_mode,
                                            },
                                            &tracker.context,
                                            &remaining,
                                            true,
                                        );
                                    }
                                    Err(error) => {
                                        phase.set("error".into());
                                        import_error.set(Some(format!(
                                            "Scoring could not finish the continuous attempt safely: {error}"
                                        )));
                                        run_generation.set(generation + 1);
                                        stop_audio();
                                        return;
                                    }
                                }
                            }
                        }
                        observed.set(vec![]);
                        presenter_done.replace(vec![]);
                        live_matched_expected.set(HashSet::new());
                        scoring_for_done.borrow_mut().take();
                        clear_score_feedback_preserve_viewport();
                        let pending = pending_trial_for_done.borrow_mut().take();
                        if let Some(recommendation) = pending {
                            if let Some(begin) = trial_begin_for_done.borrow().as_ref().cloned() {
                                begin(recommendation);
                                return;
                            }
                            *pending_trial_for_done.borrow_mut() = Some(recommendation);
                        }
                        // A continuous chunk relaunch continues the same
                        // session: every pass of the completed chunk was
                        // performed, so accumulate its bars (the transport
                        // restarts at the range origin, which is why the
                        // carried count exists at all).
                        carried_gap_bars_for_continuous.update(|carried| {
                            *carried += chunk_completed_bars(
                                sequence_for_repeat.bars().len(),
                                repetition_at_launch.repetition_at(segment_end - 0.000_001),
                            );
                        });
                        let next = repeat_launch.borrow().as_ref().cloned();
                        if let Some(launch) = next {
                            spawn_local(async move { launch(range_start, 0.0, true, false) });
                        }
                        return;
                    }
                    // #362: while a focused trial holds the practice-only
                    // tolerance, this ordinary-practice boundary re-applies
                    // the frozen value (safety cap included) before the
                    // settled attempt is observed, so the recorded conditions
                    // are the conditions actually used.
                    if let Some(held) = trial_precision_hold.get_untracked() {
                        let current_exercise = exercise.get_untracked();
                        let cap = context_cap_ms(
                            &current_exercise.hits,
                            bpm.get_untracked(),
                            &current_exercise.tempo_map,
                        );
                        if let Some(effective) = resolve_practice_tolerance(Some(held), None, cap) {
                            precision_tolerance.set(effective);
                        }
                    }
                    let pending = pending_trial_for_done.borrow_mut().take();
                    if let Some(recommendation) = pending {
                        if let Some(begin) = trial_begin_for_done.borrow().as_ref().cloned() {
                            begin(recommendation);
                            return;
                        }
                        *pending_trial_for_done.borrow_mut() = Some(recommendation);
                    }
                    done_finish();
                    // #362: continue the trial at the settled boundary instead
                    // of waiting for a manual Start. Focus returns to the same
                    // section and competence returns to the restored full
                    // context. With count-in off the running transport is
                    // adopted at the boundary; a configured count-in is an
                    // explicit restart.
                    let next = trial_session_for_done.borrow().as_ref().map(|session| {
                        (
                            session.stage(),
                            session.tempo().awaiting_choice(),
                            session
                                .attempts()
                                .last()
                                .is_none_or(|attempt| attempt.comparable),
                        )
                    });
                    let mut continued = false;
                    if let Some((stage, awaiting_choice, comparable)) = next
                        && trial_continues_after_attempt(Some(stage), awaiting_choice, comparable)
                        && let Some(start) = start_holder_for_done.borrow().as_ref().cloned()
                    {
                        let count_in = CountIn::from_stored(count_in.get_untracked());
                        let execution = if count_in.is_off() {
                            ExecutionStart::Seamless
                        } else {
                            ExecutionStart::restart(count_in)
                        };
                        spawn_local(async move { start(execution) });
                        continued = true;
                    }
                    if !continued && trial_session_for_done.borrow().is_some() {
                        // No successor adopted the transport that was kept
                        // alive for the handoff: release it.
                        stop_audio();
                    }
                    return;
                }
                let attempt_summary = {
                    let mut scoring = scoring_for_done.borrow_mut();
                    match scoring.as_mut().map(IncrementalScorer::finish) {
                        Some(Ok(summary)) => summary,
                        Some(Err(error)) => {
                            phase.set("error".into());
                            import_error.set(Some(format!(
                                "Scoring could not finish the practice attempt safely: {error}"
                            )));
                            return;
                        }
                        None => {
                            phase.set("error".into());
                            import_error.set(Some(
                                "Scoring state was unavailable for the practice attempt.".into(),
                            ));
                            return;
                        }
                    }
                };
                let sequence = bar_sequence.get_untracked();
                repeat_attempt_aggregate.update(|aggregate| {
                    aggregate.push(&attempt_summary, sequence.bar_beats(), sequence.bars())
                });
                let attempt_origin = run_start_ms.get_untracked();
                if confirmed_attempt_is_good(&attempt_summary, repeat_tolerance.get_untracked()) {
                    let canonical_origin = practice_origin_ms.get_untracked();
                    let accepted = observed
                        .get_untracked()
                        .into_iter()
                        .map(|mut hit| {
                            hit.timestamp_ms =
                                canonical_origin + (hit.timestamp_ms - attempt_origin);
                            hit
                        })
                        .collect::<Vec<_>>();
                    accepted_observed.update(|items| items.extend(accepted));
                    observed.set(vec![]);
                    presenter_done.mark_dirty();
                    live_matched_expected.set(HashSet::new());
                    scoring_for_done.borrow_mut().take();
                    bar_attempt.set(1);
                    if segment_end >= total - 0.000_001 {
                        observed.set(accepted_observed.get_untracked());
                        run_start_ms.set(canonical_origin);
                        done_finish();
                    } else {
                        presenter_done.replace(vec![]);
                        clear_score_feedback_preserve_viewport();
                        // Advancing to `segment_end` moves the timeline bar
                        // index itself, so the executed index already
                        // advanced — the carry must NOT add here (a passed
                        // bar is counted once, by the timeline move).
                        let next = repeat_launch.borrow().as_ref().cloned();
                        if let Some(launch) = next {
                            spawn_local(async move { launch(segment_end, 0.0, true, false) });
                        }
                    }
                } else {
                    observed.set(vec![]);
                    presenter_done.replace(vec![]);
                    live_matched_expected.set(HashSet::new());
                    scoring_for_done.borrow_mut().take();
                    bar_attempt.update(|attempt| *attempt += 1);
                    clear_score_feedback_preserve_viewport();
                    // A repeat-until-good retry re-performs the SAME
                    // timeline bar: the carry advances by one so the gap
                    // phase moves across attempts instead of every retry
                    // landing on the same executed index.
                    carried_gap_bars_for_repeat.update(|carried| {
                        *carried = carry_after_retry(*carried);
                    });
                    let next = repeat_launch.borrow().as_ref().cloned();
                    if let Some(launch) = next {
                        spawn_local(async move { launch(segment_start, 0.0, true, false) });
                    }
                }
            }) as Box<dyn FnMut()>);
            // Adaptive handoff (issue 127/158): the bridge invokes this
            // slightly before the attempt's musical boundary purely to
            // prepare the successor's seamless audio. The attempt's ledger
            // is only closed here when its results are already complete
            // (every expected note's decision frontier has passed).
            // Otherwise (issue 158) the ledger is retained with event
            // ownership through its actual end and matching tail, and it
            // drains on the successor's transport frames: a correctly timed
            // boundary hit can neither be finalized as missed nor discarded,
            // and the adaptive decision is made only from the complete
            // summary.
            let drain_for_handoff = drain_slot_for_handoff.clone();
            let launch_for_handoff = launch_holder.clone();
            let run_start_ms_for_handoff = run_start_ms;
            let run_metronome_for_handoff = run_metronome_for_launch.clone();
            let input_setup_evidence_for_handoff = input_setup_evidence_for_launch;
            let drained_metronome_for_handoff = drained_metronome_for_launch.clone();
            let drained_input_revision_for_handoff = drained_input_revision_for_launch.clone();
            let adaptive_controller_for_handoff = adaptive_controller_for_handoff.clone();
            let pending_launch_for_handoff = pending_launch_for_handoff.clone();
            let start_holder_for_handoff = start_holder_for_handoff.clone();
            let filler_sequence_for_handoff = filler_sequence_for_handoff.clone();
            let drain_sequence_for_handoff = sequence.clone();
            let filler_expected_for_handoff = filler_expected_for_handoff.clone();
            let filler_slot_for_handoff = filler_sequence_slot_for_launch.clone();
            let filler_active_for_handoff = filler_active_for_launch.clone();
            let trial_for_handoff = trial_session_for_launch.clone();
            let trial_advance_for_handoff = trial_advance_holder_for_launch.clone();
            let trial_placeholder_for_handoff = trial_placeholder_stage_for_launch.clone();
            let trial_pending_for_handoff = trial_pending_for_launch.clone();
            let handoff = Closure::wrap(Box::new(move || {
                if run_generation.get_untracked() != generation {
                    return;
                }
                let adaptive_active = adaptive_session_active.get_untracked();
                let trial_stage = trial_for_handoff.borrow().as_ref().map(TrialSession::stage);
                let trial_active = trial_stage.is_some_and(|stage| stage != TrialStage::Finished);
                // A focused trial owns the boundary when no adaptive session
                // does. It only continues here for a gapless pass (count-in
                // off); a configured count-in is an explicit restart that the
                // done path performs with its preparation beats.
                let trial_handoff = trial_active && !adaptive_active;
                if !adaptive_active && !trial_active {
                    return;
                }
                if trial_handoff && !CountIn::from_stored(count_in.get_untracked()).is_off() {
                    return;
                }
                // Only the focused stage hands off. A reassessment pass is the
                // final context attempt: its ordinary done path records the
                // performance result. The one exception is a stage change
                // already decided by a drain, which must launch at this
                // placeholder boundary.
                let trial_pending_waiting = trial_pending_for_handoff.borrow().is_some();
                if trial_handoff && trial_stage != Some(TrialStage::Focus) && !trial_pending_waiting
                {
                    return;
                }
                // Deferred changed attempt (issue 158): a boundary drain whose
                // decision changed the next attempt deferred its launch to
                // this handoff. Execute it here, where the still-running
                // transport adopts the decided attempt exactly at the musical
                // boundary, and this placeholder run's filler bar ends
                // unscored by design.
                if adaptive_active
                    && let Some(pending) = pending_launch_for_handoff.borrow_mut().take()
                {
                    run_generation.set(generation + 1);
                    bpm.set(pending.bpm.bpm());
                    adaptive_bars.set(Some(pending.bars.clone()));
                    let start_choice = validated_handoff_start(
                        &exercise.get_untracked(),
                        &drain_sequence_for_handoff,
                        segment_end,
                        &pending.bars,
                        pending.bpm,
                        pending.start,
                    );
                    if let Some(start) = start_holder_for_handoff.borrow().as_ref().cloned() {
                        spawn_local(async move {
                            if run_generation.get_untracked() == generation + 1 {
                                start(start_choice);
                            }
                        });
                    }
                    return;
                }
                // A trial stage change decided by a drain is applied at the
                // placeholder's own boundary, so the still-running transport
                // adopts the reassessment exactly on the downbeat.
                if trial_handoff
                    && let Some(start_choice) = trial_pending_for_handoff.borrow_mut().take()
                {
                    run_generation.set(generation + 1);
                    if let Some(start) = start_holder_for_handoff.borrow().as_ref().cloned() {
                        spawn_local(async move {
                            start(start_choice);
                        });
                    }
                    return;
                }
                let results_complete = scoring_for_handoff
                    .borrow()
                    .as_ref()
                    .map(IncrementalScorer::unsettled_expected);
                match results_complete {
                    Some(0) => {}
                    Some(_) => {
                        // Full-piece decisions with a configured count-in
                        // always restart the next attempt with that count-in.
                        // Keep this run alive through its scoring tail and
                        // let its done callback decide from complete results;
                        // an unscored seamless filler would appear as a
                        // spurious run before the required count-in.
                        // A finite Coach check can stop as soon as this
                        // result settles. Wait on the outgoing scorer's
                        // tail before launching anything the player could
                        // mistake for another pass. Settled handoffs still
                        // take the seamless path below.
                        if adaptive_active {
                            let session = adaptive_controller_for_handoff.borrow();
                            let count_in_on =
                                !CountIn::from_stored(count_in.get_untracked()).is_off();
                            if session.as_ref().is_some_and(|controller| {
                                controller.may_finish_at_next_boundary()
                                    || (count_in_on && !controller.repeats_focus_at_next_boundary())
                            }) {
                                return;
                            }
                        }
                        // Incomplete results at the handoff (issue 158):
                        // retain this attempt's ledger with event ownership
                        // through its actual end and matching tail, and hand
                        // the musical boundary to a seamless placeholder
                        // successor so consecutive downbeats stay gap-free.
                        // The successor's transport frames drive the retained
                        // ledger's drain; when its summary lands, the
                        // adaptive decision either confirms this successor
                        // (same repeat) or defers the changed attempt to this
                        // successor's own boundary handoff. For a full-sheet
                        // assessment the placeholder is a one-bar filler at
                        // the current tempo: launching the whole sheet again
                        // would keep a Count-in Off assessment playing an
                        // entire unscored playthrough, while the drained
                        // summary lands within one bar and the decided
                        // attempt replaces the filler exactly at the
                        // filler's own musical boundary.
                        let assessment_phase = drain_sequence_for_handoff.bars().len() > 1
                            && adaptive_controller_for_handoff
                                .borrow()
                                .as_ref()
                                .is_some_and(|controller| {
                                    controller.phase() == AdaptivePhase::Assessment
                                });
                        let stalled_ledger = drain_for_handoff.borrow_mut().take();
                        // The handoff takes ownership of the next pass and
                        // bumps the run generation below, so the outgoing
                        // done callback will not run. Discard the outgoing
                        // attempt's trend here, before the placeholder can
                        // score into it, while leaving the transport running.
                        timing_trend_for_handoff.reset_for(TimingTrendBoundary::AttemptComplete);
                        if let Some(mut ledger) = stalled_ledger {
                            if ledger.scorer.unsettled_expected() == 0 {
                                let drained_metronome = ledger.metronome;
                                let drained_input_revision = ledger.input_setup_evidence.revision();
                                match ledger.scorer.finish() {
                                    Ok(summary) => {
                                        let advance = if trial_handoff {
                                            trial_advance_for_handoff.borrow().as_ref().cloned()
                                        } else {
                                            advance_holder_for_handoff.borrow().as_ref().cloned()
                                        };
                                        if let Some(advance) = advance {
                                            // Record the support this drained
                                            // attempt actually launched with;
                                            // the advance consumes it before
                                            // any early return.
                                            drained_metronome_for_handoff
                                                .set(Some(drained_metronome));
                                            drained_input_revision_for_handoff
                                                .set(Some(drained_input_revision));
                                            advance(summary, true, ledger.completed_timing);
                                        }
                                        if phase.get_untracked() == "coach_finished" {
                                            return;
                                        }
                                    }
                                    Err(error) => {
                                        phase.set("error".into());
                                        import_error.set(Some(format!(
                                            "Scoring could not finish the adaptive attempt safely: {error}"
                                        )));
                                        run_generation.set(generation + 1);
                                        stop_audio();
                                        return;
                                    }
                                }
                            } else {
                                phase.set("error".into());
                                import_error.set(Some(
                                    "A previous adaptive attempt never completed its scoring tail."
                                        .into(),
                                ));
                                run_generation.set(generation + 1);
                                stop_audio();
                                return;
                            }
                            // A completed session stops the transport; no
                            // placeholder successor may be launched for it.
                            let trial_still_active = trial_for_handoff
                                .borrow()
                                .as_ref()
                                .is_some_and(|session| session.stage() != TrialStage::Finished);
                            if !adaptive_active && !trial_still_active {
                                run_generation.set(generation + 1);
                                return;
                            }
                        }
                        observed.set(vec![]);
                        presenter_for_handoff.replace(vec![]);
                        live_matched_expected.set(HashSet::new());
                        clear_score_feedback_preserve_viewport();
                        let scorer = scoring_for_handoff.borrow_mut().take();
                        *drain_for_handoff.borrow_mut() = scorer.map(|scorer| DrainLedger {
                            last_revision: Cell::new(scorer.revision()),
                            origin_ms: run_start_ms_for_handoff.get_untracked(),
                            sequence: drain_sequence_for_handoff.clone(),
                            scorer,
                            completion: repetition.completion(),
                            completed_timing: timing_trend_for_handoff.completed_context(),
                            metronome: run_metronome_for_handoff.get(),
                            input_setup_evidence: input_setup_evidence_for_handoff.get_untracked(),
                            gap: GapFeedbackContext {
                                cycle: gap,
                                bar_origin: gap_bar_origin,
                            },
                            settled_event_ids: Vec::new(),
                        });
                        // An assessment placeholder is the one-bar filler;
                        // any other placeholder already is the decided scope
                        // repeat (issue 158). The drained decision confirms
                        // only a non-filler placeholder.
                        filler_active_for_handoff.set(assessment_phase);
                        if assessment_phase {
                            *filler_slot_for_handoff.borrow_mut() =
                                Some(filler_sequence_for_handoff.clone());
                            run_expected.set(filler_expected_for_handoff.clone());
                        }
                        run_generation.set(generation + 1);
                        trial_placeholder_for_handoff.set(if trial_handoff {
                            trial_for_handoff.borrow().as_ref().map(TrialSession::stage)
                        } else {
                            None
                        });
                        if let Some(launch) = launch_for_handoff.borrow().as_ref().cloned() {
                            launch(
                                if assessment_phase {
                                    segment_end
                                } else {
                                    offset
                                },
                                0.0,
                                true,
                                true,
                            );
                        }
                        return;
                    }
                    None => {
                        phase.set("error".into());
                        import_error.set(Some(
                            "Scoring state was unavailable for the adaptive attempt.".into(),
                        ));
                        run_generation.set(generation + 1);
                        stop_audio();
                        return;
                    }
                }
                set_practice_active(false);
                let attempt_summary = {
                    let mut scoring = scoring_for_handoff.borrow_mut();
                    match scoring.as_mut().map(IncrementalScorer::finish) {
                        Some(Ok(summary)) => summary,
                        Some(Err(error)) => {
                            phase.set("error".into());
                            import_error.set(Some(format!(
                                "Scoring could not finish the adaptive attempt safely: {error}"
                            )));
                            run_generation.set(generation + 1);
                            stop_audio();
                            return;
                        }
                        None => {
                            phase.set("error".into());
                            import_error.set(Some(
                                "Scoring state was unavailable for the adaptive attempt.".into(),
                            ));
                            run_generation.set(generation + 1);
                            stop_audio();
                            return;
                        }
                    }
                };
                observed.set(vec![]);
                live_matched_expected.set(HashSet::new());
                scoring_for_handoff.borrow_mut().take();
                // Boundary-hit ownership policy (issue 127/158): with the
                // results complete, no expected note can still match a
                // boundary hit, so closing the ledger here discards nothing;
                // hits delivered after the handoff belong to the successor
                // attempt by their own event identity.
                run_generation.set(generation + 1);
                // The settled attempt's done callback is generation-guarded
                // out above, so clear its trend at this completion boundary
                // too; a successor start would reset again harmlessly.
                timing_trend_for_handoff.reset_for(TimingTrendBoundary::AttemptComplete);
                let advance = if trial_handoff {
                    trial_advance_for_handoff.borrow().as_ref().cloned()
                } else {
                    advance_holder_for_handoff.borrow().as_ref().cloned()
                };
                if let Some(advance) = advance {
                    advance(
                        attempt_summary,
                        false,
                        timing_trend_for_handoff.completed_context(),
                    );
                }
                if phase.get_untracked() == "coach_finished" {
                    if let Some(values) = presenter_for_handoff.take_commit() {
                        queue_score_feedback(values);
                    }
                    flush_score_feedback();
                } else {
                    presenter_for_handoff.replace(vec![]);
                    clear_score_feedback_preserve_viewport();
                }
            }) as Box<dyn FnMut()>);
            let promise = start_audio(
                options,
                frame.as_ref().unchecked_ref(),
                done.as_ref().unchecked_ref(),
                handoff.as_ref().unchecked_ref(),
            );
            *frame_holder.borrow_mut() = Some(frame);
            *done_holder.borrow_mut() = Some(done);
            *handoff_holder.borrow_mut() = Some(handoff);
            spawn_local(async move {
                match JsFuture::from(promise).await {
                    Ok(_) => {}
                    Err(error) => {
                        set_practice_active(false);
                        phase.set("error".into());
                        // A failed adopted continuation leaves the previous
                        // transport running; stop it so no clock survives a
                        // dead run.
                        stop_audio();
                        let detail = error.as_string().unwrap_or_else(|| format!("{error:?}"));
                        import_error.set(Some(format!("Audio failed: {detail}")));
                    }
                }
            });
        })
    };
    *launch_holder.borrow_mut() = Some(launch_run.clone());

    let presenter_for_pause = presenter.clone();
    let drain_for_pause = drain_slot.clone();
    let pending_launch_for_pause = pending_launch.clone();
    let filler_slot_for_pause = filler_sequence_slot.clone();
    let filler_active_for_pause = placeholder_is_filler.clone();
    let scoring_for_pause = scoring_engine.clone();
    let timing_trend_for_pause = timing_trend.clone();
    let pause_run: Rc<dyn Fn()> = Rc::new(move || {
        // A pause ends the measured segment; the resumed segment starts fresh.
        timing_trend_for_pause.reset_for(TimingTrendBoundary::Pause);
        set_practice_active(false);
        // A pause stops the transport frames that drive a retained boundary
        // ledger (issue 158); drop it so the resumed run cannot route hits to
        // an ledger nobody advances. Pausing inside the two-frame drain window
        // is a user-initiated stop: the attempt ends without a decision.
        drain_for_pause.borrow_mut().take();
        pending_launch_for_pause.borrow_mut().take();
        // The filler scope belongs to the paused handoff chain; drop it with
        // the rest so the resumed run cannot inherit it (issue 158).
        filler_slot_for_pause.borrow_mut().take();
        filler_active_for_pause.set(false);
        let current_phase = phase.get_untracked();
        let audio_position = current_audio_beat();
        let mut position = if current_phase == "starting" || !audio_position.is_finite() {
            progress.get_untracked()
        } else {
            audio_position
        };
        // The bridge's pause teardown flushes and settles the run exactly like
        // stopAudio, but freezes the metronome's beat light on the currently
        // illuminated beat instead of clearing it.
        pause_audio();
        // Adopt the settled pause position the teardown recorded. The live
        // transport read above is taken before the teardown, whose scoring-tick
        // flush and output-timestamp re-correlation can let the beat advance
        // (or the read jump) by a few milliseconds afterwards. The bridge's
        // stop() computes the final lastBeat that the resume grid, the
        // presentation freeze and the audio diagnostics all expose, so reusing
        // it keeps the resumed run on the same integer step boundary the
        // paused state displays: pausing a few milliseconds before a beat
        // resumes on that beat's step instead of straddling the boundary with
        // a shifted accent pattern.
        if position.is_finite() && current_phase != "starting" {
            let settled = settled_audio_beat();
            if settled.is_finite() {
                position = settled;
            }
        }
        progress.set(position);
        timeline_beat.set(position);
        // Set the resume marker only after the audio teardown: stop_audio()
        // settles any pending deferred scoring tick synchronously, and that
        // tick runs the transport frame's resume-rebase branch. If the
        // marker were already set, the settling tick would consume it and
        // the actual resume would launch as a fresh run - discarding the
        // preserved scorer and re-scoring already-decided notes over
        // confirmed feedback.
        // A negative origin is a real origin (see `resumable_origin`), so
        // preserve it too; dropping it would make the resume launch as a fresh
        // run and discard the scorer and its completed judgements.
        if let Some(origin) = resumable_origin(
            scoring_for_pause.borrow().is_some(),
            run_start_ms.get_untracked(),
        ) {
            paused_run_start_ms.set(Some(origin));
        }
        // A hit after the previous visual commit is still unserialized in the
        // keyed presentation state; flush it here so pausing immediately
        // after a hit cannot strand feedback.
        if let Some(judgement_values) = presenter_for_pause.take_commit() {
            queue_score_feedback(judgement_values);
        }
        flush_score_feedback();
        phase.set("paused".into());
    });
    let resume_run: Rc<dyn Fn()> = {
        let launch = launch_run.clone();
        let start_holder = start_holder.clone();
        let timing_trend_for_resume = timing_trend.clone();
        let carried_gap_bars_for_resume = carried_gap_bars;
        let technique_drill_for_resume = technique_drill;
        Rc::new(move || {
            if phase.get_untracked() == "paused" {
                timing_trend_for_resume.reset_for(if selection_changed.get_untracked() {
                    TimingTrendBoundary::SelectionChange
                } else {
                    TimingTrendBoundary::Resume
                });
                if selection_changed.get_untracked() {
                    // A changed selection relaunches a fresh scope: the gap
                    // cycle restarts at the new selection's first bar, and a
                    // paused drill returns to scored practice like the other
                    // manual starts.
                    technique_drill_for_resume.set(false);
                    carried_gap_bars_for_resume.set(0);
                    if let Some(start) = start_holder.borrow().as_ref() {
                        start(ExecutionStart::resolve(
                            CountIn::from_stored(count_in.get_untracked()),
                            false,
                        ));
                    }
                } else {
                    let position = progress.get_untracked();
                    let segment_start = active_segment_start.get_untracked();
                    // The resume keeps the absolute transport position and
                    // the session's carried bar history untouched: a resume
                    // after a carried-origin retry or chunk must continue that
                    // phase, and the bridge counts this attempt's bars from
                    // the session's first bar on top of the carry.
                    if position < segment_start {
                        launch(segment_start, segment_start - position, true, false);
                    } else {
                        launch(position.max(0.0), 0.0, true, false);
                    }
                }
            }
        })
    };

    let scoring_for_reset = scoring_engine.clone();
    let drain_for_reset = drain_slot.clone();
    let pending_launch_for_reset = pending_launch.clone();
    let presenter_for_reset = presenter.clone();
    let timing_trend_for_reset = timing_trend.clone();
    let carried_gap_bars_for_reset = carried_gap_bars;
    let reset_run: Rc<dyn Fn()> = Rc::new(move || {
        timing_trend_for_reset.reset_for(TimingTrendBoundary::AttemptStart);
        set_practice_active(false);
        selection_changed.set(false);
        carried_gap_bars_for_reset.set(0);
        stop_audio();
        result_modal_open.set(false);
        observed.set(vec![]);
        accepted_observed.set(vec![]);
        practice_origin_ms.set(0.0);
        paused_run_start_ms.set(None);
        visible_loop_index.set(0);
        bar_attempt.set(1);
        failed_repeat_attempts.set(vec![]);
        repeat_attempt_aggregate.set(RepeatAttemptAggregate::default());
        scoring_for_reset.borrow_mut().take();
        drain_for_reset.borrow_mut().take();
        pending_launch_for_reset.borrow_mut().take();
        presenter_for_reset.replace(vec![]);
        live_matched_expected.set(HashSet::new());
        result.set(None);
        progress.set(-1.0);
        timeline_beat.set(-1.0);
        clear_score_feedback();
        // Reset ends the displayed remediation moment without changing the
        // adaptive session's pedagogical state. Clear renderer state directly:
        // a score re-render must not resurrect the prior target from a stale
        // JS cache before the next settled decision arrives.
        set_repeated_target(JsValue::NULL);
        phase.set("idle".into());
        // Reset restarts the current activity, not the adaptive session: keep
        // the active session's controller, bars, tempo and loop scope so the
        // next start resumes the same activity with the established adaptive
        // progression. No attempt summary is consumed here, so the reset never
        // raises, lowers or re-decides the adaptive tempo.
    });

    let scoring_for_navigation = scoring_engine.clone();
    let drain_for_navigation = drain_slot.clone();
    let pending_launch_for_navigation = pending_launch.clone();
    let presenter_for_navigation = presenter.clone();
    let timing_trend_for_navigation = timing_trend.clone();
    let carried_gap_bars_for_navigation = carried_gap_bars;
    let stop_for_navigation: Rc<dyn Fn()> = Rc::new(move || {
        // Navigation ends the current activity (including a completed attempt
        // whose cue is still on screen): discard the trend at the shared
        // boundary and clear any stale splash, whether or not a run is active.
        timing_trend_for_navigation.reset_for(TimingTrendBoundary::Navigation);
        adaptive_splash.set(None);
        if matches!(
            phase.get_untracked().as_str(),
            "running" | "count_in" | "starting" | "paused" | "coach_finished"
        ) {
            selection_changed.set(false);
            set_practice_active(false);
            stop_audio();
            carried_gap_bars_for_navigation.set(0);
            observed.set(vec![]);
            accepted_observed.set(vec![]);
            practice_origin_ms.set(0.0);
            run_start_ms.set(0.0);
            paused_run_start_ms.set(None);
            visible_loop_index.set(0);
            bar_attempt.set(1);
            failed_repeat_attempts.set(vec![]);
            repeat_attempt_aggregate.set(RepeatAttemptAggregate::default());
            scoring_for_navigation.borrow_mut().take();
            drain_for_navigation.borrow_mut().take();
            pending_launch_for_navigation.borrow_mut().take();
            presenter_for_navigation.replace(vec![]);
            live_matched_expected.set(HashSet::new());
            result.set(None);
            progress.set(-1.0);
            timeline_beat.set(-1.0);
            clear_score_feedback();
            phase.set("idle".into());
        }
        if adaptive_session_active.get_untracked() {
            coach_retry_with_eighth_click.set(false);
            adaptive_session_active.set(false);
            adaptive_bars.set(None);
            adaptive_status.set(None);

            bpm.set(adaptive_original_bpm.get_untracked());
            loops.set(adaptive_original_loops.get_untracked());
        }
    });

    let stop_for_comparison_change = stop_for_navigation.clone();
    let coach_for_comparison_change = adaptive_controller.clone();
    let end_coach_comparison = Rc::new(move || {
        if adaptive_session_active.get_untracked() {
            run_generation.update(|generation| *generation += 1);
            stop_for_comparison_change();
            coach_for_comparison_change.borrow_mut().take();
        }
    });
    let end_coach_for_setup_change = end_coach_comparison.clone();
    Effect::new(move |previous| {
        let comparison = (
            selected_bars.get(),
            selected_midi.get(),
            midi_bindings.get(),
            metronome.get(),
            count_in.get(),
            subdivision.get(),
            (
                click_volume.get(),
                click_mix.get(),
                beat_pattern.get(),
                gap_cycle.get(),
            ),
            on_time_ms.get(),
            excellent_ms.get(),
            latency_ms.get(),
            adaptive_settings.get(),
        );
        if let Some(previous) = previous
            && previous != comparison
        {
            if coach_followup_setup_change.get_untracked() {
                coach_followup_setup_change.set(false);
            } else {
                end_coach_for_setup_change();
            }
        }
        comparison
    });

    // Coach is a session mode (issue 563): toggling it during an active
    // Practice or Performance attempt (including count-in and pause) stops and
    // resets that attempt through the existing stop transition instead of
    // letting it continue under the changed coaching state. The new setting is
    // applied, but the exercise is not restarted automatically: the player
    // starts again explicitly. While idle the toggle only changes the setting,
    // so a completed result is left alone.
    let adaptive_controller_for_toggle = adaptive_controller.clone();
    let drain_for_toggle = drain_slot.clone();
    let pending_launch_for_toggle = pending_launch.clone();
    let trial_session_for_toggle = trial_session.clone();
    let timing_trend_for_toggle = timing_trend.clone();
    let pending_trial_for_toggle = pending_trial_recommendation.clone();
    let pending_speed_for_toggle = pending_speed_check.clone();
    let speed_prior_for_toggle = speed_prior_context.clone();
    let stop_for_toggle = stop_for_navigation.clone();
    let coach_clue_for_toggle = coach_clue;
    let coach_followup_for_toggle = coach_followup;
    let coach_followup_context_for_toggle = coach_followup_context;
    let coach_followup_dismissed_for_toggle = coach_followup_dismissed;
    let coach_followup_request_for_toggle = coach_followup_request;
    let coach_clue_entry_for_toggle = coach_clue_entry_active;
    let coach_clue_request_for_toggle = coach_clue_request.clone();
    let technique_drill_for_toggle = technique_drill;
    let toggle_adaptive: Rc<dyn Fn()> = Rc::new(move || {
        let enable = !adaptive_mode.get_untracked();
        // Invalidate a pending lazy read before the transport or selection
        // state changes. Coach entry is an explicit user action, never a
        // startup history replay.
        coach_clue_request_for_toggle.set(coach_clue_request_for_toggle.get().wrapping_add(1));
        coach_clue_entry_for_toggle.set(enable);
        coach_followup_request_for_toggle.set(
            coach_followup_request_for_toggle
                .get_untracked()
                .wrapping_add(1),
        );
        coach_followup_for_toggle.set(None);
        coach_followup_context_for_toggle.set(None);
        coach_followup_dismissed_for_toggle.set(false);
        if !enable {
            coach_recap_request.update(|request| *request = request.wrapping_add(1));
            coach_clue_for_toggle.set(None);
            coach_lesson_recap.set(None);
            coach_lesson_save.set(None);
        }
        // The tempo in effect is the one the player is practising at, which
        // may already be adapted (issue 248). The stop transition restores the
        // adaptive session's original tempo; keep the effective tempo across
        // it so a toggle never silently undoes an adaptation.
        let tempo_before_toggle = bpm.get_untracked();
        pending_speed_for_toggle.borrow_mut().take();
        // C09 cancellation: an active speed check restores the prior context
        // (tempo, selection, loops, tolerance and click). A finished speed
        // check keeps the shown tempo on Coach-off and just drops the snapshot.
        let active_attempt = matches!(
            phase.get_untracked().as_str(),
            "running" | "count_in" | "starting" | "paused"
        );
        let speed_cancel_prior = speed_prior_for_toggle.borrow_mut().take();
        let speed_cancel_prior = (!enable && active_attempt)
            .then_some(speed_cancel_prior)
            .flatten();
        // Reuse the established stop/reset lifecycle for the transport,
        // scoring ledger, playhead, scheduled callbacks and metronome. It also
        // ends an adaptive session and restores its original tempo and loop
        // scope, so the interrupted attempt cannot be recorded or awarded.
        stop_for_toggle();
        if let Some(prior) = speed_cancel_prior {
            selected_bars.set(prior.selected_bars);
            loops.set(prior.loops);
            precision_tolerance.set(prior.tolerance);
            metronome.set(prior.metronome);
            subdivision.set(prior.subdivision);
            bpm.set(prior.bpm);
        } else {
            bpm.set(tempo_before_toggle);
        }
        adaptive_mode.set(enable);
        // Coach cues are mode-scoped: switching either way starts clean, and
        // the overlay is absent entirely while Coach is off.
        timing_trend_for_toggle.reset_cue();
        // #362: only one controller may own execution or tolerance for a
        // session. Toggling Coach either way cancels the focused trial and
        // restores its original selection, loops and tolerance, so Coach off
        // always returns to silent, ordinary practice.
        if let Some(mut session) = trial_session_for_toggle.borrow_mut().take() {
            let restored = session.cancel();
            restore_trial_settings(
                restored,
                selected_bars,
                loops,
                repeat_bar_until_good,
                precision_tolerance,
                bpm,
                metronome,
                subdivision,
            );
        }
        trial_precision_hold.set(None);
        trial_prompt.set(None);
        diagnosis_prompt.set(None);
        pending_trial_for_toggle.borrow_mut().take();
        if enable {
            technique_drill_for_toggle.set(false);
            return;
        }
        adaptive_session_active.set(false);
        adaptive_bars.set(None);
        adaptive_status.set(None);
        adaptive_controller_for_toggle.borrow_mut().take();
        drain_for_toggle.borrow_mut().take();
        pending_launch_for_toggle.borrow_mut().take();
    });

    // C10 uses compact rows as its cheap filter and reads at most three
    // per-session source details only while Coach is explicitly enabled. The
    // effect follows the current player/exercise/tempo/selection and cancels
    // stale async results before they can update the single Coach entry slot.
    let coach_clue_request_for_effect = coach_clue_request.clone();
    Effect::new(move |_| {
        if !coach_clue_entry_active.get() {
            coach_clue.set(None);
            return;
        }
        let coach_on = adaptive_mode.get();
        let picker_open = profile_picker_open.get();
        let profile = profile_registry.get();
        let history_snapshot = history.get();
        let current_exercise = exercise.get();
        let current_sequence = bar_sequence.get();
        let current_bpm = bpm.get();
        let current_tolerance = on_time_ms.get();
        let current_latency = latency_ms.get();
        let user_selection = selected_bars.get();
        let loop_count = loops.get();
        let session_active = adaptive_session_active.get();
        let current_status = adaptive_status.get();
        // The C11 diagnosis and trial prompts are higher-priority lessons.
        // Track them here so a prompt arriving while an IndexedDB detail read
        // is pending invalidates that request before it can replace the lesson.
        let diagnosis = diagnosis_prompt.get();
        let trial = trial_prompt.get();
        let current_phase = phase.get();
        let warm_up = warm_up_active.get();

        let token = coach_clue_request_for_effect.get().wrapping_add(1);
        coach_clue_request_for_effect.set(token);
        if !coach_on
            || picker_open
            || profile.needs_selection
            || session_active
            || current_status.is_some()
            || diagnosis.is_some()
            || trial.is_some()
            || warm_up
            || !matches!(current_phase.as_str(), "idle" | "complete")
            || !user_selection.is_empty()
            || loop_count != 1
            || current_sequence.total_bars() == 0
            || current_sequence.bars().len() != current_sequence.total_bars()
        {
            coach_clue.set(None);
            return;
        }

        let context = coach_clue::CoachClueContext {
            exercise_hash: current_exercise.content_hash.clone(),
            expected_hits: expanded_sequence_scoring_hits(&current_exercise, &current_sequence, 1)
                .len(),
            bpm: current_bpm,
            scoring_version: SCORING_VERSION.into(),
            tolerance_ms: current_tolerance,
            latency_ms: current_latency,
            now_iso: Date::new_0().to_iso_string().into(),
        };
        let mut seen_ids = HashSet::new();
        let mut candidates = history_snapshot
            .into_iter()
            .filter(|record| coach_clue::is_candidate(record, &context))
            .filter(|record| seen_ids.insert(record.id.clone()))
            .collect::<Vec<_>>();
        candidates.sort_by(|left, right| {
            right
                .ended_at
                .cmp(&left.ended_at)
                .then_with(|| right.id.cmp(&left.id))
        });
        candidates.truncate(coach_clue::CLUE_DETAIL_READ_LIMIT);
        if candidates.is_empty() || context.expected_hits == 0 {
            coach_clue.set(None);
            return;
        }

        let request_token = coach_clue_request_for_effect.clone();
        let clue_output = coach_clue;
        let profile_picker = profile_picker_open;
        let profiles = profile_registry;
        spawn_local(async move {
            let mut checks = Vec::with_capacity(candidates.len());
            for record in &candidates {
                if request_token.get() != token || profile_picker.get_untracked() {
                    return;
                }
                let current_profile = profiles.get_untracked();
                if current_profile.multi_user != profile.multi_user
                    || current_profile.active_id != profile.active_id
                {
                    return;
                }
                let Some(detail) = records::load_session_detail(&record.id).await else {
                    continue;
                };
                if request_token.get() != token || profile_picker.get_untracked() {
                    return;
                }
                let current_profile = profiles.get_untracked();
                if current_profile.multi_user != profile.multi_user
                    || current_profile.active_id != profile.active_id
                {
                    return;
                }
                let check = coach_clue::SessionDetailCheck::from_detail(
                    record,
                    &detail.id,
                    &detail.ended_at,
                    &detail.observed,
                );
                let verified = check.all_midi;
                checks.push(check);
                // Candidates are newest first, so the first verified detail
                // is the latest eligible run and no further detail is needed.
                if verified {
                    break;
                }
            }
            if request_token.get() != token || profile_picker.get_untracked() {
                return;
            }
            let current_profile = profiles.get_untracked();
            if current_profile.multi_user != profile.multi_user
                || current_profile.active_id != profile.active_id
            {
                return;
            }
            clue_output.set(coach_clue::clue(candidates.iter(), &checks, &context));
        });
    });

    // C11b: the latest lesson that taught a specific target is a fresh check
    // of that target. It takes the single ranked entry slot ahead of the C10
    // Performance clue and applies the stored check context to the next Start.
    // "Start fresh" ignores the hint for this entry without deleting history.
    let coach_followup_effect = coach_followup;
    let coach_followup_context_for_effect = coach_followup_context;
    let coach_followup_request_for_effect = coach_followup_request;
    Effect::new(move |_| {
        let dismissed = coach_followup_dismissed.get();
        let profile = profile_registry.get();
        let coach_on = adaptive_mode.get();
        let current_exercise = exercise.get();
        let current_sequence = bar_sequence.get();
        let current_phase = phase.get();
        let user_selection = selected_bars.get();
        let loop_count = loops.get();
        let session_active = adaptive_session_active.get();
        let current_status = adaptive_status.get();
        let diagnosis = diagnosis_prompt.get();
        let trial = trial_prompt.get();
        let warm_up = warm_up_active.get();
        // Refresh after a settled lesson finishes saving so a fresh clean
        // check replaces its reminder instead of racing the old read.
        let _saved = coach_lesson_save.get();
        if !coach_clue_entry_active.get()
            || dismissed
            || !coach_on
            || profile_picker_open.get()
            || profile.needs_selection
            || session_active
            || current_status.is_some()
            || diagnosis.is_some()
            || trial.is_some()
            || warm_up
            || coach_history_forgetting.get()
            || !matches!(current_phase.as_str(), "idle" | "complete")
            || !user_selection.is_empty()
            || loop_count != 1
            || current_sequence.total_bars() == 0
            || current_sequence.bars().len() != current_sequence.total_bars()
        {
            coach_followup_effect.set(None);
            return;
        }
        let token = coach_followup_request_for_effect
            .get_untracked()
            .wrapping_add(1);
        coach_followup_request_for_effect.set(token);
        let bars = current_sequence.bars().to_vec();
        let exercise_for_effect = current_exercise.clone();
        let request_for_read = coach_followup_request_for_effect;
        spawn_local(async move {
            let hint = coach_lesson::latest_lesson_followup(&exercise_for_effect, &bars).await;
            if request_for_read.get_untracked() != token {
                return;
            }
            if let Some(hint) = hint {
                // Show the reminder only. The stored tempo/click context is
                // applied when the player starts the check, never on display.
                coach_followup_context_for_effect.set(Some(hint.clone()));
                coach_followup_effect.set(Some(hint.text));
            } else {
                coach_followup_context_for_effect.set(None);
                coach_followup_effect.set(None);
            }
        });
    });
    let start_fresh_request = coach_followup_request;
    let start_fresh_from_followup = move |_| {
        start_fresh_request.set(start_fresh_request.get_untracked().wrapping_add(1));
        coach_followup_context.set(None);
        coach_followup.set(None);
        coach_followup_dismissed.set(true);
    };

    // C11a: show the latest compact lesson recap for this material on Coach
    // entry. The storage contract owns selection and retention; this only
    // renders the stored summary and never reads raw hit detail.
    let coach_lesson_recap_effect = coach_lesson_recap;
    Effect::new(move |_| {
        let request = coach_recap_request.get_untracked().wrapping_add(1);
        coach_recap_request.set(request);
        coach_lesson_recap_effect.set(None);
        let profile = profile_registry.get();
        if !coach_clue_entry_active.get()
            || !adaptive_mode.get()
            || adaptive_session_active.get()
            || !matches!(phase.get().as_str(), "idle" | "complete")
            || profile_picker_open.get()
            || profile.needs_selection
            || coach_history_forgetting.get()
        {
            return;
        }
        let ex = exercise.get();
        let bars = bar_sequence.get().bars().to_vec();
        spawn_local(async move {
            let recap = coach_lesson::latest_lesson_recap(&ex, &bars).await;
            if coach_recap_request.get_untracked() == request {
                coach_lesson_recap_effect.set(recap);
            }
        });
    });
    let forget_coach_outcomes = move |_| {
        if coach_history_forgetting.get_untracked() {
            return;
        }
        coach_recap_request.update(|request| *request = request.wrapping_add(1));
        coach_history_forgetting.set(true);
        coach_lesson_recap.set(None);
        coach_lesson_save.set(None);
        coach_lesson::forget_coach_history(move || coach_history_forgetting.set(false));
    };

    let toggle_bar: Rc<dyn Fn(usize)> = {
        let pause = pause_run.clone();
        let save = save_current_settings.clone();
        let touch = touch_hydration.clone();
        let timing_trend_for_selection = timing_trend.clone();
        Rc::new(move |bar| {
            touch("selected_bars");
            timing_trend_for_selection.reset_for(TimingTrendBoundary::SelectionChange);
            if matches!(
                phase.get_untracked().as_str(),
                "running" | "count_in" | "starting"
            ) {
                pause();
            }
            if phase.get_untracked() == "paused" {
                selection_changed.set(true);
            }
            selected_bars.update(|bars| match bars.binary_search(&bar) {
                Ok(index) => {
                    bars.remove(index);
                }
                Err(index) => bars.insert(index, bar),
            });
            save();
        })
    };
    let toggle_bar = StoredValue::new_local(toggle_bar);
    {
        let toggle = toggle_bar.get_value();
        let selection = Closure::wrap(Box::new(move |bar: u32, _extend: bool| {
            toggle(bar as usize);
        }) as Box<dyn FnMut(u32, bool)>);
        bind_score_selection(selection.as_ref().unchecked_ref());
        selection.forget();
    }

    let scoring_for_tempo = scoring_engine.clone();
    let timing_trend_for_tempo = timing_trend.clone();
    let finish_coach = StoredValue::new_local(end_coach_comparison.clone());
    let tempo_edited = touch_hydration.clone();
    let change_tempo: Rc<dyn Fn(f64)> = Rc::new(move |value| {
        tempo_edited("bpm");
        // Absolute edits, slider drags and the relative +/- steps all arrive
        // here, so one typed clamp governs every tempo mechanism.
        let value = Tempo::clamped(value);
        if (bpm.get_untracked() - value.bpm()).abs() > f64::EPSILON {
            end_coach_comparison();
            timing_trend_for_tempo.reset_for(TimingTrendBoundary::TempoChange);
        }
        if adaptive_mode.get_untracked() {
            adaptive_original_bpm.set(value.bpm());
        }
        bpm.set(value.bpm());
        if matches!(
            phase.get_untracked().as_str(),
            "running" | "count_in" | "paused"
        ) {
            let current_exercise = exercise.get_untracked();
            let beat = progress.get_untracked().max(0.0);
            let sequence = bar_sequence.get_untracked();
            let retimed = retime_tempo_map(
                &runtime_tempo_map.get_untracked(),
                &current_exercise,
                &sequence,
                Repetition::from_loops(loops.get_untracked())
                    .transport_loops(CONTINUOUS_LOOP_CHUNK),
                beat,
                value.bpm(),
            );
            runtime_tempo_map.set(retimed.clone());
            let scoring_bpm = retimed
                .first()
                .map(|change| change.bpm)
                .unwrap_or(value.bpm());
            if let Some(scorer) = scoring_for_tempo.borrow_mut().as_mut() {
                scorer.retime(scoring_bpm, &retimed);
            }
            set_audio_tempo(value.bpm());
        }
    });

    let adaptive_controller_for_start = adaptive_controller.clone();
    let pending_speed_for_start = pending_speed_check.clone();
    let speed_prior_for_start = speed_prior_context.clone();
    let coach_followup_for_start = coach_followup;
    let coach_followup_context_for_start = coach_followup_context;
    let coach_followup_setup_change_for_start = coach_followup_setup_change;
    let coach_followup_request_for_start = coach_followup_request;
    let start_new_run: StartRun = {
        let launch = launch_run.clone();
        let carried_gap_bars_for_start = carried_gap_bars;
        let scoring_for_start = scoring_engine.clone();
        let drain_for_start = drain_slot.clone();
        let pending_launch_for_start = pending_launch.clone();
        let presenter_for_start = presenter.clone();
        let filler_slot_for_start = filler_sequence_slot.clone();
        let filler_active_for_start = placeholder_is_filler.clone();
        let clear_announcement_for_start = clear_path_announcement.clone();
        let trial_session_for_start = trial_session.clone();
        let trial_pending_for_start = trial_pending.clone();
        let timing_trend_for_start = timing_trend.clone();
        let cancel_startup_for_start = cancel_startup_session.clone();
        let technique_drill_for_start = technique_drill;
        Rc::new(move |execution: ExecutionStart| {
            cancel_startup_for_start();
            // Every launch - manual, adaptive, trial, restart and selection
            // change - is a new measured segment.
            timing_trend_for_start.reset_for(TimingTrendBoundary::AttemptStart);
            if !execution.count_in().is_off() {
                timing_trend_for_start.reset_for(TimingTrendBoundary::CountIn);
            }
            // A new run starts with a fresh dismissal scope; the previous run's
            // suppressed section must not silence this one.
            diagnosis_run_dismissed.set(None);
            let followup = coach_followup_context_for_start.get_untracked();
            coach_followup_for_start.set(None);
            coach_followup_context_for_start.set(None);
            coach_followup_request_for_start.set(
                coach_followup_request_for_start
                    .get_untracked()
                    .wrapping_add(1),
            );
            if adaptive_mode.get_untracked()
                && let Some(hint) = followup
            {
                let hint_subdivision = hint.subdivision.max(1);
                // Applying the stored click support is part of accepting the
                // hint, not a player setup edit that should end the new run.
                if metronome.get_untracked() != hint.metronome
                    || subdivision.get_untracked().max(1) != hint_subdivision
                {
                    coach_followup_setup_change_for_start.set(true);
                }
                bpm.set(hint.bpm);
                adaptive_original_bpm.set(hint.bpm);
                metronome.set(hint.metronome);
                subdivision.set(hint_subdivision);
            }
            // A fresh start begins the gap cycle at its first bar; retry and
            // chunk history belongs to the previous activity (D5).
            carried_gap_bars_for_start.set(0);
            // Any start path, including a drum hit, supersedes an unfinished
            // warm-up preparation.
            warm_up_request.update(|request| *request += 1);
            warm_up_loading.set(false);
            result_modal_open.set(false);
            selection_changed.set(false);
            // Issue 284: starting, restarting or retrying from the results
            // footer clears a leftover announcement, so a stale message never
            // lingers over unrelated practice. (The advancement itself never
            // launches a run, so the transition announcement survives it.)
            clear_announcement_for_start();
            // A decided attempt launch replaces any assessment filler
            // placeholder (issue 158).
            filler_slot_for_start.borrow_mut().take();
            filler_active_for_start.set(false);
            if adaptive_mode.get_untracked() && !technique_drill_for_start.get_untracked() {
                // #362: an adaptive session owns execution and tolerance.
                // Cancel any focused trial and restore its context first, so
                // the two can never hold ownership at the same time.
                if let Some(mut session) = trial_session_for_start.borrow_mut().take() {
                    let restored = session.cancel();
                    restore_trial_settings(
                        restored,
                        selected_bars,
                        loops,
                        repeat_bar_until_good,
                        precision_tolerance,
                        bpm,
                        metronome,
                        subdivision,
                    );
                    trial_precision_hold.set(None);
                    trial_prompt.set(None);
                }
                let current_phase = adaptive_controller_for_start
                    .borrow()
                    .as_ref()
                    .map(|controller| controller.phase());
                if !adaptive_session_active.get_untracked()
                    || matches!(
                        current_phase,
                        Some(AdaptivePhase::Inactive | AdaptivePhase::Finished)
                    )
                {
                    let current_exercise = exercise.get_untracked();
                    let sequence = bar_sequence.get_untracked();
                    let target_bpm = bpm.get_untracked();
                    let bars = sequence.bars().to_vec();
                    let total_bars = sequence.total_bars();
                    let speed_check = pending_speed_for_start.borrow_mut().take();
                    if speed_check.is_none() {
                        speed_prior_for_start.borrow_mut().take();
                    }
                    let assisted_retry = coach_retry_with_eighth_click.get_untracked();
                    let mut controller = AdaptiveSession::new(
                        adaptive_settings.get_untracked(),
                        target_bpm,
                        bars.clone(),
                        total_bars,
                        speed_check,
                        sequence.bar_beats(),
                        assisted_retry,
                    );
                    controller.identify(
                        &current_exercise.id,
                        &current_exercise.content_hash,
                        current_exercise.selected_track,
                    );
                    controller.set_source_note_order(&current_exercise.hits);
                    controller.set_patterns(&current_exercise);
                    coach_retry_with_eighth_click.set(false);
                    let decision = controller.start();
                    adaptive_original_bpm
                        .set(speed_check.map_or(target_bpm, |check| check.prior_bpm));
                    if !adaptive_session_active.get_untracked() {
                        adaptive_original_loops.set(loops.get_untracked());
                    }
                    adaptive_controller_for_start
                        .borrow_mut()
                        .replace(controller);
                    adaptive_session_active.set(true);
                    adaptive_bars.set(Some(decision.bars.clone()));
                    bpm.set(decision.bpm);
                    loops.set(1);
                    repeat_bar_until_good.set(false);
                    adaptive_status.set(Some(AdaptiveStatus::from_decision(&decision)));
                    // The initial assessment announcement lives in the
                    // count-in before the first attempt; without a configured
                    // count-in there is no splash and the status line carries
                    // the phase as before.
                    if !execution.count_in().is_off() {
                        let status = adaptive_status.get_untracked();
                        adaptive_splash.set(status.as_ref().map(AdaptiveSplash::from_status));
                    }
                }
            }
            let current_exercise = exercise.get_untracked();
            let sequence = bar_sequence.get_untracked();
            let start_beat = sequence.origin();
            app_mode.set(
                if sequence.bars().len() == sequence.total_bars()
                    && loops.get_untracked() == 1
                    && !repeat_bar_until_good.get_untracked()
                    && !adaptive_mode.get_untracked()
                {
                    AppMode::Performance
                } else {
                    AppMode::Practice
                },
            );
            let configured_loops = Repetition::from_loops(loops.get_untracked())
                .transport_loops(CONTINUOUS_LOOP_CHUNK);
            run_expected.set(Arc::from(expanded_sequence_scoring_hits(
                &current_exercise,
                &sequence,
                configured_loops,
            )));
            observed.set(vec![]);
            accepted_observed.set(vec![]);
            practice_origin_ms.set(0.0);
            run_start_ms.set(0.0);
            paused_run_start_ms.set(None);
            bar_attempt.set(1);
            failed_repeat_attempts.set(vec![]);
            repeat_attempt_aggregate.set(RepeatAttemptAggregate::default());
            scoring_for_start.borrow_mut().take();
            drain_for_start.borrow_mut().take();
            pending_launch_for_start.borrow_mut().take();
            trial_pending_for_start.borrow_mut().take();
            presenter_for_start.replace(vec![]);
            live_matched_expected.set(HashSet::new());
            result.set(None);
            progress.set(-1.0);
            timeline_beat.set(-1.0);
            clear_score_feedback();
            scroll_score_to_beat(start_beat);
            launch(
                start_beat,
                execution.preparation_beats(beats_per_bar(&current_exercise)),
                false,
                // Only a seamless automatic transition continues the running
                // transport; a restart (including any count-in) launches a
                // fresh clock.
                execution.continues_transport(),
            );
        })
    };
    *start_holder.borrow_mut() = Some(start_new_run.clone());
    let start_coach_speed_block = {
        let start = start_new_run.clone();
        let set_tempo = change_tempo.clone();
        let pending_speed = pending_speed_check.clone();
        let speed_prior = speed_prior_context.clone();
        let technique_drill_for_speed_block = technique_drill;
        StoredValue::new_local(move |offer: rudiment_core::learning::CoachSpeedOffer| {
            if phase.get_untracked() != "coach_finished" {
                return;
            }
            technique_drill_for_speed_block.set(false);
            match offer.kind {
                CoachSpeedOfferKind::BuildSpeed => {
                    *pending_speed.borrow_mut() = Some(CoachSpeedCheck {
                        target_bpm: offer.bpm,
                        prior_bpm: offer.prior_bpm,
                    });
                    *speed_prior.borrow_mut() = Some(SpeedPriorContext {
                        bpm: offer.prior_bpm,
                        selected_bars: selected_bars.get_untracked(),
                        // #772: the Coach run forces one loop, so the current
                        // value is not the player's own setup. Restore what
                        // they chose before Coach took ownership.
                        loops: adaptive_original_loops.get_untracked(),
                        tolerance: precision_tolerance.get_untracked(),
                        metronome: metronome.get_untracked(),
                        subdivision: subdivision.get_untracked(),
                    });
                }
                CoachSpeedOfferKind::Revisit => {
                    pending_speed.borrow_mut().take();
                    if let Some(prior) = speed_prior.borrow_mut().take() {
                        selected_bars.set(prior.selected_bars);
                        loops.set(prior.loops);
                        precision_tolerance.set(prior.tolerance);
                        metronome.set(prior.metronome);
                        subdivision.set(prior.subdivision);
                        bpm.set(prior.bpm);
                    }
                }
                CoachSpeedOfferKind::SlowDown => {
                    pending_speed.borrow_mut().take();
                    speed_prior.borrow_mut().take();
                }
            }
            set_tempo(offer.bpm);
            input_mode.set(if selected_midi.get_untracked().is_some() {
                InputSource::Midi
            } else {
                InputSource::Demo
            });
            start(ExecutionStart::resolve(
                CountIn::from_stored(count_in.get_untracked()),
                false,
            ));
        })
    };
    // #362: boundary consumer for the focused trial. A handoff whose results
    // are complete calls it before the boundary; a retained ledger calls it
    // from the successor's drain. It records exactly the observation the
    // ordinary done path would, then starts the next focused pass or, on
    // competence, hands the restored full context to the reassessment.
    *trial_advance_holder.borrow_mut() = Some(build_trial_advance(TrialAdvanceInputs {
        trial_session: trial_session.clone(),
        observe: trial_observe_boundary.clone(),
        diagnosis_attempt: diagnosis_attempt.clone(),
        diagnosis_state: diagnosis_state.clone(),
        placeholder_stage: trial_placeholder_stage.clone(),
        pending: trial_pending.clone(),
        start: start_new_run.clone(),
        run_metronome: run_metronome.clone(),
        drained_metronome: drained_metronome.clone(),
        input_setup_evidence,
        drained_input_revision: drained_input_revision.clone(),
        exercise,
        bar_sequence,
        bpm,
        precision_tolerance,
        trial_precision_hold,
        count_in,
        excellent_ms,
        on_time_ms,
    }));
    // Local handle for the trial's start button: the view closure must stay
    // Send, so it cannot capture the Rc directly.
    // #444: the one implementation of "accept a diagnosis". Both an idle
    // prompt and a boundary-deferred prompt during looping use it, so the
    // focused cycle always enters through the existing execution start.
    *trial_begin_holder.borrow_mut() = Some(build_trial_begin(TrialBeginInputs {
        start_run: start_new_run.clone(),
        save: save_current_settings.clone(),
        diagnosis_state: diagnosis_state.clone(),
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
    }));

    // Restart (issue 248): Reset preserves the tempo the user is practising
    // at, whether it was set manually or reached through adaptive training.
    // The metronome display and the relaunched count-in both read the same
    // `bpm` signal, so they stay consistent with the preserved value.
    // Selecting a different exercise still applies that exercise's own tempo.
    let reset_for_restart = reset_run.clone();
    let start_for_restart = start_new_run.clone();
    let technique_drill_for_restart = technique_drill;
    let restart_run: Rc<dyn Fn()> = Rc::new(move || {
        reset_for_restart();
        technique_drill_for_restart.set(false);
        input_mode.set(if selected_midi.get_untracked().is_some() {
            InputSource::Midi
        } else {
            InputSource::Demo
        });
        start_for_restart(ExecutionStart::resolve(
            CountIn::from_stored(count_in.get_untracked()),
            false,
        ));
    });
    *auto_restart_holder.borrow_mut() = Some(restart_run.clone());

    // Issue 393/745: Reset keeps its single-press restart behaviour, while a
    // rapid second activation immediately restores the loaded exercise's own
    // configuration. From idle, the first activation waits for the
    // double-activation window so the gesture never starts playback (or a
    // count-in) in between. While a run is already in flight, Reset stays
    // immediate as established: the window only decides whether a second
    // activation upgrades to the full reset.
    let pending_restart_timer: Rc<Cell<Option<i32>>> = Rc::new(Cell::new(None));
    let cancel_restart_timer: Rc<dyn Fn()> = {
        let pending = pending_restart_timer.clone();
        Rc::new(move || {
            if let Some(handle) = pending.take()
                && let Some(window) = web_sys::window()
            {
                window.clear_timeout_with_handle(handle);
            }
        })
    };
    let reset_exercise_defaults: Rc<dyn Fn()> = {
        let touch_hydration = touch_hydration.clone();
        let reset_transport = reset_run.clone();
        let cancel_path = cancel_path_advance.clone();
        let controller = adaptive_controller.clone();
        let filler = filler_sequence_slot.clone();
        let placeholder = placeholder_is_filler.clone();
        let save = save_current_settings.clone();
        let trial_session = trial_session.clone();
        let trial_pending = trial_pending.clone();
        let trial_placeholder_stage = trial_placeholder_stage.clone();
        let precision = precision_tracker.clone();
        Rc::new(move || {
            // Drop a pending pathway advancement first: its countdown must not
            // replace the exercise we just restored.
            cancel_path();
            // Reuse the established reset lifecycle for the transport, scoring
            // ledger, playhead and transient attempt feedback.
            reset_transport();
            // A focused trial owns the practice-only tolerance and would
            // restore its pre-trial tempo, selection and loops on exit or on
            // the next boundary, undoing this reset. Discard it (including a
            // deferred launch) without applying that restoration.
            discard_trial_for_exercise_reset(
                &trial_session,
                &trial_pending,
                &trial_placeholder_stage,
                trial_prompt,
                trial_precision_hold,
                precision_tolerance,
                &precision,
                metronome,
                subdivision,
            );
            // Keep the Adaptive mode selection, but drop the transient session
            // so stale remediation scope, tempo or a queued launch cannot
            // immediately reapply the settings just cleared. Persistent
            // adaptive settings and pathway progress are untouched.
            adaptive_session_active.set(false);
            adaptive_bars.set(None);
            adaptive_status.set(None);
            adaptive_splash.set(None);
            coach_retry_with_eighth_click.set(false);
            controller.borrow_mut().take();
            filler.borrow_mut().take();
            placeholder.set(false);
            adaptive_original_bpm.set(default_bpm.get_untracked());
            adaptive_original_loops.set(1);
            // The loaded exercise's own metadata is the only tempo source, so
            // built-in and imported MIDI both resolve their original value.
            touch_hydration("bpm");
            bpm.set(default_bpm.get_untracked());
            selected_bars.set(vec![]);
            loops.set(1);
            repeat_bar_until_good.set(false);
            repeat_tolerance.set(RepeatTolerance::Standard);
            visible_loop_index.set(0);
            selection_changed.set(false);
            app_mode.set(if adaptive_mode.get_untracked() {
                AppMode::Practice
            } else {
                AppMode::Performance
            });
            save();
            restore_restart_focus();
        })
    };
    let restart_activation: Rc<dyn Fn()> = {
        let pending = pending_restart_timer.clone();
        let restart = restart_run.clone();
        let full_reset = reset_exercise_defaults.clone();
        let cancel = cancel_restart_timer.clone();
        let auto_reset = auto_reset_on_miss;
        let save = save_current_settings.clone();
        Rc::new(move || {
            // #742: while stopped (idle/complete, no adaptive session) the
            // control is the auto-reset toggle, so each activation toggles it
            // and never starts a restart or the double-tap reset gesture. The
            // double-tap-to-defaults gesture applies whenever Reset restarts a
            // run, and Shift+R always reaches the full reset directly.
            if auto_reset_toggle_available(
                &phase.get_untracked(),
                adaptive_session_active.get_untracked(),
            ) {
                cancel();
                auto_reset.set(!auto_reset.get_untracked());
                save();
                return;
            }
            let Some(window) = web_sys::window() else {
                restart();
                return;
            };
            if let Some(handle) = pending.take() {
                window.clear_timeout_with_handle(handle);
                full_reset();
                return;
            }
            // Only the idle first activation is deferred: it is the one that
            // would otherwise start a count-in before a double gesture resets.
            // An active run keeps the immediate restart.
            let idle = phase.get_untracked() == "idle";
            let pending_for_timeout = pending.clone();
            let restart_for_timeout = restart.clone();
            let callback = Closure::once_into_js(move || {
                let scheduled = pending_for_timeout.get().is_some();
                pending_for_timeout.set(None);
                // A newer activation or a run started inside the window
                // supersedes this deferred restart: relaunching here would
                // reset it and start a second count-in over the user's start.
                if scheduled && idle && phase.get_untracked() == "idle" {
                    restart_for_timeout();
                }
            });
            if !idle {
                restart();
            }
            match window.set_timeout_with_callback_and_timeout_and_arguments_0(
                callback.unchecked_ref(),
                RESTART_DOUBLE_ACTIVATION_MS,
            ) {
                Ok(handle) => pending.set(Some(handle)),
                Err(_) => {
                    if idle {
                        restart();
                    }
                }
            }
        })
    };
    // Issue 393/#748: outside the idle toggle Reset acts on the active
    // session, so the visible hint always describes the double-tap reset
    // exercise action, also when the exercise matches its defaults and
    // auto-reset is off.
    let restart_shows_reset_action =
        move || !auto_reset_toggle_available(&phase.get(), adaptive_session_active.get());
    let reset_exercise_defaults_for_keys = reset_exercise_defaults.clone();

    let adaptive_advance = build_adaptive_advance(AdaptiveAdvanceInputs {
        start: start_new_run.clone(),
        controller: adaptive_controller.clone(),
        bpm_signal: bpm,
        adaptive_bars_signal: adaptive_bars,
        adaptive_status_signal: adaptive_status,
        retry_with_eighth_click: coach_retry_with_eighth_click,
        adaptive_splash_signal: adaptive_splash,
        phase,
        run_generation,
        progress,
        timeline_beat,
        pending_launch_for_advance: pending_launch.clone(),
        filler_active_for_advance: placeholder_is_filler.clone(),
        run_metronome_for_advance: run_metronome.clone(),
        drained_metronome_for_advance: drained_metronome.clone(),
        input_setup_evidence_for_advance: input_setup_evidence,
        drained_input_revision_for_advance: drained_input_revision.clone(),
        precision_for_advance: precision_tolerance,
        excellent_for_advance: excellent_ms,
        on_time_for_advance: on_time_ms,
        exercise_for_advance: exercise,
        bar_sequence,
        count_in,
        lesson_save: coach_lesson_save,
        original_bpm_for_advance: adaptive_original_bpm,
    });
    *adaptive_advance_holder.borrow_mut() = Some(adaptive_advance);

    let start_for_hit = start_new_run.clone();
    let resume_for_hit = resume_run.clone();
    let scoring_for_hit = scoring_engine.clone();
    let technique_drill_for_hit = technique_drill;
    let drain_for_hit = drain_slot.clone();
    let pending_launch_for_hit = pending_launch.clone();
    let presenter_hit = presenter.clone();
    let timing_trend_for_hit = timing_trend.clone();
    let auto_restart_for_hit = auto_restart_holder.clone();
    // The hit turn annotates the diagnostics row of a recovered or quarantined
    // delivery (issue 376/416), so it needs its own handle to the shared
    // bounded ring.
    let hit_diagnostics_ring = Rc::clone(&diagnostics_ring);
    // Issue 181: a drum hit that dismisses the results modal also disarms the
    // pending automatic pathway advancement.
    let cancel_for_hit = cancel_path_advance.clone();
    let hit_input: HitInput = Rc::new(
        move |timestamp, instrument, articulation, velocity, source, raw_note, raw_channel| {
            // The player chooser is a blocking surface with the workspace inert
            // behind it. Drum hits from any source (MIDI, keyboard demo keys)
            // must not start or feed a hidden exercise session there.
            if profile_picker_open.get_untracked() {
                return;
            }
            if result_modal_open.get_untracked() {
                if timestamp >= result_dismiss_after_ms.get_untracked() {
                    dismiss_result(
                        result_modal_open,
                        result_dismiss_after_ms,
                        historical_result,
                        stats_open,
                        &cancel_for_hit,
                    );
                }
                return;
            }
            // During guided calibration (issue 274) app-generated monitor
            // drums are suppressed so they cannot obscure the reference
            // clicks; the previous monitor behaviour is restored afterwards.
            if calibration_targets.get_untracked().is_empty()
                && !snare_muted.get_untracked()
                && snare_reference_mode.get_untracked() == "hits"
            {
                play_drum(
                    instrument_key(instrument),
                    articulation_key(articulation),
                    velocity,
                );
            }
            input_mode.set(source);
            // A drum hit is a Back/Close action for exactly the topmost
            // dismissible surface (issue 559). Nested views and confirmation
            // dialogs are handled before their parent so one hit never closes
            // two levels, and a dismissal is always consumed: it can never
            // fall through to start, stop or score an exercise underneath.
            // Required setup surfaces (onboarding, the player picker) and
            // live MIDI learn/calibration capture are handled elsewhere and
            // stay non-dismissible.
            if pending_import_delete.get_untracked().is_some() {
                pending_import_delete.set(None);
                return;
            }
            if pending_clear_history.get_untracked() {
                pending_clear_history.set(false);
                return;
            }
            if pending_reset_settings.get_untracked() {
                pending_reset_settings.set(false);
                return;
            }
            if library_open.get_untracked() {
                library_open.set(false);
                library_ui::restore_library_focus();
                return;
            }
            if stats_open.get_untracked() {
                stats_open.set(false);
                restore_stats_focus();
                return;
            }
            if learning_paths_open.get_untracked() {
                if learning_paths_detail.get_untracked() {
                    // Return to the path overview, preserving the parent
                    // modal and its selected path.
                    learning_paths_detail.set(false);
                } else {
                    learning_paths_open.set(false);
                    restore_learning_paths_focus();
                }
                return;
            }
            if !calibration_targets.get_untracked().is_empty() {
                // Guided calibration (issue 274): only a snare Note On with
                // positive velocity qualifies - the physical snare on the
                // chosen MIDI input or the J keyboard demo fallback. Note
                // Off, unrelated pads and hits outside every open window are
                // ignored without shifting the remaining beat assignments.
                if instrument != Instrument::Snare || velocity == 0 {
                    return;
                }
                let epoch = calibration_epoch.get();
                let hit = {
                    let mut session = calibration_session.borrow_mut();
                    let Some(session) = session.as_mut() else {
                        return;
                    };
                    session.record(timestamp)
                };
                match hit {
                    // Issue 286: hits never drive the visible ordinals — the
                    // audio-scheduled cue timers own those. Hits only update
                    // the session's own matching bookkeeping.
                    CalibrationHit::Practice { .. } => {}
                    CalibrationHit::Measured { .. } => {
                        let measured_matched = calibration_session
                            .borrow()
                            .as_ref()
                            .map(|session| session.measured_matched())
                            .unwrap_or(0);
                        // Every measured beat consumed: finalise immediately
                        // instead of waiting for the window timers.
                        if measured_matched == CAL_MEASURED_BEATS {
                            cal_finish(epoch);
                        }
                    }
                    CalibrationHit::Extra => {}
                }
                return;
            }
            if context_popup.get_untracked().is_some() {
                // A context popover (loops, bars) is not a modal: the hit is
                // consumed so it cannot reach the transport, but the popover
                // stays open for the player to finish choosing (results-input
                // regression: changing loops during playback).
                return;
            }
            if settings_open.get_untracked() {
                settings_open.set(false);
                restore_settings_focus();
                return;
            }
            let phase_now = phase.get_untracked();
            // Changing the loop configuration during playback pauses into the
            // same ready state as a bar-selection change: the Play button then
            // restarts the selected bars. A drum hit must start that run too,
            // through the same resume path, while a plain pause keeps its
            // existing resume-only behaviour.
            let ready_after_settings = phase_now == "paused" && selection_changed.get_untracked();
            if matches!(phase_now.as_str(), "idle" | "complete") || ready_after_settings {
                technique_drill_for_hit.set(false);
                input_mode.set(source);
                if ready_after_settings {
                    resume_for_hit();
                } else {
                    start_for_hit(ExecutionStart::resolve(
                        CountIn::from_stored(count_in.get_untracked()),
                        false,
                    ));
                }
                return;
            }
            let event = ObservedHit {
                timestamp_ms: timestamp,
                instrument,
                articulation,
                velocity,
                source,
                raw_note,
                raw_channel,
            };
            let session_start = run_start_ms.get_untracked();
            let tempo_map = runtime_tempo_map.get_untracked();
            let scoring_bpm = tempo_map
                .first()
                .map(|change| change.bpm)
                .unwrap_or(bpm.get_untracked());
            let sequence = bar_sequence.get_untracked();
            // Boundary routing (issue 158): attribute the hit by its
            // authoritative calibrated event time and expected identity.
            // While the previous attempt's retained ledger still has an open
            // matching window covering the hit, it owns the event - even
            // while the successor's own phase guard would reject it, because
            // the placeholder successor is live slightly before its first
            // downbeat and the boundary tail hit lands in exactly that
            // pre-downbeat window (issue 158 review). Only hits the retained
            // ledger cannot attribute fall through to the successor's
            // count-in/starting guard, so count-in hits still cannot score,
            // nothing is double-counted and no window is misrouted.
            let calibrated_ms = timestamp - latency_ms.get_untracked();
            let mut delivery = None;
            // The gap cycle of the attempt that owns this hit: drain-routed
            // results belong to the retained ledger's attempt, everything
            // else to the active one (D5).
            let active_gap_now = active_gap.get_untracked();
            let drain_routed = {
                let mut drain = drain_for_hit.borrow_mut();
                // Both the retained tail and the live successor can reach a
                // seam hit (issue 773). Compare their nearest open notes before
                // committing the observation, so an exact successor downbeat
                // belongs to the successor rather than becoming an outgoing
                // extra. The successor borrow is scoped to this block.
                let successor_scorer = scoring_for_hit.borrow();
                match drain.as_mut() {
                    Some(ledger)
                        if retained_owns_boundary_hit(
                            &ledger.scorer,
                            successor_scorer.as_ref(),
                            calibrated_ms,
                            event.instrument,
                        ) =>
                    {
                        // Drain-routed results are timed against the
                        // retained attempt's own origin (issue 158 review):
                        // building their live feedback on the successor's
                        // origin would misplace the boundary hit's marker
                        // and iteration.
                        let origin_ms = ledger.origin_ms;
                        let observed = ledger.scorer.observe(event.clone(), calibrated_ms);
                        match &observed {
                            Ok(DeliveryOutcome::Recovered {
                                event_ms,
                                watermark_ms,
                            }) => {
                                delivery = Some(DeliveryNote {
                                    recovered: true,
                                    event_ms: *event_ms,
                                    watermark_ms: *watermark_ms,
                                    instrument: instrument_key(instrument),
                                });
                            }
                            Ok(DeliveryOutcome::Quarantined {
                                event_ms,
                                watermark_ms,
                            }) => {
                                delivery = Some(DeliveryNote {
                                    recovered: false,
                                    event_ms: *event_ms,
                                    watermark_ms: *watermark_ms,
                                    instrument: instrument_key(instrument),
                                });
                            }
                            _ => {}
                        }
                        let result = observed.and_then(|_| ledger.scorer.take_feedback_update());
                        Some((result, Some(origin_ms), ledger.gap))
                    }
                    _ => None,
                }
            };
            if technique_drill_for_hit.get_untracked() {
                return;
            }
            let scoring_result = match drain_routed {
                Some(pair) => pair,
                None => {
                    if phase_now != "running" {
                        if !matches!(phase_now.as_str(), "count_in" | "starting") {
                            return;
                        }
                        // The first downbeat may be struck slightly early,
                        // before the next animation frame changes count-in
                        // to running.
                        let first_beat = if repeat_bar_until_good.get_untracked() {
                            active_segment_start.get_untracked()
                        } else {
                            bar_sequence.get_untracked().origin()
                        };
                        let first_hit_ms = run_start_ms.get_untracked()
                            + elapsed_ms_at_beat(first_beat, scoring_bpm, &tempo_map)
                            + latency_ms.get_untracked();
                        if !count_in_hit_is_scorable(
                            scoring_for_hit.borrow().is_some(),
                            timestamp,
                            first_hit_ms,
                        ) {
                            return;
                        }
                        phase.set("running".into());
                    }
                    let mut scoring = scoring_for_hit.borrow_mut();
                    let Some(scorer) = scoring.as_mut() else {
                        import_error.set(Some(
                            "Scoring was not ready for this strike; restart the attempt.".into(),
                        ));
                        phase.set("error".into());
                        stop_audio();
                        return;
                    };
                    (
                        {
                            let observed = scorer.observe(event.clone(), calibrated_ms);
                            match &observed {
                                Ok(DeliveryOutcome::Recovered {
                                    event_ms,
                                    watermark_ms,
                                }) => {
                                    delivery = Some(DeliveryNote {
                                        recovered: true,
                                        event_ms: *event_ms,
                                        watermark_ms: *watermark_ms,
                                        instrument: instrument_key(instrument),
                                    });
                                }
                                Ok(DeliveryOutcome::Quarantined {
                                    event_ms,
                                    watermark_ms,
                                }) => {
                                    delivery = Some(DeliveryNote {
                                        recovered: false,
                                        event_ms: *event_ms,
                                        watermark_ms: *watermark_ms,
                                        instrument: instrument_key(instrument),
                                    });
                                }
                                _ => {}
                            }
                            observed.and_then(|_| scorer.take_feedback_update())
                        },
                        None,
                        active_gap_now,
                    )
                }
            };
            if let Some(note) = delivery {
                // Issue 376/416: the attempt continues, but the recovered or
                // dropped delivery stays visible with its event time,
                // watermark, instrument and receipt delay on the diagnostics
                // row already pushed above.
                let mut ring = hit_diagnostics_ring.borrow_mut();
                if let Some(sample) = ring.back_mut() {
                    sample.delivery = Some(note);
                }
                if diagnostics_observers.get_untracked() > 0 {
                    publish_ring_snapshot(&diagnostics, &stamp_audit, &mut ring);
                }
            }
            match scoring_result {
                (Ok(feedback), drain_origin_ms, gap_for_hit) => {
                    observed.update(|items| items.push(event));
                    if auto_reset_on_miss.get_untracked()
                        && observed.with_untracked(|hits| {
                            first_two_note_missed(
                                &feedback,
                                run_expected.get_untracked().as_ref(),
                                hits,
                                latency_ms.get_untracked(),
                            )
                        })
                        && let Some(restart) = auto_restart_for_hit.borrow().as_ref().cloned()
                    {
                        restart();
                        return;
                    }
                    // Drain-routed results settle the outgoing attempt after
                    // its successor already reset the trend, so they must not
                    // be attributed to the new attempt.
                    timing_trend_for_hit.observe_update(&feedback, drain_origin_ms.is_some());
                    let mut update = live_feedback_from_scoring(
                        &feedback,
                        &sequence,
                        scoring_bpm,
                        &tempo_map,
                        drain_origin_ms.unwrap_or(session_start),
                        latency_ms.get_untracked(),
                        gap_for_hit,
                    );
                    if !repeat_bar_until_good.get_untracked() {
                        let iteration = visible_loop_index.get_untracked();
                        update.retain(|judgement| {
                            judgement.iteration.is_none_or(|value| value >= iteration)
                        });
                    }
                    // Keyed merge into the authoritative projection. The hit
                    // turn performs no presentation work: no projection clone,
                    // no whole-projection comparison and no serialization.
                    // Changed entries are serialized once, at the next visual
                    // commit (transport frame feedback turn or pause flush).
                    // While a decided successor launch is deferred to the
                    // placeholder's own boundary (issue 158 review), the
                    // placeholder's filler bar is unscored by design: its
                    // judgements would be visible for one bar and then erased
                    // by the decided attempt's start, so they are not merged.
                    if pending_launch_for_hit.borrow().is_some() {
                        return;
                    }
                    presenter_hit.merge(update, |visible| {
                        if !repeat_bar_until_good.get_untracked() {
                            let iteration = visible_loop_index.get_untracked();
                            let before = visible.len();
                            visible.retain(|judgement| {
                                judgement.iteration.is_none_or(|value| value == iteration)
                            });
                            before != visible.len()
                        } else {
                            false
                        }
                    });
                }
                (Err(error), _, _) => {
                    set_practice_active(false);
                    phase.set("error".into());
                    import_error.set(Some(format!(
                        "Scoring stopped to preserve reliable results: {error}"
                    )));
                    stop_audio();
                }
            }
        },
    );

    let save_for_file = save_current_settings.clone();
    let scoring_for_file = scoring_engine.clone();
    let presenter_for_file = presenter.clone();
    let adaptive_controller_for_path = adaptive_controller.clone();
    let timing_trend_for_file = timing_trend.clone();
    // Issue 167: the file callback consumes the pending path tag set by the
    // learning-paths load action, so exactly the load it initiated carries the
    // originating path and any other load (library, import, restore) clears it.
    let path_origin_for_file = learning_path_origin;
    let technique_drill_for_file = technique_drill;
    // Issue 181: any exercise load supersedes a pending automatic pathway
    // advancement, so a countdown can never fire into a replaced exercise.
    let cancel_for_file = cancel_path_advance.clone();
    // Issue 284: an advancement's own load is the one transition where the
    // success announcement must survive the load callback's cancellation, so
    // the callback re-states it from the exercise that actually loaded.
    let show_for_file = show_path_announcement.clone();
    let clear_announcement_after_for_file = clear_path_announcement_after.clone();
    let path_advance_load_flag_for_file = path_advance_load_flag.clone();
    let cancel_startup_for_file = cancel_startup_session.clone();
    let learning_stage_index_for_file = learning_stage_index;
    let touch_hydration_for_file = touch_hydration.clone();
    let file_callback: Rc<MidiFileCallback> = Rc::new(Closure::wrap(Box::new(
        move |bytes: Uint8Array,
              name: String,
              error: String,
              save_to_library: JsValue,
              builtin_id: String| {
            // Issues 783 and 784 share this entry point only in name: this is
            // issue 783. Reject a supplied read error and validate the bytes
            // BEFORE any workspace or attempt state changes, so a rejected
            // replacement (broken file, read error, oversized file) leaves
            // the active take's transport, observations, scorer and feedback
            // untouched and resumable.
            // The library dialog is a picker surface, not attempt state: a
            // rejected file still dismisses it and reports the error.
            if library_open.get_untracked() {
                pending_import_delete.set(None);
                library_open.set(false);
                library_ui::restore_library_focus();
            }
            if !error.is_empty() {
                import_error.set(Some(error));
                return;
            }
            let data = bytes.to_vec();
            let parsed = match parse_midi(&data, &name, None) {
                Ok(parsed) => parsed,
                Err(err) => {
                    import_error.set(Some(err.to_string()));
                    return;
                }
            };
            let restoring = restoring_import.get_untracked();
            let automatic_startup_path_load = startup_session_loading.get_untracked()
                && !builtin_id.is_empty()
                && pending_startup_path_load.get_untracked().as_deref()
                    == Some(builtin_id.as_str());
            let automatic_startup_warm_up_load = startup_session_loading.get_untracked()
                && pending_startup_warm_up_load.get_untracked()
                && pending_warm_up_load.get_untracked();
            let automatic_startup_load =
                automatic_startup_path_load || automatic_startup_warm_up_load;
            if !restoring && !automatic_startup_load {
                cancel_startup_for_file();
            } else if automatic_startup_load {
                startup_session_chosen.set(true);
                startup_session_loading.set(false);
            }
            if automatic_startup_path_load {
                pending_startup_path_load.set(None);
            }
            if automatic_startup_warm_up_load {
                pending_startup_warm_up_load.set(false);
            }
            // Every load replaces the exercise (library, import, restore or
            // pathway): clear the live cue and trend before the new content
            // arrives, even when the previous attempt had already completed.
            timing_trend_for_file.reset_for(TimingTrendBoundary::Navigation);
            adaptive_splash.set(None);
            warm_up_request.update(|request| *request += 1);
            let is_warm_up = pending_warm_up_load.get_untracked();
            pending_warm_up_load.set(false);
            warm_up_active.set(false);
            let initiated_path = pending_path_load.get_untracked();
            pending_path_load.set(None);
            if initiated_path.is_none() {
                learning_stage_index_for_file.set(None);
            }
            path_origin_for_file.set(initiated_path.clone());
            technique_drill_for_file.set(false);
            // Issue 284: an advancement's own load re-states the announcement
            // below; every other load clears it like the cancellation it is.
            let advancing_load = path_advance_load_flag_for_file.take();
            cancel_for_file();
            if matches!(
                phase.get_untracked().as_str(),
                "running" | "count_in" | "starting" | "paused"
            ) {
                set_practice_active(false);
                stop_audio();
                observed.set(vec![]);
                accepted_observed.set(vec![]);
                practice_origin_ms.set(0.0);
                paused_run_start_ms.set(None);
                bar_attempt.set(1);
                failed_repeat_attempts.set(vec![]);
                repeat_attempt_aggregate.set(RepeatAttemptAggregate::default());
                scoring_for_file.borrow_mut().take();
                presenter_for_file.replace(vec![]);
                live_matched_expected.set(HashSet::new());
                progress.set(-1.0);
                timeline_beat.set(-1.0);
                clear_score_feedback();
                phase.set("idle".into());
                if adaptive_session_active.get_untracked() {
                    adaptive_session_active.set(false);
                    adaptive_bars.set(None);
                    adaptive_status.set(None);
                    coach_retry_with_eighth_click.set(false);
                }
            }
            let save_to_library = save_to_library.as_bool().unwrap_or(true);
            {
                {
                    let parsed = canonical_library_exercise(parsed, &builtin_id);
                    warm_up_active.set(is_warm_up);
                    if is_warm_up {
                        app_mode.set(AppMode::Performance);
                    } else {
                        warm_up_plan.set(None);
                    }
                    if !restoring_import.get_untracked() && !automatic_startup_path_load {
                        touch_hydration_for_file("bpm");
                        bpm.set(Tempo::clamped(parsed.tempo_bpm).bpm().round());
                    }
                    import_error.set(None);
                    imported_bytes.set(data.clone());
                    imported_name.set(name.clone());
                    let metadata = serde_wasm_bindgen::to_value(&parsed).unwrap_or(JsValue::NULL);
                    let bytes_copy = Uint8Array::from(data.as_slice());
                    let hash = parsed.content_hash.clone();
                    if restoring {
                        selected_import.set(Some(hash));
                    } else if save_to_library {
                        selected_import.set(Some(hash.clone()));
                        let last_hash = hash.clone();
                        spawn_local(async move {
                            if let Err(error) =
                                JsFuture::from(save_last_import(JsValue::from_str(&last_hash)))
                                    .await
                            {
                                import_error.set(Some(format!(
                                    "MIDI loaded, but the last-selected setting could not be saved: {}",
                                    error.as_string().unwrap_or_else(|| format!("{error:?}"))
                                )));
                            }
                            match JsFuture::from(save_import(&hash, &name, &bytes_copy, metadata)).await
                            {
                                Ok(_) => match JsFuture::from(load_imports()).await {
                                    Ok(value) => match serde_wasm_bindgen::from_value::<Vec<SavedMidiImport>>(value) {
                                        Ok(mut items) => {
                                            items.sort_by_key(|item| item.name.to_lowercase());
                                            saved_imports.set(items);
                                        }
                                        Err(error) => import_error.set(Some(format!(
                                            "MIDI loaded, but the library could not be refreshed: {error}"
                                        ))),
                                    },
                                    Err(error) => import_error.set(Some(format!(
                                        "MIDI loaded, but the library could not be refreshed: {error:?}"
                                    ))),
                                },
                                Err(error) => import_error.set(Some(format!(
                                    "MIDI loaded for this session, but could not be saved to the local library: {}",
                                    error.as_string().unwrap_or_else(|| format!("{error:?}"))
                                ))),
                            }
                        });
                    } else if is_warm_up {
                        selected_import.set(None);
                    } else {
                        selected_import.set(None);
                        spawn_local(async move {
                            if let Err(error) =
                                JsFuture::from(save_last_import(JsValue::NULL)).await
                            {
                                import_error.set(Some(format!(
                                    "Bundled MIDI loaded, but the last-selected setting could not be cleared: {}",
                                    error.as_string().unwrap_or_else(|| format!("{error:?}"))
                                )));
                            }
                        });
                    }
                    context_popup.set(None);
                    selection_changed.set(false);
                    if initiated_path.is_some() || is_warm_up {
                        // Issue 196: a pathway-initiated load (entry or
                        // advancement) must start from a standard, full-sheet,
                        // single-pass attempt: Adaptive Learning and any active
                        // remediation state from the previous exercise are
                        // dropped, every bar of the exercise is selected and
                        // exactly one loop is configured. The same signals feed
                        // the transport controls and the playback launch, so
                        // the controls and the underlying practice state agree.
                        // Loads not initiated by a pathway (library, imports,
                        // restores) keep the existing settings, and merely
                        // opening or browsing the picker never resets anything.
                        adaptive_mode.set(false);
                        adaptive_session_active.set(false);
                        adaptive_bars.set(None);
                        adaptive_status.set(None);
                        coach_retry_with_eighth_click.set(false);
                        adaptive_controller_for_path.borrow_mut().take();
                        selected_bars.set(vec![]);
                        loops.set(1);
                        visible_loop_index.set(0);
                    } else if let Some((hash, start, end)) =
                        pending_legacy_selection.get_untracked()
                        && hash == parsed.content_hash
                    {
                        selected_bars.set(legacy_selected_bars(&parsed, start, end));
                        pending_legacy_selection.set(None);
                    } else {
                        let count = total_bars(&parsed);
                        selected_bars.update(|bars| bars.retain(|bar| *bar < count));
                    }
                    exercise.set(parsed);
                    result_modal_open.set(false);
                    phase.set("idle".into());
                    // Issue 284: the advancement's own transition re-states
                    // the success announcement from the exercise that
                    // actually loaded, so it stays visible while the next
                    // exercise arrives and then self-clears. Any other load
                    // keeps the cancellation's clearing.
                    if advancing_load {
                        show_for_file(AdaptiveSplash::path_advance(
                            &exercise.get_untracked().title,
                        ));
                        clear_announcement_after_for_file();
                    }
                    if !restoring_import.get_untracked() && !is_warm_up {
                        save_for_file();
                    }
                }
            }
        },
    )
        as Box<dyn FnMut(Uint8Array, String, String, JsValue, String)>));

    let start_warm_up: Rc<dyn Fn(Option<crate::warm_up::WarmUpPlan>, Option<String>)> = {
        let callback = file_callback.clone();
        let cancel_startup_for_warm_up = cancel_startup_session.clone();
        Rc::new(move |planned, fallback_path_id| {
            if warm_up_loading.get_untracked()
                || !warm_up_history_ready.get_untracked()
                || !warm_up_sessions_ready.get_untracked()
                || !warm_up_favourites_ready.get_untracked()
            {
                return;
            }
            let automatic = planned.is_some();
            if automatic {
                startup_session_chosen.set(true);
                pending_startup_warm_up_load.set(true);
            } else {
                cancel_startup_for_warm_up();
            }
            warm_up_error.set(None);
            warm_up_loading.set(true);
            let request = warm_up_request.get_untracked() + 1;
            warm_up_request.set(request);
            let plan = planned.unwrap_or_else(|| {
                warm_up::plan(
                    &history.get_untracked(),
                    &warm_up_sessions.get_untracked(),
                    &favourites.get_untracked(),
                )
            });
            warm_up_plan.set(Some(plan.clone()));
            let callback = callback.clone();
            let fallback_path_id = fallback_path_id.clone();
            spawn_local(async move {
                let mut loaded = std::collections::HashMap::<String, Exercise>::new();
                let mut sources = Vec::new();
                let mut error = None;
                for id in &plan.exercise_ids {
                    if !loaded.contains_key(id) {
                        let url = format!("public/exercises/rudiments/{id}.mid");
                        match JsFuture::from(fetch_bundled_midi(&url)).await {
                            Ok(value) => {
                                let bytes = Uint8Array::new(&value).to_vec();
                                match parse_midi(&bytes, id, None) {
                                    Ok(exercise) => {
                                        loaded.insert(id.clone(), exercise);
                                    }
                                    Err(problem) => {
                                        error = Some(problem.to_string());
                                        break;
                                    }
                                }
                            }
                            Err(problem) => {
                                error = Some(
                                    problem
                                        .as_string()
                                        .unwrap_or_else(|| format!("{problem:?}")),
                                );
                                break;
                            }
                        }
                    }
                    if let Some(exercise) = loaded.get(id) {
                        sources.push(exercise.clone());
                    }
                }
                if warm_up_request.get_untracked() != request {
                    return;
                }
                let bytes = error.map_or_else(
                    || {
                        rudiment_core::warm_up::assemble(&sources, plan.bpm)
                            .map_err(|problem| problem.to_string())
                    },
                    Err,
                );
                warm_up_loading.set(false);
                match bytes {
                    Ok(bytes) => {
                        warm_up_error.set(None);
                        pending_warm_up_load.set(true);
                        let function = callback.as_ref().as_ref().unchecked_ref::<Function>();
                        let _ = function.call5(
                            &JsValue::NULL,
                            &Uint8Array::from(bytes.as_slice()),
                            &JsValue::from_str("Personal warm-up.mid"),
                            &JsValue::from_str(""),
                            &JsValue::FALSE,
                            &JsValue::from_str(""),
                        );
                        if !automatic {
                            onboarding_open.set(false);
                        }
                    }
                    Err(problem) => {
                        pending_startup_warm_up_load.set(false);
                        if automatic {
                            let next_step = fallback_path_id.as_deref().and_then(|path_id| {
                                learning_paths::next_recommended_step(
                                    path_id,
                                    &history.get_untracked(),
                                )
                            });
                            if let Some(step) = next_step {
                                pending_path_load.set(Some(step.path_id.to_string()));
                                pending_startup_path_load.set(Some(step.exercise_id.to_string()));
                                let url =
                                    format!("public/exercises/rudiments/{}.mid", step.exercise_id);
                                let title = learning_paths::catalogue_entry(step.exercise_id)
                                    .map(|entry| entry.title.clone())
                                    .unwrap_or_else(|| step.exercise_id.to_string());
                                startup_session_loading.set(true);
                                load_bundled_from_library(
                                    &url,
                                    &format!("{title}.mid"),
                                    step.exercise_id,
                                );
                            } else {
                                startup_session_loading.set(false);
                                let message = format!("Warm-up could not load: {problem}");
                                warm_up_error.set(Some(message.clone()));
                                import_error.set(Some(message));
                            }
                        } else {
                            let message = format!("Warm-up could not load: {problem}");
                            warm_up_error.set(Some(message.clone()));
                            import_error.set(Some(message));
                        }
                    }
                }
            });
        })
    };

    Effect::new({
        let start_warm_up = start_warm_up.clone();
        move |_| {
            if startup_session_decided.get()
                || startup_session_chosen.get()
                || !warm_up_history_ready.get()
                || !warm_up_sessions_ready.get()
                || !warm_up_favourites_ready.get()
                || !settings_loaded.get()
                || !imports_restored.get()
                || !profile_registry_ready.get()
                || profile_picker_open.get()
                || onboarding_open.get()
                || phase.get() != "idle"
            {
                return;
            }
            let path_id = active_pathway.get().or_else(|| {
                selected_learning_path_saved
                    .get()
                    .then(|| selected_learning_path.get())
            });
            match startup_session::select(
                &history.get(),
                &warm_up_sessions.get(),
                &favourites.get(),
                path_id.as_deref(),
            ) {
                startup_session::StartupSession::WarmUp(plan) => {
                    startup_session_decided.set(true);
                    startup_session_loading.set(true);
                    start_warm_up(Some(plan), path_id);
                }
                startup_session::StartupSession::LearningPath {
                    path_id,
                    exercise_id,
                } => {
                    startup_session_decided.set(true);
                    startup_session_chosen.set(true);
                    startup_session_loading.set(true);
                    pending_path_load.set(Some(path_id.to_string()));
                    pending_startup_path_load.set(Some(exercise_id.to_string()));
                    let url = format!("public/exercises/rudiments/{exercise_id}.mid");
                    let title = learning_paths::catalogue_entry(exercise_id)
                        .map(|entry| entry.title.clone())
                        .unwrap_or_else(|| exercise_id.to_string());
                    load_bundled_from_library(&url, &format!("{title}.mid"), exercise_id);
                }
                startup_session::StartupSession::ExistingDefault => {
                    startup_session_decided.set(true);
                }
            }
        }
    });

    let save_for_midi = save_current_settings.clone();
    let midi_hit = hit_input.clone();
    let midi_pause = pause_run.clone();
    // Trailing edge of the bounded-rate diagnostics publication: coalesces a
    // burst into one reactive set shortly after the last rate window. A flush
    // that lands after the last view was hidden must not publish reactively;
    // the next visible view re-seeds from the ring instead.
    let diagnostics_flush: Rc<Closure<dyn Fn()>> = Rc::new(Closure::wrap(Box::new({
        let ring = Rc::clone(&diagnostics_ring);
        let pending = Rc::clone(&diagnostics_flush_pending);
        move || {
            pending.set(false);
            if diagnostics_observers.get_untracked() == 0 {
                return;
            }
            publish_ring_snapshot(&diagnostics, &stamp_audit, &mut ring.borrow_mut());
        }
    }) as Box<dyn Fn()>));
    // The move closure below consumes the diagnostic publication state; the
    // original bindings stay alive for the view further down.
    let callback_diagnostics_ring = Rc::clone(&diagnostics_ring);
    let callback_diagnostics_next_id = Rc::clone(&diagnostics_next_id);
    let callback_diagnostics_last_publish_ms = Rc::clone(&diagnostics_last_publish_ms);
    let callback_diagnostics_flush_pending = Rc::clone(&diagnostics_flush_pending);
    let callback_diagnostics_flush = Rc::clone(&diagnostics_flush);
    // Issue 286: the previously reported selected input, so a state event
    // that merely repeats the same selection (an unrelated device appeared
    // or vanished) never cancels a running guided calibration. The first
    // selection report is not a change either: a kit becoming available
    // must not interrupt an in-flight attempt.
    let callback_last_selected = Rc::new(RefCell::new(None::<String>));
    let callback_last_selected_for_state = callback_last_selected.clone();
    let callback_input_setup_evidence = input_setup_evidence;
    let callback_drain = drain_slot.clone();
    let touch_midi_hydration = touch_hydration.clone();
    let midi_callback: Rc<Closure<dyn FnMut(JsValue)>> = Rc::new(Closure::wrap(Box::new(
        move |value: JsValue| {
            let Ok(event) = serde_wasm_bindgen::from_value::<MidiEnvelope>(value) else {
                return;
            };
            if event.kind == "state" {
                midi_ports.set(event.ports.clone());
                let input_selection_changed =
                    selected_midi.get_untracked().as_deref() != event.selected_id.as_deref();
                selected_midi.set(event.selected_id.clone());
                midi_wrapper_version.set(event.wrapper_version.clone());
                if input_selection_changed
                    && coach_run::input_setup_change_invalidates_attempt(&phase.get_untracked())
                {
                    invalidate_input_setup(callback_input_setup_evidence, &callback_drain);
                }
                let selected_changed = {
                    let mut last = callback_last_selected_for_state.borrow_mut();
                    let changed = event
                        .selected_id
                        .as_deref()
                        .is_some_and(|id| last.as_deref().is_some_and(|previous| previous != id));
                    if event.selected_id.is_some() {
                        *last = event.selected_id.clone();
                    }
                    changed
                };
                // Returning users who previously configured a kit should go
                // straight to practice once that exact input is available.
                // Fresh profiles (no stored input id) still see onboarding.
                // A guided calibration must never be interrupted by the
                // auto-dismiss: the surface stays until the user finishes
                // or deliberately leaves it (issue 286).
                if onboarding_open.get_untracked()
                    && !onboarding_from_settings.get_untracked()
                    && calibration_stage.get_untracked() == CalibrationStage::Idle
                    && event.error.is_none()
                    && event.selected_id.is_some()
                    && configured_midi_input_id().as_deref() == event.selected_id.as_deref()
                {
                    onboarding_open.set(false);
                }
                if let Some(error) = event.error {
                    midi_status.set(format!("MIDI error · {error}"));
                } else {
                    if event.disconnected_id.is_some()
                        && matches!(
                            phase.get_untracked().as_str(),
                            "running" | "count_in" | "starting"
                        )
                    {
                        midi_pause();
                    }
                    // A disconnected drum kit must not leave a guided
                    // calibration running against a vanished input; the
                    // cancel is a no-op when calibration is not active.
                    // A genuinely changed selection mid-calibration is the
                    // same connection change: stop the attempt cleanly and
                    // leave the saved offset untouched (issue 286).
                    if event.disconnected_id.is_some() || selected_changed {
                        cal_cancel_for_midi();
                    }
                    if let Some(id) = event.selected_id {
                        let port = event.ports.iter().find(|port| port.id == id);
                        midi_status.set(
                            port.map(|port| format!("{} · connected", port.name))
                                .unwrap_or_else(|| "Connected".into()),
                        );
                    } else if event.disconnected_id.is_some() {
                        midi_status.set("Drums disconnected — reconnecting when available".into());
                    } else if event.permission.as_deref() == Some("unsupported") {
                        midi_status.set("Web MIDI unavailable in this browser".into());
                    } else if !event.ports.is_empty() {
                        midi_status.set("Choose a MIDI input".into());
                    } else {
                        midi_status.set("No MIDI drums detected".into());
                    }
                }
                midi_state_ready.set(true);
                return;
            }
            // Diagnostics stay dormant while every diagnostics view is hidden:
            // the raw message is retained in the bounded non-reactive ring so
            // a freshly opened view still shows recent traffic, but nothing is
            // formatted, published reactively or mutated in the DOM. Musical
            // messages are never discarded: the note-on pipeline below always
            // runs.
            push_diagnostic_sample(
                &mut callback_diagnostics_ring.borrow_mut(),
                &callback_diagnostics_next_id,
                DiagnosticSample {
                    id: 0,
                    timestamp: event.timestamp,
                    receipt_ms: event.receipt_ms,
                    message_type: event.message_type.clone().unwrap_or_default(),
                    channel: event.channel.unwrap_or(0),
                    note: event.note.unwrap_or(0),
                    velocity: event.velocity.unwrap_or(0),
                    raw: event.raw_bytes.clone(),
                    delivery: None,
                },
            );
            if diagnostics_observers.get_untracked() > 0 {
                publish_diagnostics(
                    &diagnostics,
                    &stamp_audit,
                    &callback_diagnostics_ring,
                    &callback_diagnostics_last_publish_ms,
                    &callback_diagnostics_flush_pending,
                    &callback_diagnostics_flush,
                );
            }
            if event.message_type.as_deref() != Some("note_on") {
                return;
            }
            let note = event.note.unwrap_or(0);
            let channel = event.channel.unwrap_or(1);
            let velocity = event.velocity.unwrap_or(0);
            if velocity == 0 {
                return;
            }
            if let Some(target) = midi_learn.get_untracked() {
                touch_midi_hydration("midi_bindings");
                let binding = MidiBinding {
                    note,
                    channel,
                    instrument: target,
                    articulation: learned_articulation(target),
                };
                midi_bindings.update(|items| {
                    items.retain(|item| item.instrument != target);
                    items.push(binding.clone());
                });
                if coach_run::input_setup_change_invalidates_attempt(&phase.get_untracked()) {
                    invalidate_input_setup(callback_input_setup_evidence, &callback_drain);
                }
                if target == Instrument::Snare {
                    touch_midi_hydration("snare_note");
                    touch_midi_hydration("snare_channel");
                    snare_note.set(note);
                    snare_channel.set(channel);
                }
                midi_learn.set(None);
                midi_status.set(format!(
                    "{} learned · note {note}, channel {channel}",
                    instrument_label(target)
                ));
                let profile_id = event
                    .input_id
                    .clone()
                    .unwrap_or_else(|| "user-device".into());
                let bindings = midi_bindings.get_untracked();
                midi_profiles.update(|profiles| {
                    profiles.retain(|profile| profile.id != profile_id);
                    profiles.push(SavedMidiProfile {
                        id: profile_id.clone(),
                        bindings: bindings.clone(),
                    });
                });
                let profile = serde_json::json!({"id":profile_id,"name":event.input_name.unwrap_or_else(||"MIDI drums".into()),"schemaVersion":1,"verified":true,"bindings":bindings,"latencyMs":latency_ms.get_untracked()});
                if let Ok(value) = json_compatible(&profile) {
                    spawn_local(async move {
                        let _ = JsFuture::from(save_profile(value)).await;
                    });
                }
                save_for_midi();
                return;
            }
            let (instrument, articulation) =
                classify_midi(note, channel, &midi_bindings.get_untracked());
            midi_hit(
                event.timestamp.unwrap_or_else(|| {
                    web_sys::window()
                        .and_then(|window| window.performance())
                        .map(|performance| performance.now())
                        .unwrap_or(0.0)
                }),
                instrument,
                articulation,
                velocity,
                InputSource::Midi,
                Some(note),
                Some(channel),
            );
        },
    )
        as Box<dyn FnMut(JsValue)>));

    {
        let file_callback = file_callback.clone();
        // Issue 764: bind the file/drop callback immediately, as before. The
        // workspace is hidden, so this cannot show content, and early callers
        // such as loadBundledFromLibrary need the callback to be ready.
        Effect::new(move |_| {
            let callback = file_callback.as_ref().as_ref().unchecked_ref::<Function>();
            bind_drop(callback, MAX_MIDI_FILE_BYTES);
        });
        Effect::new(move |_| {
            // Issue 764: do not render notation until player selection has
            // resolved and the workspace can be shown.
            if !profile_registry_ready.get() || profile_selection_pending.get() {
                return;
            }
            if let Ok(value) = serde_wasm_bindgen::to_value(&exercise.get()) {
                render_score(value);
            }
        });
    }
    Effect::new(move |_| {
        let _ = exercise.get();
        if let Ok(value) = json_compatible(&selected_bars.get()) {
            set_selected_bars(value);
        }
    });
    Effect::new(move |previous: Option<(Vec<usize>, Option<String>)>| {
        let comparison = (selected_bars.get(), selected_midi.get());
        if previous.is_some_and(|previous| previous != comparison) {
            set_repeated_target(JsValue::NULL);
        }
        comparison
    });
    // Adaptive remediation focus (issue 195): while adaptive training guides
    // single-bar practice, the notation emphasises the active remediation bar
    // and subdues every other bar, including completed and upcoming ones.
    // Full-sheet assessment phases, an inactive or ended session, exiting
    // adaptive mode and stopping the exercise all clear the focus, so the
    // whole sheet returns to normal contrast. The active bar stays in view
    // through the existing attempt-start scrolling; no second clock,
    // scheduler or scroll mechanism is involved here.
    Effect::new(move |_| {
        let session_active = adaptive_session_active.get();
        let focus = adaptive_status
            .get()
            .filter(|status| {
                session_active
                    && status.phase == AdaptivePhase::BarPractice
                    && status.bars.len() == 1
            })
            .and_then(|status| status.bars.first().copied());
        if let Ok(value) = json_compatible(&focus) {
            set_adaptive_focus_bar(value);
        }
    });
    // C05b4 (#680): mark the one Rust-selected repeated timing target on the
    // authored expected note in notation. The Rust decision owns the target
    // identity (source bar, within-bar micro-beat position, instrument and
    // authored order) and its instruction; notation only engraves a non-colour
    // ring with the accessible instruction beside that note. Only a target
    // from an active adaptive session is marked; exiting Coach, stopping,
    // changing exercise or comparison, or any decision without a repeated
    // target clears it, because the status the effect tracks becomes `None`
    // or loses the target. Switching score views does not pass through this
    // state, so the active marker survives view changes and is re-engraved on
    // re-render by the notation module itself.
    Effect::new(move |_| {
        let session_active = adaptive_session_active.get();
        let target = adaptive_status
            .get()
            .filter(|_status| session_active)
            .and_then(|status| {
                status.guidance.as_ref().and_then(|guidance| {
                    guidance.repeated_timing.map(|target| {
                        serde_json::json!({
                            "bar": target.bar,
                            "offset_micro_beats": target.offset_micro_beats,
                            "instrument": target.instrument,
                            "authored_order": target.authored_order,
                            "expected_id": exercise.with_untracked(|exercise| {
                                exercise.hits.get(target.authored_order).map(|hit| hit.id.clone())
                            }),
                            "instruction": repeated_target_sentence(target, guidance.next.metronome),
                        })
                    })
                })
            });
        if let Ok(value) = json_compatible(&target) {
            set_repeated_target(value);
        }
    });
    // The transition announcement (issue 208) lives only in the count-in
    // before the upcoming attempt: it clears the moment the transport starts
    // running, is paused or the session stops, so it never obscures playing
    // notes or adds playback delay. Uninterrupted same-tempo repetitions
    // without a count-in never show one — the status line carries the phase.
    Effect::new(move |_| {
        let session_active = adaptive_session_active.get();
        let phase_name = phase.get();
        if !session_active || !matches!(phase_name.as_str(), "count_in" | "starting") {
            adaptive_splash.set(None);
        }
    });
    {
        let callback = midi_callback.clone();
        spawn_local(async move {
            let _ = JsFuture::from(auto_connect_midi(
                callback.as_ref().as_ref().unchecked_ref(),
            ))
            .await;
        });
    }
    // Startup MIDI setup moved to the dedicated onboarding page: it renders
    // immediately on arrival and is not driven by a delayed timer. Manual MIDI
    // configuration remains available from the settings drawer.
    {
        let callback = file_callback.clone();
        spawn_local(async move {
            match JsFuture::from(load_imports()).await {
                Ok(value) => match serde_wasm_bindgen::from_value::<Vec<SavedMidiImport>>(value) {
                    Ok(mut items) => {
                        items.sort_by_key(|item| item.name.to_lowercase());
                        saved_imports.set(items);
                    }
                    Err(error) => import_error
                        .set(Some(format!("Saved MIDI library could not load: {error}"))),
                },
                Err(error) => import_error.set(Some(format!(
                    "Saved MIDI library storage failed: {}",
                    error.as_string().unwrap_or_else(|| format!("{error:?}"))
                ))),
            }
            // Favourites restore (issue 117): prune retired built-in IDs and
            // imports that no longer exist so the cross-catalogue view never
            // lists dead entries.
            if let Ok(value) = JsFuture::from(load_favourites()).await {
                match serde_wasm_bindgen::from_value::<Favourites>(value) {
                    Ok(mut saved) => {
                        saved
                            .builtin
                            .retain(|id| builtin_catalogue().iter().any(|item| item.id == *id));
                        saved.personal.retain(|hash| {
                            saved_imports
                                .get_untracked()
                                .iter()
                                .any(|item| item.hash == *hash)
                        });
                        favourites.set(saved);
                    }
                    Err(_) => favourites.set(Favourites::default()),
                }
            }
            let Ok(value) = JsFuture::from(load_settings()).await else {
                imports_restored.set(true);
                return;
            };
            let Ok(settings) = serde_wasm_bindgen::from_value::<Settings>(value) else {
                imports_restored.set(true);
                return;
            };
            let Some(hash) = settings.last_import_hash else {
                imports_restored.set(true);
                return;
            };
            let restored_import = JsFuture::from(load_import(&hash)).await;
            if startup_session_chosen.get_untracked() {
                imports_restored.set(true);
                return;
            }
            match restored_import {
                Ok(value) if !value.is_null() && !value.is_undefined() => {
                    match serde_wasm_bindgen::from_value::<SavedMidiImport>(value) {
                        Ok(saved) => {
                            selected_import.set(Some(saved.hash));
                            let function = callback.as_ref().as_ref().unchecked_ref::<Function>();
                            restoring_import.set(true);
                            let _ = function.call5(
                                &JsValue::NULL,
                                &Uint8Array::from(saved.bytes.as_slice()),
                                &JsValue::from_str(&saved.name),
                                &JsValue::from_str(""),
                                &JsValue::UNDEFINED,
                                &JsValue::from_str(""),
                            );
                            restoring_import.set(false);
                            // Re-apply the persisted drum-track choice once the
                            // file is back; the restore callback parses the
                            // default track.
                            if let Some(track) = settings.selected_track
                                && track != exercise.get_untracked().selected_track
                                && let Ok(parsed) = parse_midi(
                                    &imported_bytes.get_untracked(),
                                    &imported_name.get_untracked(),
                                    Some(track),
                                )
                            {
                                exercise.set(parsed);
                            }
                        }
                        Err(error) => import_error.set(Some(format!(
                            "The last MIDI file could not be restored: {error}"
                        ))),
                    }
                }
                Ok(_) => import_error.set(Some(
                    "The last selected MIDI file is no longer in the local library.".into(),
                )),
                Err(error) => import_error.set(Some(format!(
                    "The last MIDI file could not be restored: {}",
                    error.as_string().unwrap_or_else(|| format!("{error:?}"))
                ))),
            }
            imports_restored.set(true);
        });
    }
    spawn_local(reload_history(
        history,
        incomplete_history,
        warm_up_history_ready,
        history_read_error,
    ));
    // Warm-up history is independent of ordinary exercise history: it powers
    // the completion chart and feeds the next warm-up selection, but never
    // enters high scores, mastery or pathways.
    spawn_local(async move {
        if let Ok(value) = JsFuture::from(load_warm_up_sessions()).await
            && let Ok(mut records) =
                serde_wasm_bindgen::from_value::<Vec<WarmUpSessionRecord>>(value)
        {
            records.sort_by(|left, right| {
                left.ended_at
                    .cmp(&right.ended_at)
                    .then_with(|| left.id.cmp(&right.id))
            });
            warm_up_sessions.set(records);
        }
        warm_up_sessions_ready.set(true);
    });
    spawn_local(async move {
        if let Ok(value) = JsFuture::from(load_profiles()).await {
            midi_profiles.set(
                Array::from(&value)
                    .iter()
                    .filter_map(|profile| {
                        serde_wasm_bindgen::from_value::<SavedMidiProfile>(profile).ok()
                    })
                    .collect(),
            );
        }
    });
    spawn_local(async move {
        match JsFuture::from(load_profile_registry()).await {
            Ok(value) => match serde_wasm_bindgen::from_value::<ProfileRegistry>(value) {
                Ok(registry) => {
                    // Only notify the picker signal when the value actually
                    // changes: an unconditional set re-runs the wake-lock
                    // effect and issues a duplicate wake-lock request.
                    if profile_picker_open.get_untracked() != registry.needs_selection {
                        profile_picker_open.set(registry.needs_selection);
                    }
                    profile_registry.set(registry);
                }
                Err(error) => {
                    profile_error.set(Some(format!("Player profiles could not be read: {error}")))
                }
            },
            Err(error) => profile_error.set(Some(format!(
                "Player profiles could not be read: {}",
                error.as_string().unwrap_or_else(|| format!("{error:?}"))
            ))),
        }
        profile_registry_loaded.set(true);
    });
    // Issue 764: publish readiness only once the player registry is known and,
    // for an already-selected multi-user profile, initial MIDI state is known.
    // A pending selection goes directly to the picker without waiting for MIDI;
    // a selected player gets onboarding when either their skip preference is
    // unset or shared MIDI setup is still needed.
    Effect::new(move |_| {
        if !profile_registry_loaded.get() || profile_registry_ready.get_untracked() {
            return;
        }
        let registry = profile_registry.get_untracked();
        let selected_multi_user_profile = registry.multi_user && registry.active_id.is_some();
        if selected_multi_user_profile && !(midi_state_ready.get() || midi_state_timed_out.get()) {
            return;
        }
        if registry.needs_selection {
            onboarding_open.set(false);
        } else if selected_multi_user_profile {
            let selected = selected_midi.get_untracked();
            let midi_ready = selected.is_some()
                && configured_midi_input_id()
                    .is_none_or(|configured| selected.as_deref() == Some(configured.as_str()));
            let should_show = !saved_onboarding_skip() || !midi_ready;
            onboarding_skip.set(saved_onboarding_skip());
            onboarding_open.set(should_show);
        }
        profile_registry_ready.set(true);
    });
    let drain_for_saved_settings = drain_slot.clone();
    // Issue 784: after the merge, persist the settled workspace once, so an
    // explicit edit that the late restore correctly kept is not left only
    // in memory (its own early save was gated until hydration finished).
    let save_after_settings_load = save_current_settings.clone();
    spawn_local(async move {
        match JsFuture::from(load_settings()).await {
            Ok(value) => {
                let recovered = settings_json(&value)
                    .ok()
                    .and_then(|json| recover_settings(&json));
                let Some(recovered) = recovered else {
                    settings_loaded.set(true);
                    settings_error.set(Some(
                        "Saved settings could not be read; the stored values were left untouched."
                            .into(),
                    ));
                    return;
                };
                // Nothing usable was recovered from a non-empty record: keep
                // the original record instead of letting autosave replace it
                // with defaults.
                if recovered.recovered == 0 && !recovered.rejected.is_empty() {
                    settings_loaded.set(true);
                    settings_error.set(Some(
                        "Saved settings could not be read; the stored values were left untouched."
                            .into(),
                    ));
                    return;
                }
                let saved = recovered.settings;
                let baseline = hydration_baseline;
                // An explicit edit wins even when it sets the startup value.
                // The baseline additionally catches other in-visit changes.
                macro_rules! untouched {
                    ($signal:expr, $field:ident) => {
                        !hydration_edited.borrow().contains(stringify!($field))
                            && baseline
                                .$field
                                .as_ref()
                                .is_none_or(|previous| previous == &$signal)
                    };
                }
                let has_explicit_learning_path = saved.has_explicit_learning_path();
                if !recovered.rejected.is_empty() {
                    settings_error.set(Some(format!(
                        "Ignored malformed saved settings: {}",
                        recovered.rejected.join(", ")
                    )));
                }
                if let Some(v) = saved
                    .mode
                    .filter(|_| untouched!(app_mode.get_untracked(), mode))
                {
                    app_mode.set(v);
                }
                if let Some(v) = saved
                    .bpm
                    .filter(|_| untouched!(bpm.get_untracked(), bpm))
                    .filter(|v| v.is_finite())
                {
                    bpm.set(Tempo::clamped(v).bpm().round());
                }
                if let Some(v) = saved
                    .count_in_bars
                    .filter(|_| untouched!(count_in.get_untracked(), count_in_bars))
                {
                    count_in.set(CountIn::from_stored(v).stored());
                }
                if let Some(v) = saved
                    .subdivision
                    .filter(|_| untouched!(subdivision.get_untracked(), subdivision))
                {
                    subdivision.set(Subdivision::from_stored(v).steps());
                }
                if let Some(v) = saved
                    .timbre
                    .filter(|_| untouched!(timbre.get_untracked(), timbre))
                {
                    timbre.set(v);
                }
                if let Some(v) = saved
                    .metronome
                    .filter(|_| untouched!(metronome.get_untracked(), metronome))
                {
                    metronome.set(v);
                }
                if let Some(v) = saved.auto_show_statistics.filter(|_| {
                    untouched!(auto_show_statistics.get_untracked(), auto_show_statistics)
                }) {
                    auto_show_statistics.set(v);
                }
                if let Some(v) = saved
                    .auto_reset_on_miss
                    .filter(|_| untouched!(auto_reset_on_miss.get_untracked(), auto_reset_on_miss))
                {
                    auto_reset_on_miss.set(v);
                }
                if let Some(v) = saved
                    .click_volume
                    .filter(|_| untouched!(click_volume.get_untracked(), click_volume))
                {
                    click_volume.set(v);
                }
                if let Some(v) = saved
                    .click_mix
                    .filter(|_| untouched!(click_mix.get_untracked(), click_mix))
                {
                    let mix = v.clamped();
                    click_mix.set(mix);
                    apply_click_mix(mix);
                }
                if let Some(v) = saved
                    .beat_pattern
                    .filter(|_| untouched!(beat_pattern.get_untracked(), beat_pattern))
                {
                    beat_pattern.set(v.clone());
                    set_beat_pattern(&v.codes());
                }
                if let Some(v) = saved
                    .gap
                    .filter(|_| untouched!(gap_cycle.get_untracked(), gap))
                {
                    // The cycle is launch-frozen, so restoring the signal is
                    // enough; the next start picks it up like the count-in.
                    gap_cycle.set(v.clamped());
                }
                if let Some(v) = saved
                    .snare_volume
                    .filter(|_| untouched!(snare_volume.get_untracked(), snare_volume))
                {
                    snare_volume.set(v);
                }
                if let Some(v) = saved
                    .snare_muted
                    .filter(|_| untouched!(snare_muted.get_untracked(), snare_muted))
                {
                    snare_muted.set(v);
                }
                if matches!(
                    saved.snare_reference_mode.as_deref(),
                    Some("hits" | "notes")
                ) && untouched!(snare_reference_mode.get_untracked(), snare_reference_mode)
                {
                    snare_reference_mode.set(saved.snare_reference_mode.unwrap());
                }
                if let Some(v) = saved
                    .loops
                    .filter(|_| untouched!(loops.get_untracked(), loops))
                {
                    loops.set(v);
                }
                if let Some(v) = saved.repeat_bar_until_good.filter(|_| {
                    untouched!(repeat_bar_until_good.get_untracked(), repeat_bar_until_good)
                }) {
                    repeat_bar_until_good.set(v);
                }
                if let Some(v) = saved
                    .repeat_tolerance
                    .filter(|_| untouched!(repeat_tolerance.get_untracked(), repeat_tolerance))
                {
                    repeat_tolerance.set(v);
                }
                // A legacy saved "adaptiveEnabled" toggle is intentionally
                // ignored: session mode is chosen at start, not restored.
                if let Some(v) = saved
                    .adaptive
                    .filter(|_| untouched!(adaptive_settings.get_untracked(), adaptive))
                {
                    adaptive_settings.set(v);
                }
                if has_explicit_learning_path
                    && untouched!(selected_learning_path.get_untracked(), learning_path)
                    && baseline.learning_path_explicit
                        == Some(selected_learning_path_saved.get_untracked())
                    && let Some(v) = learning_paths::restore_active_pathway(saved.learning_path)
                {
                    selected_learning_path.set(v);
                    selected_learning_path_saved.set(true);
                }
                // Issue 180: the active pathway resumes with the retained
                // settings; retired IDs fall back to no active pathway.
                if baseline.active_pathway.as_ref() == active_pathway.get_untracked().as_ref()
                    && let Some(v) = learning_paths::restore_active_pathway(saved.active_pathway)
                {
                    active_pathway.set(Some(v));
                }
                if let Some(mut bars) = saved
                    .selected_bars
                    .filter(|_| untouched!(selected_bars.get_untracked(), selected_bars))
                {
                    bars.sort_unstable();
                    bars.dedup();
                    selected_bars.set(bars);
                } else if untouched!(selected_bars.get_untracked(), selected_bars)
                    && let (Some(start), Some(end)) =
                        (saved.selection_start_bar, saved.selection_end_bar)
                {
                    if let Some(hash) = saved
                        .last_import_hash
                        .filter(|hash| selected_import.get_untracked().as_ref() != Some(hash))
                    {
                        pending_legacy_selection.set(Some((hash, start, end)));
                    } else {
                        selected_bars.set(legacy_selected_bars(
                            &exercise.get_untracked(),
                            start,
                            end,
                        ));
                    }
                }
                if let Some(v) = saved
                    .latency_ms
                    .filter(|_| untouched!(latency_ms.get_untracked(), latency_ms))
                {
                    latency_ms.set(v);
                }
                if let Some(v) = saved
                    .on_time_ms
                    .filter(|_| untouched!(on_time_ms.get_untracked(), on_time_ms))
                {
                    on_time_ms.set(v);
                }
                if let Some(v) = saved
                    .excellent_ms
                    .filter(|_| untouched!(excellent_ms.get_untracked(), excellent_ms))
                {
                    excellent_ms.set(v);
                }
                // Adaptive precision (issue 209): restore the persisted
                // capability state; absent, invalid or legacy data falls
                // back to the cold-start default inside `from_state`.
                if untouched!(precision_tracker.borrow().state().clone(), precision)
                    && let Some(state) = saved.precision
                {
                    let mut tracker = precision_tracker.borrow_mut();
                    *tracker = PrecisionTracker::from_state(state);
                    precision_tolerance.set(tracker.tolerance_ms());
                }
                // #361: restore the learner's observation opt-out and the last
                // dismissed evidence identity so unchanged evidence stays quiet.
                if untouched!(
                    diagnosis_policy.borrow().preference() == DiagnosisPreference::Enabled,
                    diagnosis_enabled
                ) && let Some(enabled) = saved.diagnosis_enabled
                {
                    let mut policy = diagnosis_policy.borrow_mut();
                    if enabled {
                        policy.enable();
                    } else {
                        policy.disable();
                    }
                }
                if baseline.diagnosis_dismissed.as_ref()
                    == diagnosis_dismissed_key.get_untracked().as_ref()
                    && let Some(key) = saved.diagnosis_dismissed
                {
                    diagnosis_dismissed_key.set(Some(key));
                }
                if let Some(v) = saved
                    .snare_note
                    .filter(|_| untouched!(snare_note.get_untracked(), snare_note))
                {
                    snare_note.set(v);
                }
                if let Some(v) = saved
                    .snare_channel
                    .filter(|_| untouched!(snare_channel.get_untracked(), snare_channel))
                {
                    snare_channel.set(v);
                }
                let has_saved_bindings = saved
                    .midi_bindings
                    .as_ref()
                    .is_some_and(|items| !items.is_empty());
                if let Some(bindings) = saved.midi_bindings.filter(|items| {
                    !items.is_empty() && untouched!(midi_bindings.get_untracked(), midi_bindings)
                }) {
                    if midi_bindings.get_untracked() != bindings
                        && coach_run::input_setup_change_invalidates_attempt(&phase.get_untracked())
                    {
                        invalidate_input_setup(input_setup_evidence, &drain_for_saved_settings);
                    }
                    midi_bindings.set(bindings);
                } else if !has_saved_bindings
                    && untouched!(midi_bindings.get_untracked(), midi_bindings)
                    && (saved.snare_note.is_some() || saved.snare_channel.is_some())
                {
                    let mut bindings = default_midi_bindings();
                    if let Some(snare) = bindings
                        .iter_mut()
                        .find(|binding| binding.instrument == Instrument::Snare)
                    {
                        snare.note = snare_note.get_untracked();
                        snare.channel = snare_channel.get_untracked();
                    }
                    if midi_bindings.get_untracked() != bindings
                        && coach_run::input_setup_change_invalidates_attempt(&phase.get_untracked())
                    {
                        invalidate_input_setup(input_setup_evidence, &drain_for_saved_settings);
                    }
                    midi_bindings.set(bindings);
                }
                set_volumes(
                    if snare_muted.get_untracked() {
                        0.0
                    } else {
                        snare_volume.get_untracked()
                    },
                    click_volume.get_untracked(),
                );
                settings_loaded.set(true);
                settings_persist.set(true);
                save_after_settings_load();
            }
            Err(error) => {
                settings_loaded.set(true);
                settings_error.set(Some(format!("Saved settings storage failed: {error:?}")));
            }
        }
    });

    let key_reset_run = reset_run.clone();
    let key_start_new_run = start_new_run.clone();
    let key_hit = hit_input.clone();
    let _key_pause_run = pause_run.clone();
    let _key_resume_run = resume_run.clone();
    // Capture activation before component handlers run. Transport and restart
    // own their toggle/reset semantics; loading a file still replaces the run.
    let interaction_pause = pause_run.clone();
    let control_interaction = Closure::wrap(Box::new(move |event: web_sys::Event| {
        if !matches!(
            phase.get_untracked().as_str(),
            "running" | "count_in" | "starting"
        ) {
            return;
        }
        let control = event
            .target()
            .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
            .and_then(|element| {
                element
                    .closest("button, input, select, textarea, summary, a[href]")
                    .ok()
                    .flatten()
            });
        // The diagnosis prompt steers the run through its own safe
        // boundary handoff (dismiss keeps looping, accept defers to the next
        // musical boundary), so interacting with it must not pause first.
        if let Some(control) = control
            && control
                .closest(
                    ".start-button, .adaptive-button, .restart-button, .view-toggle, \
                     .diagnosis-prompt",
                )
                .ok()
                .flatten()
                .is_none()
        {
            interaction_pause();
        }
    }) as Box<dyn FnMut(web_sys::Event)>);
    if let Some(document) = web_sys::window().and_then(|window| window.document()) {
        for name in ["click", "pointerdown", "change"] {
            let _ = document.add_event_listener_with_callback_and_bool(
                name,
                control_interaction.as_ref().unchecked_ref(),
                true,
            );
        }
    }
    control_interaction.forget();
    let outside_context_popup = Closure::wrap(Box::new(move |event: web_sys::Event| {
        let Some(popup) = context_popup.get_untracked() else {
            return;
        };
        let selector = match popup {
            ContextPopup::Bars => ".bar-selection-control",
            ContextPopup::Metronome => ".metronome-context",
            ContextPopup::Loops => ".loop-control",
        };
        // Inspect the dispatch-time composed path rather than the live target
        // tree: activating a control can remove or replace it before this
        // document listener runs (starting guided calibration does), and a
        // detached target would otherwise make an inside click look outside.
        let inside = event.composed_path().iter().any(|node| {
            node.dyn_ref::<web_sys::Element>()
                .is_some_and(|element| element.matches(selector).unwrap_or(false))
        });
        if !inside {
            context_popup.set(None);
        }
    }) as Box<dyn FnMut(web_sys::Event)>);
    if let Some(document) = web_sys::window().and_then(|window| window.document()) {
        let _ = document.add_event_listener_with_callback(
            "click",
            outside_context_popup.as_ref().unchecked_ref(),
        );
    }
    outside_context_popup.forget();
    let presenter_for_keys = presenter.clone();
    // Issue 181: escaping the results modal also disarms the pending
    // automatic pathway advancement.
    let cancel_for_keys = cancel_path_advance.clone();
    // Issue 212: clicking a control with the pointer leaves focus on it, so a
    // following Space would natively re-activate that control instead of
    // running the practice shortcut. Track whether the current focus came
    // from a pointer interaction: a pointerdown claims focus for the pointer
    // and any non-Space keydown hands it back to the keyboard. Tab focus and
    // programmatic focus never set the flag, so deliberate keyboard
    // navigation keeps native Space/Enter activation.
    let pointer_owns_focus = Rc::new(Cell::new(false));
    let focus_from_pointer = pointer_owns_focus.clone();
    let pointer_down_capture = Closure::wrap(Box::new(move |_event: web_sys::Event| {
        focus_from_pointer.set(true);
    }) as Box<dyn FnMut(web_sys::Event)>);
    let focus_from_key = pointer_owns_focus.clone();
    let pointer_key_capture = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
        // Space itself does not switch input modality: repeated Space presses
        // keep running the practice shortcut until another key or a new
        // pointer interaction occurs.
        if event.key() != " " {
            focus_from_key.set(false);
        }
    }) as Box<dyn FnMut(web_sys::KeyboardEvent)>);
    if let Some(document) = web_sys::window().and_then(|window| window.document()) {
        let _ = document.add_event_listener_with_callback_and_bool(
            "pointerdown",
            pointer_down_capture.as_ref().unchecked_ref(),
            true,
        );
        let _ = document.add_event_listener_with_callback_and_bool(
            "keydown",
            pointer_key_capture.as_ref().unchecked_ref(),
            true,
        );
    }
    pointer_down_capture.forget();
    pointer_key_capture.forget();
    let pointer_owns_focus_in_keys = pointer_owns_focus.clone();
    let keyboard = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
        // A held computer key generates synthetic keydown events at the OS
        // repeat interval. Those are not additional physical drum strikes and
        // otherwise form a misleading, evenly spaced row of unmatched hits.
        if event.repeat() {
            return;
        }
        // Leave native browser shortcuts (reload, find, tab switching, …) to
        // the browser. Rudiment's unmodified single-key practice shortcuts must
        // never swallow or impersonate them.
        if event.ctrl_key() || event.meta_key() || event.alt_key() {
            return;
        }
        // Onboarding is a blocking first-run surface with the workspace inert
        // behind it. No global practice shortcut may start hidden playback
        // there; controls inside onboarding keep their native keyboard
        // behaviour because this handler simply returns. Guided calibration
        // runs on that surface and deliberately listens for drum strikes, so
        // its kit keys must still reach the hit path while an attempt is live.
        if onboarding_open.get_untracked()
            && (calibration_targets.get_untracked().is_empty()
                || keyboard_drum_binding(&event.key().to_lowercase()).is_none())
        {
            return;
        }
        // The player chooser is a blocking surface with the workspace inert
        // behind it. Space (and demo drum keys, through the hit path) must not
        // start hidden playback there, while controls inside the chooser keep
        // their native keyboard behaviour because this handler simply returns.
        if profile_picker_open.get_untracked() {
            return;
        }
        if event.key() == "Escape"
            && let Some(popup) = context_popup.get_untracked()
        {
            event.prevent_default();
            context_popup.set(None);
            focus_popup_trigger(popup);
            return;
        }
        if event.default_prevented() {
            return;
        }
        if let Some((hash, _)) = pending_import_delete.get_untracked() {
            match event.key().to_lowercase().as_str() {
                "escape" => {
                    event.prevent_default();
                    event.stop_immediate_propagation();
                    library_ui::dismiss_import_delete(pending_import_delete, hash);
                }
                "tab" if !event.default_prevented() => {
                    trap_dialog_tab(&event, "#import-delete-dialog");
                }
                _ => {}
            }
            return;
        }
        if learning_paths_open.get_untracked() {
            match event.key().to_lowercase().as_str() {
                "escape" => {
                    event.prevent_default();
                    learning_paths_open.set(false);
                    restore_learning_paths_focus();
                    return;
                }
                "tab" => {
                    // Focus can sit on the page body after a programmatic blur;
                    // keep navigation inside the open modal here as well.
                    if !event.default_prevented() {
                        trap_dialog_tab(&event, "#learning-paths-dialog");
                    }
                    return;
                }
                // Swallow transport shortcuts so browsing paths never starts a
                // run or restarts playback behind the modal.
                "j" => {}
                " " if keyboard_targets_control(&event) => return,
                " " | "r" => {
                    event.prevent_default();
                    return;
                }
                _ => return,
            }
        }
        if library_open.get_untracked() {
            if event.key() == "Escape" {
                event.prevent_default();
                pending_import_delete.set(None);
                library_open.set(false);
                library_ui::restore_library_focus();
            // Swallow j/r/space only outside editable controls: on a real
            // browser keyboard, prevent_default() on the search field's keydown
            // stops the character from being inserted (issue 133).
            } else if !keyboard_targets_form_field(&event)
                && (matches!(event.key().to_lowercase().as_str(), "j" | "r")
                    || (event.key() == " " && !keyboard_targets_control(&event)))
            {
                event.prevent_default();
            }
            return;
        }
        if stats_open.get_untracked() {
            match event.key().to_lowercase().as_str() {
                "tab" => {
                    // Focus can be on the page body after a programmatic blur.
                    // The dialog-local handler cannot see that event, so keep
                    // keyboard navigation inside the open modal here as well.
                    if !event.default_prevented() {
                        trap_dialog_tab(&event, "#stats-dialog");
                    }
                    return;
                }
                "escape" => {
                    event.prevent_default();
                    stats_open.set(false);
                    restore_stats_focus();
                    return;
                }
                "j" => {}
                " " if keyboard_targets_control(&event) => return,
                " " | "r" => {
                    event.prevent_default();
                    return;
                }
                _ => return,
            }
        }
        if result_modal_open.get_untracked() {
            match event.key().to_lowercase().as_str() {
                "escape" => {
                    event.prevent_default();
                    dismiss_result(
                        result_modal_open,
                        result_dismiss_after_ms,
                        historical_result,
                        stats_open,
                        &cancel_for_keys,
                    );
                    return;
                }
                "j" => {}
                " " if keyboard_targets_control(&event) => return,
                " " | "r" => {
                    event.prevent_default();
                    return;
                }
                _ => return,
            }
        }
        if settings_open.get_untracked()
            && keyboard_drum_binding(&event.key().to_lowercase()).is_none()
        {
            return;
        }
        let target = event
            .target()
            .and_then(|target| target.dyn_into::<web_sys::HtmlElement>().ok());
        // Issue 212: Space on a deliberately focused control (Tab or
        // programmatic focus) keeps native activation. After pointer
        // interaction the practice shortcut takes precedence instead of
        // re-activating the control the pointer happened to focus: in the
        // idle/complete phases the handler below starts a run, and native
        // behaviour still applies in every other phase.
        if event.key() == " "
            && keyboard_targets_control(&event)
            && !(pointer_owns_focus_in_keys.get()
                && matches!(phase.get_untracked().as_str(), "idle" | "complete"))
        {
            return;
        }
        let typing = target
            .as_ref()
            .map(|element| matches!(element.tag_name().as_str(), "INPUT" | "SELECT" | "TEXTAREA"))
            .unwrap_or(false);
        if typing {
            return;
        }
        match event.key().to_lowercase().as_str() {
            " " => {
                event.prevent_default();
                match phase.get_untracked().as_str() {
                    "idle" | "complete" => {
                        technique_drill.set(false);
                        observed.set(vec![]);
                        presenter_for_keys.replace(vec![]);
                        result.set(None);
                        key_start_new_run(ExecutionStart::resolve(
                            CountIn::from_stored(count_in.get_untracked()),
                            false,
                        ));
                    }
                    _ => {}
                }
            }
            "r" => {
                event.prevent_default();
                if event.shift_key() {
                    // Issue 393/745: an explicit keyboard route to the full
                    // reset, so the double gesture is never the only way to
                    // reach it. It applies immediately without a confirmation.
                    reset_exercise_defaults_for_keys();
                } else {
                    key_reset_run();
                }
            }
            // Every other key with a kit binding is a demo drum strike; keys
            // without one are left to the browser and any focused control.
            key if let Some((instrument, articulation)) = keyboard_drum_binding(key) => {
                event.prevent_default();
                let receipt_ms = web_sys::window().unwrap().performance().unwrap().now();
                key_hit(
                    keyboard_event_time_ms(event.time_stamp(), receipt_ms),
                    instrument,
                    articulation,
                    108,
                    InputSource::Demo,
                    None,
                    None,
                );
            }
            _ => {}
        }
    }) as Box<dyn FnMut(web_sys::KeyboardEvent)>);
    let _ = web_sys::window()
        .unwrap()
        .add_event_listener_with_callback("keydown", keyboard.as_ref().unchecked_ref());
    keyboard.forget();

    let visibility_pause = pause_run.clone();
    let visibility = Closure::wrap(Box::new(move || {
        if !matches!(
            phase.get_untracked().as_str(),
            "running" | "count_in" | "starting"
        ) {
            return;
        }
        let hidden = web_sys::window()
            .and_then(|window| window.document())
            .map(|document| document.visibility_state() == web_sys::VisibilityState::Hidden)
            .unwrap_or(false);
        // Background policy: pause when the page is hidden. On returning, also
        // recover a run the OS froze mid-flight. Mobile browsers suspend the
        // output AudioContext in the background, and the transport clock
        // derives from that context, so a returned page can stay nominally
        // "playing" while silent and visually frozen: the animation frames are
        // live again but never reach the run's end. A clean pause gives the
        // correct Play button and a defined resume position; the resume path
        // re-unlocks the context and restarts from there.
        if hidden || !audio_output_running() {
            visibility_pause();
        }
    }) as Box<dyn FnMut()>);
    if let Some(document) = web_sys::window().and_then(|window| window.document()) {
        let _ = document.add_event_listener_with_callback(
            "visibilitychange",
            visibility.as_ref().unchecked_ref(),
        );
    }
    visibility.forget();

    let button_pause = pause_run.clone();
    let button_resume = resume_run.clone();
    let connect_cb = midi_callback.clone();
    let connect_action: Rc<dyn Fn()> = {
        let callback = connect_cb.clone();
        Rc::new(move || {
            midi_status.set("Requesting permission…".into());
            let audio_promise = ensure_audio();
            let midi_promise = connect_midi(callback.as_ref().as_ref().unchecked_ref());
            spawn_local(async move {
                match JsFuture::from(audio_promise).await {
                    Ok(_) => {
                        set_volumes(
                            if snare_muted.get_untracked() {
                                0.0
                            } else {
                                snare_volume.get_untracked()
                            },
                            click_volume.get_untracked(),
                        );
                    }
                    Err(error) => {
                        let detail = error.as_string().unwrap_or_else(|| format!("{error:?}"));
                        import_error.set(Some(format!("Audio failed: {detail}")));
                    }
                }
                let _ = JsFuture::from(midi_promise).await;
            });
        })
    };
    let choose_cb = file_callback.clone();
    let stop_for_import = stop_for_navigation.clone();
    let save_touched = |field| -> Rc<dyn Fn()> {
        let save = save_current_settings.clone();
        let touch = touch_hydration.clone();
        Rc::new(move || {
            touch(field);
            save();
        })
    };
    let save_snare_mute = save_touched("snare_muted");
    let save_snare_reference_mode = save_touched("snare_reference_mode");
    let save_snare_volume = save_touched("snare_volume");
    let save_loops = StoredValue::new_local(save_touched("loops"));
    let save_repeat_bar = save_touched("repeat_bar_until_good");
    let save_repeat_tolerance = save_touched("repeat_tolerance");
    let save_diagnosis_view = StoredValue::new_local(save_current_settings.clone());
    let trial_begin_view = StoredValue::new_local(trial_begin_holder.clone());
    let pending_trial_view = StoredValue::new_local(pending_trial_recommendation.clone());
    let save_selection_all = save_touched("selected_bars");
    let save_cal_reset = save_touched("latency_ms");
    let save_cal_manual = save_touched("latency_ms");
    let save_cal_apply = save_touched("latency_ms");
    // Guided calibration results (issue 274): Apply persists the suggested
    // offset through the existing settings pipeline and it affects score
    // feedback exactly like the manual slider. Retry restarts cleanly;
    // Cancel, failure and navigation leave the previous value untouched.
    let cal_apply: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(outcome) = calibration_result.get_untracked()
            && outcome.consistent
            && let Some(offset) = outcome.suggested_offset_ms
        {
            latency_ms.set(offset);
            save_cal_apply();
        }
        calibration_result.set(None);
        calibration_stage.set(CalibrationStage::Idle);
    });
    let cal_start_for_retry = cal_start.clone();
    let cal_cancel_for_retry = cal_cancel.clone();
    let cal_retry: Rc<dyn Fn()> = Rc::new(move || {
        cal_cancel_for_retry();
        cal_start_for_retry();
    });
    // The Reset button belongs to the onboarding calibration surface
    // (issue 286): it clears the current offset like the manual slider's
    // negative extreme and stops any residual guided state.
    let cal_reset_latency = latency_ms;
    let cal_reset_targets = calibration_targets;
    let cal_reset_save = save_cal_reset.clone();
    let cal_reset: Rc<dyn Fn()> = Rc::new(move || {
        cal_reset_latency.set(0.0);
        cal_reset_targets.set(Vec::new());
        cal_reset_save();
    });
    // The calibration view closures sit inside `<Show>` children, whose
    // closures must stay `Fn + Send + Sync`; the codebase pattern is a
    // `Copy` stored handle fetched inside each event closure. The handles
    // serve the onboarding calibration surface (issue 286).
    let cal_start_view = StoredValue::new_local(cal_start);
    let start_drill_view = StoredValue::new_local(start_new_run.clone());
    let cal_apply_view = StoredValue::new_local(cal_apply);
    let cal_retry_view = StoredValue::new_local(cal_retry);
    let cal_cancel_view = StoredValue::new_local(cal_cancel);
    let cal_reset_view = StoredValue::new_local(cal_reset);
    let save_cal_manual_view = StoredValue::new_local(save_cal_manual);
    let save_on_time = save_touched("on_time_ms");
    let save_excellent = save_touched("excellent_ms");
    let save_auto_statistics = save_touched("auto_show_statistics");
    let cancel_startup_for_workspace_click = cancel_startup_session.clone();
    let cancel_startup_for_workspace_pointer = cancel_startup_session.clone();
    let cancel_startup_for_workspace_key = cancel_startup_session.clone();
    // Entering the practice workspace closes onboarding for this session. The
    // opt-out is persisted only when "Don't show me this again" is checked.
    let enter_practice: Rc<dyn Fn()> = Rc::new(move || {
        let from_settings = onboarding_from_settings.get_untracked();
        warm_up_request.update(|request| *request += 1);
        warm_up_loading.set(false);
        if onboarding_skip.get_untracked() {
            save_onboarding_skip(true);
        }
        onboarding_open.set(false);
        // Setup opened from Settings is a round trip: return keyboard focus to
        // the control that opened it instead of leaving it on the document.
        if from_settings {
            restore_settings_focus_deferred();
        }
    });
    let enter_practice_action = enter_practice.clone();
    let start_warm_up_onboarding = StoredValue::new_local(start_warm_up);
    let presenter_view = presenter.clone();
    // Issue 181: handles for the results-modal view closures — the prominent
    // manual "Next exercise" action and the visible countdown controls.
    // StoredValues keep the non-Send closures usable inside reactive view
    // blocks, mirroring the existing bar-selection pattern.
    let fire_for_view = StoredValue::new_local(fire_path_advance.clone());
    let pause_for_view = StoredValue::new_local(pause_path_advance.clone());
    let resume_for_view = StoredValue::new_local(resume_path_advance.clone());
    let cancel_for_view = StoredValue::new_local(cancel_path_advance.clone());
    let cancel_for_backdrop = cancel_path_advance.clone();
    let cancel_for_dialog = cancel_path_advance.clone();
    let cancel_for_close = cancel_path_advance.clone();
    let cancel_for_footer = cancel_path_advance.clone();
    let coach_clue_request_for_clear = StoredValue::new_local(coach_clue_request.clone());
    let input_setup_evidence_for_reset_settings = input_setup_evidence;
    let drain_for_reset_settings = StoredValue::new_local(drain_slot.clone());
    let touch_for_reset_settings = StoredValue::new_local(touch_hydration.clone());
    view! {
      <section id="onboarding" class=move || if profile_registry_ready.get() && onboarding_open.get(){"onboarding"}else{"onboarding hidden"} aria-labelledby="onboarding-title">
        <div class="onboarding-card">
          <span class="eyebrow">"WELCOME TO RUDIMENT"</span>
          <h1 id="onboarding-title" tabindex="-1">"Let's get you set up."</h1>
          <p class="onboarding-intro">"Pick how you want the music displayed and connect your drum kit if you have one. You can always change these settings in the Settings drawer."</p>
          <fieldset class="onboarding-display">
            <legend>"Practice display"</legend>
            <div class="onboarding-display-options">
              <button type="button" class=move || if !highway.get(){"active"}else{""} aria-pressed=move || (!highway.get()).to_string() on:click=move |_|{highway.set(false);save_highway_mode(false);}>
                <strong>"Notation"</strong>
                <span>"A written drum score, like sheet music"</span>
              </button>
              <button type="button" class=move || if highway.get(){"active"}else{""} aria-pressed=move || highway.get().to_string() on:click=move |_|{highway.set(true);save_highway_mode(true);}>
                <strong>"Highway"</strong>
                <span>"Scrolling lanes, like a rhythm game"</span>
              </button>
            </div>
          </fieldset>
          <section class="onboarding-midi">
            <h2>"MIDI drums"</h2>
            <p class="help">"Optional. Connect your kit now, or continue without MIDI and use keyboard or demo input. If your browser asks to use MIDI, allow it so Rudiment can see your drums."</p>
            <MidiConfigSection midi_status=midi_status midi_ports=midi_ports selected_midi=selected_midi midi_learn=midi_learn midi_bindings=midi_bindings diagnostics=diagnostics stamp_audit=stamp_audit midi_wrapper_version=midi_wrapper_version diagnostics_ring=diagnostics_ring.clone() diagnostics_observers=diagnostics_observers surface_open=onboarding_open connect=connect_action.clone()/>
          </section>
          // Issue 286: the guided calibration surface for startup setup.
          // It is optional — keyboard users and returning profiles go
          // straight to practice. It is mounted only while onboarding is open
          // and is now the only calibration surface (issue 345).
          <Show when=move || onboarding_open.get()>
            <section class="onboarding-calibration">
              <h2>"Latency calibration"</h2>
              <p class="help">"Optional. Tune the offset now, or practice without it."</p>
              <CalibrationSection latency_ms=latency_ms calibration_stage=calibration_stage calibration_pulse=calibration_pulse calibration_count_in_left=calibration_count_in_left calibration_cue_number=calibration_cue_number calibration_result=calibration_result calibration_error=calibration_error start=cal_start_view apply=cal_apply_view retry=cal_retry_view cancel=cal_cancel_view reset=cal_reset_view save_manual=save_cal_manual_view/>
            </section>
          </Show>
          <label class="toggle-row onboarding-skip"><input type="checkbox" prop:checked=move || onboarding_skip.get() on:change=move |event|onboarding_skip.set(event_target_checked(&event))/><span>"Don't show me this again"</span></label>
          <div class="onboarding-actions">
            <button id="onboarding-warm-up" type="button" disabled=move || !warm_up_history_ready.get() || !warm_up_sessions_ready.get() || !warm_up_favourites_ready.get() || warm_up_loading.get() on:click=move |_|start_warm_up_onboarding.get_value()(None,None)>{move || if warm_up_loading.get(){"Preparing warm-up…"}else{"Start personalised warm-up"}}</button>
            <button id="onboarding-enter" class="primary" on:click=move |_|enter_practice_action()>"Enter practice workspace"</button>
          </div>
          <Show when=move || warm_up_error.get().is_some()>
            <p class="onboarding-warm-up-error" role="alert">{move || warm_up_error.get().unwrap_or_default()}</p>
          </Show>
        </div>
      </section>
      // Issue 391/454: the full-screen player chooser is both the blocking
      // startup page and the place where players are managed. Settings only
      // reopens it, so adding, renaming or deleting never requires Settings.
      <section id="profile-picker" class=move || if profile_registry_ready.get() && profile_picker_open.get() && !onboarding_open.get() {"player-picker"}else{"player-picker hidden"} role="dialog" aria-modal="true" aria-labelledby="profile-picker-title">
        <div class="player-picker-card">
          <span class="eyebrow">"LOCAL PLAYERS"</span>
          <h1 id="profile-picker-title">"Who's playing?"</h1>
          <p class="player-picker-intro">"Choose your profile to load your own practice history, progress and settings. MIDI setup is shared by everyone on this device."</p>
          <div class="player-picker-grid">
            {move || {
              let registry=profile_registry.get();
              let active=registry.active_id;
              registry.profiles.into_iter().map(|profile| {
                let id=profile.id.clone();
                let select_id=id.clone();
                let rename=profile.clone();
                let name=profile.name.clone();
                let is_active=active.as_deref()==Some(id.as_str());
                view!{
                  <div class="player-entry" data-player-id=id>
                    <button class="player-card" type="button" on:click=move |_|{let id=select_id.clone();spawn_local(async move{match JsFuture::from(select_profile(&id)).await{Ok(value)=>{if value.as_bool()!=Some(true){profile_error.set(Some("That player is no longer available.".into()));}},Err(error)=>{profile_error.set(Some(format!("Player could not be opened: {}",error.as_string().unwrap_or_else(||format!("{error:?}")))));}}});}>
                      <span class="player-avatar" aria-hidden="true"><UserRound size=44/></span>
                      <span class="player-name">{name.clone()}</span>
                      {is_active.then(||view!{<span class="player-active">"Playing now"</span>})}
                    </button>
                    <div class="player-manage" role="group" aria-label=format!("Manage {name}")>
                      <button type="button" class="player-manage-button player-edit" aria-label=format!("Rename {name}") on:click=move |_|{profile_error.set(None);profile_name.set(rename.name.clone());profile_prompt.set(Some(ProfilePrompt::Rename(rename.clone())));}><Pencil size=18/></button>
                    </div>
                  </div>
                }
              }).collect_view()
            }}
            <div class="player-entry player-entry-add">
              <button id="add-player" class="player-card player-card-add" type="button" on:click=move |_|{profile_error.set(None);profile_name.set(String::new());profile_prompt.set(Some(ProfilePrompt::Add));}>
                <span class="player-avatar player-avatar-add" aria-hidden="true"><Plus size=44/></span>
                <span class="player-name">"Add player"</span>
              </button>
            </div>
          </div>
          {move || profile_error.get().map(|error| view!{<p class="error-row" role="alert">{error}</p>})}
        </div>
      </section>
      <main class=move || if profile_registry_ready.get() && !profile_selection_pending.get() {"app"}else{"app hidden"} inert=move || !profile_registry_ready.get() || profile_selection_pending.get() || onboarding_open.get() || profile_picker_open.get() on:click=move |_|cancel_startup_for_workspace_click() on:pointerdown=move |_|cancel_startup_for_workspace_pointer() on:keydown=move |event:web_sys::KeyboardEvent|{
        let native_activation = matches!(event.key().as_str()," "|"Enter")
          && event.target()
            .and_then(|target|target.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|target|matches!(target.tag_name().as_str(),"BUTTON"|"INPUT")||target.get_attribute("role").as_deref()==Some("button"));
        if !native_activation&&!matches!(event.key().as_str(),"Tab"|"Shift"|"Control"|"Alt"|"Meta"){
          cancel_startup_for_workspace_key();
        }
      }>
        <p class="exercise-heading sr-only" role="status"><span class="eyebrow">"CURRENT EXERCISE"</span><strong>{move || exercise.get().title}</strong></p>
        {move || {
          let id = exercise.get().id;
          builtin_catalogue().iter().find(|entry| entry.id == id).and_then(|entry| entry.practice_cue.as_ref().map(|cue| (entry.title.clone(), cue.clone(), entry.unscored_drill.clone()))).map(|(title, cue, drill)| {
            let start = start_drill_view;
            let drill_text = drill.clone();
            view! {
              <aside class="exercise-guidance" aria-label="Exercise guidance">
                <div>
                  <span class="eyebrow">"PRACTICE NOTE"</span>
                  <strong>{title}</strong>
                  <p>{cue}</p>
                  {drill_text.map(|text| view!{<p class="technique-drill-note" role="status">{text}</p>})}
                  <Show when=move || technique_drill.get()>
                    <p class="technique-drill-active" role="status">"Technique drill active — hits are not scored and no result is saved."</p>
                  </Show>
                </div>
                {drill.map(|_| view! {
                  <button id="technique-drill-start" type="button" disabled=move || adaptive_mode.get() || !matches!(phase.get().as_str(), "idle" | "complete") on:click=move |_| {
                    let start = start.get_value();
                    technique_drill.set(true);
                    observed.set(vec![]);
                    result.set(None);
                    start(ExecutionStart::resolve(CountIn::from_stored(count_in.get_untracked()), false));
                  }>"Start technique drill (unscored)"</button>
                })}
              </aside>
            }
          })
        }}

          {move || history_read_error.get().map(|message| view! {
            <div class="history-read-error" role="alert">
              <p>{message}</p>
              <button type="button" on:click=move |_| spawn_local(reload_history(
                  history, incomplete_history, warm_up_history_ready, history_read_error,
              ))>"Retry history load"</button>
            </div>
          })}
          <section class=move || if highway.get() && !diagnostic_highway_disabled.get(){"workspace highway-workspace"}else{"workspace"}>
            <section id="score-card" class=move || if highway.get() && !diagnostic_highway_disabled.get(){"score-card highway-active"}else if notation_dark.get(){"score-card notation-dark"}else{"score-card"}>
              <div class="score-meta">
                <div class="score-actions" role="group" aria-label="Workspace actions">
                  <button id="view-toggle" class="stats-trigger view-toggle" type="button" aria-label=move || if highway.get(){"Switch to Notation"}else{"Switch to Highway"} title=move || if highway.get(){"Switch to Notation"}else{"Switch to Highway"} on:click=move |_|{let next=!highway.get_untracked();highway.set(next);save_highway_mode(next);}>{move || if highway.get(){view!{<ListMusic size=19/>}.into_any()}else{view!{<ChartGantt size=19/>}.into_any()}}</button>
                  {pathway_ui::pathway_trigger(active_pathway,learning_paths_open,selected_learning_path,learning_paths_detail)}
                  {library_ui::library_trigger(library_ui::LibraryTriggerInputs {
                    library_open,
                    saved_imports,
                    pending_import_delete,
                  })}
                  <button id="stats-trigger" class="stats-trigger" aria-label="Stats" title="Performance history" aria-haspopup="dialog" aria-expanded=move || stats_open.get().to_string() on:click=move |_|{stats_open.set(true);focus_stats_close();practice_time_ms.set(None);let promise=load_practice_time();spawn_local(async move{match JsFuture::from(promise).await{Ok(value)=>practice_time_ms.set(value.as_f64()),Err(error)=>import_error.set(Some(format!("Practice time could not load: {error:?}")))}});}><ChartNoAxesCombined size=19/></button>
                  <button id="settings-trigger" class="stats-trigger settings-trigger" aria-label="Open settings" title="Rudiment settings" aria-haspopup="dialog" aria-expanded=move || settings_open.get().to_string() on:click=move |_|{diagnostics_open.set(false);settings_open.set(true);focus_settings_close();}><SettingsIcon size=19/></button>
                </div>
                <div class="metronome-context">
                  <div class="metronome-anchor">
                    <button id="visual-metronome" class="visual-metronome" type="button" aria-label=move || format!("Metronome settings, {:.0} BPM", bpm.get()) aria-haspopup="dialog" aria-controls="metronome-popover" aria-expanded=move || (context_popup.get()==Some(ContextPopup::Metronome)).to_string() on:click=move |_|context_popup.update(|popup|*popup=if *popup==Some(ContextPopup::Metronome){None}else{Some(ContextPopup::Metronome)})>
                      <span class="visual-metronome-beats" style=move || format!("--metronome-beats:{}",metronome_cells.get()) data-beats=move || metronome_cells.get().to_string() aria-hidden="true">{move || {
                        metronome_groups.get().into_iter().enumerate().map(|(beat,steps)| {
                          let state=beat_pattern.get().state(beat);
                          let group_class=match state{BeatState::Accent=>"visual-metronome-beat-group accented",BeatState::Muted=>"visual-metronome-beat-group muted",BeatState::Normal=>"visual-metronome-beat-group"};
                          view!{
                          <span class=group_class>{(0..steps).map(|step| {
                            // k/grid places light k on its equal slot inside the
                            // interval to the next main beat (see workspace.css).
                            // The denominator is the SELECTED grid, not this
                            // group's length: a partial group still represents
                            // a whole beat, so its lights keep their positions.
                            let grid=subdivision.get().max(1) as f64;
                            let offset=if step>0{Some(format!("--metronome-sub-offset:{}",step as f64/grid))}else{None};
                            view!{
                              <i class={if step==0 {"visual-metronome-beat"} else {"visual-metronome-subdivision"}} style=offset>
                                <span class="visual-metronome-glow"></span>
                                <span class="visual-metronome-highlight"></span>
                              </i>
                            }
                          }).collect_view()}</span>
                          }
                        }).collect_view()
                      }}</span>
                      <small class="visual-metronome-label" aria-hidden="true">{move || format!("{:.0} BPM", bpm.get())}</small>
                    </button>
                    <div id="metronome-popover" class=move || if context_popup.get()==Some(ContextPopup::Metronome){"bar-selection-popover metronome-popover"}else{"bar-selection-popover metronome-popover hidden"} role="dialog" aria-label="Metronome">
                      <div class="bar-selection-popover-head"><strong>"Metronome"</strong><button class="bar-selection-close" type="button" aria-label="Close metronome settings" on:click=move |_|{context_popup.set(None);focus_popup_trigger(ContextPopup::Metronome);}><X size=15/></button></div>
                      <MetronomeSettings bpm=bpm count_in=count_in subdivision=subdivision timbre=timbre metronome=metronome click_volume=click_volume click_mix=click_mix beat_pattern=beat_pattern beat_cells=metronome_beats gap_cycle=gap_cycle snare_volume=snare_volume snare_muted=snare_muted error=metronome_preview_error change_tempo=change_tempo.clone() save=save_current_settings.clone() touch=touch_hydration.clone() default_bpm=default_bpm popup=true/>
                    </div>
                  </div>
                </div>
              </div>
              <div id="notation" class="notation" role="region" aria-label="Musical notation" aria-live="off" tabindex="0"></div>
              {coach_ui::coach_cue_view(coach_ui::CoachCueInputs { adaptive_mode, coach_cue })}
              <div id="highway" class=move || if highway.get() && !diagnostic_highway_disabled.get(){"highway-view"}else{"highway-view hidden"} role="region" aria-label="Drum highway">
                <div id="highway-timeline" class="highway-timeline"></div>
                <p id="highway-error" class="highway-error hidden" role="status"></p>
              </div>
              {coach_ui::coach_splash_view(coach_ui::CoachSplashInputs { adaptive_splash, coach_preview_splash })}
              // Issue 284: the pathway success announcement outlives the
              // results modal during the automatic transition and stays
              // visible while the next exercise loads, in the same
              // unobtrusive overlay presentation as the adaptive transitions.
              // While the modal is open the announcement lives inside the
              // modal instead, so the two never duplicate at once.
              {pathway_ui::pathway_announcement(result_modal_open,path_announcement)}
              // #361: a lightweight, dismissible diagnosis at the settled
              // attempt boundary. It never changes tempo, metronome or
              // precision, never offers an automated cycle (that is part 2),
              // and routes practice through the existing manual bar selection.
              {coach_prompts::diagnosis_view(coach_prompts::DiagnosisInputs {
                diagnosis_prompt,
                trial_begin_view,
                pending_trial_view,
                phase,
                diagnosis_policy_view,
                save_diagnosis_view,
                diagnosis_dismissed_key,
                diagnosis_run_dismissed,
              })}
              {coach_prompts::trial_view(coach_prompts::TrialInputs {
                trial_prompt,
                trial_session_view,
                save_diagnosis_view,
                exercise,
                bpm,
                selected_bars,
                loops,
                repeat_bar_until_good,
                trial_precision_hold,
                precision_tolerance,
                phase,
                selection_changed,
                metronome,
                subdivision,
              })}
              <div class=move || if import_error.get().is_some()||settings_error.get().is_some(){"error-row"}else{"error-row hidden"}>{move || import_error.get().or_else(||settings_error.get()).unwrap_or_default()}</div>
              <div class="position-row">
                <div class=move || if context_popup.get()==Some(ContextPopup::Bars){"bar-selection-control open"}else{"bar-selection-control"}>
                  <button id="bar-selection-trigger" class="bar-selection-trigger" type="button" aria-labelledby="bar-selection-label bar-selection-current" aria-haspopup="dialog" aria-controls="bar-selection-popover" aria-expanded=move || (context_popup.get()==Some(ContextPopup::Bars)).to_string() on:click=move |_|context_popup.update(|popup|*popup=if *popup==Some(ContextPopup::Bars){None}else{Some(ContextPopup::Bars)})><span id="bar-selection-label" class="sr-only">"Select bars"</span><span id="bar-selection-current">{move || {let sequence=bar_sequence.get();let total=sequence.total_bars();let current=displayed_bar.get();if repeat_bar_until_good.get(){format!("BAR {current} / {total} · TRY {}",bar_attempt.get())}else{format!("BAR {current} / {total}")}}}</span></button>
                  <div id="bar-selection-popover" class=move || if context_popup.get()==Some(ContextPopup::Bars){"bar-selection-popover"}else{"bar-selection-popover hidden"} role="dialog" aria-label="Bar selection">
                    <div class="bar-selection-popover-head"><strong>"Practise bars"</strong><button class="bar-selection-close" type="button" aria-label="Close bar selection" on:click=move |_|{context_popup.set(None);focus_popup_trigger(ContextPopup::Bars);}><X size=15/></button></div>
                    <div class="bar-checkboxes" role="group" aria-label="Individual practice bars">{move || {let count=total_bars(&exercise.get());let toggle=toggle_bar.get_value();(0..count).map(|bar|{let toggle=toggle.clone();view!{<label><input type="checkbox" disabled=move || adaptive_session_active.get() || trial_prompt.get().is_some() aria-label=format!("Bar {}",bar+1) prop:checked=move || selected_bars.get().binary_search(&bar).is_ok() on:change=move |_|toggle(bar)/><span>{format!("Bar {}",bar+1)}</span></label>}}).collect_view()}}</div>
                    <button class="select-all-bars" type="button" on:click=move |_|{if phase.get_untracked()=="paused" && !selected_bars.get_untracked().is_empty(){selection_changed.set(true);}selected_bars.set(vec![]);save_selection_all();}>"All bars"</button>
                    <small>{move || {let bars=selected_bars.get();if bars.is_empty(){"All bars · Performance when played once".into()}else{format!("{} selected · Practice",bars.iter().map(|bar|format!("{}",bar+1)).collect::<Vec<_>>().join(", "))}}}</small>
                  </div>
                </div>
                <div class="timeline"><i style=move || {let sequence=bar_sequence.get();let fraction=(((timeline_beat.get().max(sequence.origin())-sequence.origin())/sequence.length()*100.0).rem_euclid(100.0).clamp(0.0,100.0))/100.0;format!("transform:scaleX({:.4})",fraction)}></i></div>
                <div class=move || if context_popup.get()==Some(ContextPopup::Loops){"loop-control open"}else{"loop-control"}>
                  <button id="loop-control-trigger" class="loop-control-trigger" type="button" disabled=move || adaptive_session_active.get() || trial_prompt.get().is_some() aria-haspopup="dialog" aria-controls="loop-selection-popover" aria-expanded=move || (context_popup.get()==Some(ContextPopup::Loops)).to_string() aria-label=move || format!("Loops: {}", displayed_loop.get()) title="Choose how many times to play the selected bars" on:click=move |_|context_popup.update(|popup|*popup=if *popup==Some(ContextPopup::Loops){None}else{Some(ContextPopup::Loops)})>{move || displayed_loop.get()}</button>
                  <div id="loop-selection-popover" class=move || if context_popup.get()==Some(ContextPopup::Loops){"bar-selection-popover loop-selection-popover"}else{"bar-selection-popover loop-selection-popover hidden"} role="dialog" aria-label="Loop count">
                    <div class="bar-selection-popover-head"><strong>"Loops"</strong><button class="bar-selection-close" type="button" aria-label="Close loop count selector" on:click=move |_|{context_popup.set(None);focus_popup_trigger(ContextPopup::Loops);}><X size=15/></button></div>
                    <div class="loop-selection-options" role="group" aria-label="Loop count choices">{move || {let save=save_loops.get_value();[(1u8,"1 LOOP"),(2,"2 LOOPS"),(3,"3 LOOPS"),(4,"4 LOOPS"),(5,"5 LOOPS"),(6,"6 LOOPS"),(0,"\u{221e} LOOPS")].into_iter().map(|(value,label)|{let save=save.clone();view!{<button class=move || if loops.get()==value{"loop-option selected"}else{"loop-option"} type="button" aria-pressed=move || (loops.get()==value).to_string() on:click=move |_|{if phase.get_untracked()=="paused" && value!=loops.get_untracked(){selection_changed.set(true);}loops.set(value);save();context_popup.set(None);focus_popup_trigger(ContextPopup::Loops);}>{label}</button>}}).collect_view()}}</div>
                  </div>
                </div>
              </div>
              <div class=move || if result_modal_open.get(){"result-backdrop"}else{"result-backdrop hidden"} on:click={let cancel=cancel_for_backdrop.clone();move |_|dismiss_result(result_modal_open,result_dismiss_after_ms,historical_result,stats_open,&cancel)}>
              <section id="result-dialog" class="stats-modal results-modal" role="dialog" aria-modal="true" aria-labelledby="result-title" on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
                  match event.key().as_str(){
                    "Escape"=>{event.prevent_default();event.stop_propagation();{let cancel=cancel_for_dialog.clone();dismiss_result(result_modal_open,result_dismiss_after_ms,historical_result,stats_open,&cancel);}},
                    "Tab"=>trap_dialog_tab(&event,"#result-dialog"),
                    _=>{},
                  }
                }>
                <header class="summary-header">
                  <div class="summary-title-group"><span class="summary-icon" aria-hidden="true">"R"</span><div><h2 id="result-title">"Session Complete"</h2><p>{move || displayed_result.get().map(|session|format!("{} · {:.0} BPM",session.exercise_title,session.bpm)).unwrap_or_default()}</p></div></div>
                  <button id="result-modal-close" aria-label="Close session results" on:click={let cancel=cancel_for_close.clone();move |_|dismiss_result(result_modal_open,result_dismiss_after_ms,historical_result,stats_open,&cancel)}><X size=21/></button>
                </header>
                <div class="summary-content">
                <p class=move || if warm_up_active.get() && historical_result.get().is_none(){"warm-up-result-note"}else{"warm-up-result-note hidden"}>"Warm-up feedback only. This session did not update scores, mastery or learning paths."</p>
                <div class="summary-cards">
                  <section class="summary-card score-summary-card summary-achievement">
                    <h3>"Session Score"</h3>
                    <div class="summary-score"><strong>{move || display_score(displayed_result.get().and_then(|session|session.summary.score))}</strong><span>"/ 100"</span></div>
                    <div class="summary-run">
                      <span class="summary-run-label">{move || if warm_up_active.get() && historical_result.get().is_none(){"Warm-up feedback"}else{"This run"}}</span>
                      <div class=move || displayed_result.get().map(|session| if session.mastery(){"summary-run-stars mastery"}else{"summary-run-stars"}).unwrap_or("summary-run-stars") role="img" aria-label=move || displayed_result.get().map(|session|{if session.mastery(){"This run: mastery, three white stars".into()}else{format!("This run: {} of 3 gold stars",session.stars())}}).unwrap_or_default()>{move || {let stars=displayed_result.get().map(|session|session.stars()).unwrap_or(0);(0..3).map(|index|view!{<span aria-hidden="true"><Star size=38 fill=if index<stars{"currentColor"}else{"none"}/></span>}).collect_view()}}</div>
                    </div>
                    <div class=move || if warm_up_active.get() && historical_result.get().is_none(){"summary-best hidden"}else{"summary-best"}>
                      <span class="summary-best-label">{move || displayed_result.get().map(|session|format!("Best at {:.0} BPM",session.bpm)).unwrap_or_else(||"Best achievement".into())}</span>
                      <div class=move || if displayed_best.get().is_some_and(|best|best.mastery){"summary-stars mastery"}else{"summary-stars"} role="img" aria-label=move || displayed_best.get().map(|best|{if best.mastery{"Best achievement: mastery, three white stars".into()}else if best.stars>0{format!("Best achievement: {} of 3 gold stars",best.stars)}else{"Best achievement: none yet".to_string()}}).unwrap_or_default()>{move || {let stars=displayed_best.get().map(|best|best.stars).unwrap_or(0);(0..3).map(|index|view!{<span aria-hidden="true"><Star size=38 fill=if index<stars{"currentColor"}else{"none"}/></span>}).collect_view()}}</div>
                      <span class="summary-best-score">{move || displayed_best.get().map(|best|match best.score{Some(score)=>format!("Personal best at this tempo · {:.0} / 100",score),None=>"No saved result at this tempo".into()}).unwrap_or_default()}</span>
                    </div>
                    <strong class="summary-classification">{move || if warm_up_active.get() && historical_result.get().is_none(){"Warm-up complete"}else{displayed_result.get().map(|session|achievement_copy(&session).0).unwrap_or("")}}</strong>
                    <p>{move || if warm_up_active.get() && historical_result.get().is_none(){"Keep practising the familiar patterns when you are ready."}else{displayed_result.get().map(|session|achievement_copy(&session).1).unwrap_or("")}}</p>
                    {move || history_write_error.get().map(|message|view!{<p class="history-write-error" role="alert">{message}</p>})}
                    <span class=move || if !warm_up_active.get()&&historical_result.get().is_none()&&displayed_result.get().is_some_and(|session|is_new_high_score(&session,&history.get())){"new-high-score"}else{"new-high-score hidden"}>"↗ New high score"</span>
                  </section>
                  <section class="summary-card breakdown-card">
                    <h3>"Hit Breakdown"</h3>
                    <div class="breakdown-list">{move || displayed_result.get().map(|session|{let (perfect,good,early,late)=session.timing_counts();[("Perfect","perfect",perfect),("Good","good",good),("Early","early",early),("Late","late",late),("Missed","missed",session.summary.missed)].into_iter().map(|(label,class,count)|{let value=percentage(count,session.summary.expected);view!{<article class=format!("breakdown-row {class}")><span><i></i>{label}</span><strong>{format!("{count} / {}",session.summary.expected)}</strong><em><i style=format!("width:{value:.3}%")></i></em><b>{format!("{value:.0}%")}</b></article>}}).collect_view()}).unwrap_or_default()}</div>
                    {move || displayed_result.get().and_then(|session|timing_diagnostic(&session.summary)).map(|diagnostic|view!{
                      <div class="timing-diagnostics" role="group" aria-label="Timing diagnostics">
                        <span><strong>"Average timing"</strong>{diagnostic.average_label()}</span>
                        {diagnostic.consistency_label().map(|label|view!{<span><strong>"Consistency"</strong>{label}</span>})}
                      </div>
                    })}
                    {move || (historical_result.get().is_none() && displayed_result.get().is_some()).then(||attempt_dynamics_feedback.get()).flatten().map(|line|view!{
                      <p class="dynamics-result" role="status">{line}</p>
                    })}
                  </section>
                </div>
                <section class="summary-card progress-card">
                  <h3>"Your Progress"</h3><p>"Session score over time"</p>
                  {move || displayed_result.get().map(|session|{let warm_up=warm_up_active.get() && historical_result.get().is_none();let entries=if warm_up{warm_up_progress_entries(&session,&warm_up_sessions.get())}else{progress_entries(&session,&history.get())};let scores=entries.iter().map(|(_,score)|*score).collect::<Vec<_>>();let points=progress_chart_points(&scores);let selected=entries.iter().position(|(id,_)|id==&session.id);let line=points.iter().map(|(x,y)|format!("{x:.1},{y:.1}")).collect::<Vec<_>>().join(" ");let latest=selected.and_then(|index|points.get(index).copied().zip(scores.get(index).copied()));let comparison_text=if warm_up{let sessions=warm_up_sessions.get();sessions.iter().find(|record|record.id==session.id).map(|record|warm_up_comparison(record,&sessions))}else{None};view!{
                    <svg class="progress-chart" viewBox="0 0 760 190" preserveAspectRatio="none" role="img" aria-label=format!("Scores for {} sessions through the selected session",scores.len())>
                      <title>{format!("{} scores for this exercise through the selected session",scores.len())}</title>
                      {[100_u8,75,50,25,0].into_iter().map(|value|{let y=146.0-132.0*value as f64/100.0;view!{<g class="progress-grid"><line x1="48" y1=y.to_string() x2="712" y2=y.to_string()/><text x="36" y=(y+4.0).to_string()>{value}</text></g>}}).collect_view()}
                      <polyline class="progress-line" points=line/>
                      {points.iter().enumerate().map(|(index,(x,y))|view!{<g><circle class=if Some(index)==selected{"progress-point latest"}else{"progress-point"} data-session-id=entries[index].0.clone() data-score=entries[index].1.to_string() cx=x.to_string() cy=y.to_string() r=if Some(index)==selected{"5"}else{"3"}/><line class="progress-session-tick" x1=x.to_string() y1="156" x2=x.to_string() y2="166" vector-effect="non-scaling-stroke"/></g>}).collect_view()}
                      {latest.map(|((x,y),score)|{let label_x=(x-22.0).clamp(4.0,712.0);let label_y=(y-31.0).max(1.0);view!{<g class="progress-latest-label"><rect x=label_x.to_string() y=label_y.to_string() width="44" height="22" rx="6"/><text x=(label_x+22.0).to_string() y=(label_y+15.0).to_string()>{format!("{score:.0}")}</text></g>}})}
                      <text class="progress-axis-label" x="380" y="188">"Session"</text>
                    </svg>
                    {comparison_text.map(|text| view!{<p class="warm-up-comparison" role="status">{text}</p>})}
                  }.into_any()}).unwrap_or_else(||().into_any())}
                </section>
                {pathway_ui::pathway_result(pathway_ui::PathwayResultInputs {
                  displayed_result,
                  historical_result,
                  learning_path_origin,
                  selected_learning_path,
                  history,
                  path_announcement,
                  path_advance_paused,
                  path_advance_remaining,
                  fire: fire_for_view,
                  pause: pause_for_view,
                  resume: resume_for_view,
                  cancel: cancel_for_view,
                  result_modal_open,
                  result_dismiss_after_ms,
                  learning_paths_open,
                  learning_paths_detail,
                  focused_stage,
                  learning_stage_index,
                })}
                </div>
                <footer class="summary-footer"><p>{move || displayed_result.get().map(|session|format!("{} extra · {} wrong drum{}",session.summary.extras,session.summary.wrong_instrument,if session.summary.wrong_instrument==1{""}else{"s"})).unwrap_or_default()}</p><div class="result-actions"><button on:click={let cancel=cancel_for_footer.clone();move |_|dismiss_result(result_modal_open,result_dismiss_after_ms,historical_result,stats_open,&cancel)}>{move || if historical_result.get().is_some(){"Back to history"}else{"Back to score"}}</button><button class=move || if historical_result.get().is_some(){"primary hidden"}else{"primary"} on:click={let start=start_new_run.clone();let presenter=presenter_view.clone();let cancel=cancel_for_footer.clone();move |_|{cancel();technique_drill.set(false);result_modal_open.set(false);result_dismiss_after_ms.set(f64::INFINITY);observed.set(vec![]);presenter.replace(vec![]);result.set(None);progress.set(-1.0);timeline_beat.set(-1.0);start(ExecutionStart::resolve(CountIn::from_stored(count_in.get_untracked()),false));}}>"Perform again"</button></div></footer>
                </section>
              </div>
            </section>
            <section class="practice-controls">
              <div class="transport">
                <button id="restart-button" class=move || {let toggle=auto_reset_toggle_available(&phase.get(), adaptive_session_active.get());let idle_toggle=if toggle{" idle-reset-toggle"}else{""};let armed=if auto_reset_on_miss.get(){" auto-reset-armed"}else{""};format!("restart-button{idle_toggle}{armed}")} type="button" aria-label=move || if auto_reset_toggle_available(&phase.get(), adaptive_session_active.get()) {format!("Reset toggles auto-reset. Auto-reset is {}",if auto_reset_on_miss.get(){"on"}else{"off"})} else if restart_shows_reset_action() {String::from("Restart practice. Double-tap to reset the exercise")} else {String::from("Restart practice")} aria-pressed=move || if auto_reset_toggle_available(&phase.get(), adaptive_session_active.get()) {Some(auto_reset_on_miss.get().to_string())} else {None::<String>} aria-describedby="restart-defaults-hint" title=move || if auto_reset_toggle_available(&phase.get(), adaptive_session_active.get()) {format!("Reset toggles auto-reset. Auto-reset is {}",if auto_reset_on_miss.get(){"on"}else{"off"})} else {String::from("Restart practice. Double-tap to reset the exercise, or press Shift+R to restore defaults")} on:click={let restart=restart_activation.clone();move |_|{restart();}}><span class="transport-icon" aria-hidden="true"><RotateCcw size=24/></span><small class="restart-defaults-visible" aria-hidden="true">"Double-tap to reset the exercise"</small><small class="restart-auto-reset-visible" aria-hidden="true">"Reset toggles auto-reset"</small><span id="restart-defaults-hint" class="sr-only">{move || if auto_reset_toggle_available(&phase.get(), adaptive_session_active.get()) {"Reset toggles auto-reset"} else {"Double-tap to reset the exercise, or press Shift+R to restore defaults."}}</span></button>
                <button class="primary start-button" aria-label=move || match phase.get().as_str(){"running"|"count_in"|"starting"=>String::from("Pause"),"paused" if selection_changed.get()=>String::from("Start selected bars"),"paused"=>String::from("Resume"),"coach_finished"=>adaptive_status.get().as_ref().map_or("Retry Coach check",AdaptiveStatus::retry_button_label).to_string(),_=>{if adaptive_mode.get(){String::from("Start practice Hit your drum to start")}else{let sequence=bar_sequence.get();if sequence.bars().len()==sequence.total_bars()&&loops.get()==1{String::from("Start performance Hit your drum to start Start practice")}else{String::from("Start practice Hit your drum to start Start performance")}}}} on:click={let start=start_new_run.clone();let pause=button_pause.clone();let resume=button_resume.clone();let presenter=presenter_view.clone();move |_|match phase.get_untracked().as_str(){"running"|"count_in"|"starting"=>pause(),"paused"=>resume(),_=>{coach_retry_with_eighth_click.set(adaptive_status.get_untracked().as_ref().is_some_and(AdaptiveStatus::retries_with_eighth_click));technique_drill.set(false);observed.set(vec![]);presenter.replace(vec![]);result.set(None);input_mode.set(if selected_midi.get_untracked().is_some(){InputSource::Midi}else{InputSource::Demo});start(ExecutionStart::resolve(CountIn::from_stored(count_in.get_untracked()),false));}}}><span class="transport-action-label"><span class="transport-icon" aria-hidden="true">{move || if matches!(phase.get().as_str(),"running"|"count_in"|"starting"){view!{<Pause size=21/>}.into_any()}else{view!{<Play size=21 fill="currentColor"/>}.into_any()}}</span><span>{move || match phase.get().as_str(){"running"|"count_in"|"starting"=>"Pause","paused" if selection_changed.get()=>"Start selected bars","paused"=>"Resume","coach_finished"=>adaptive_status.get().as_ref().map_or("Retry Coach check",AdaptiveStatus::retry_button_label),_=>{if adaptive_mode.get(){"Start practice "}else{let sequence=bar_sequence.get();if sequence.bars().len()==sequence.total_bars()&&loops.get()==1{"Start performance "}else{"Start practice "}}}}}</span></span><small class=move || if phase.get()=="idle"{"start-instruction"}else{"start-instruction hidden"}>"Hit your drum to start"</small></button>
                <button class="adaptive-button" type="button" aria-pressed=move || adaptive_mode.get().to_string() aria-label="Coach" title="Coach" on:click={let toggle=toggle_adaptive.clone();move |_|{toggle();}}><span class="transport-action-label"><span class="transport-icon" aria-hidden="true"><TrendingUp size=21/></span><span>"Coach"</span></span></button>
              {coach_ui::coach_status_view(coach_ui::CoachStatusInputs {
                 adaptive_session_active,
                 coach_preview_active,
                 adaptive_status,
                 coach_clue,
                 coach_followup,
                 on_start_fresh: Callback::new(start_fresh_from_followup),
                 coach_preview_codes,
                 coach_plan,
               })}
                {move || if coach_followup.get().is_some() || coach_followup_dismissed.get() { None } else { coach_lesson_recap.get() }.map(|text| view!{<p class="coach-lesson-recap" role="status">{text}</p>})}
                {move || coach_lesson_save.get().map(|status| view!{<p class="coach-lesson-save" role="status">{status.message.clone()}</p>})}
                <Show when=move || phase.get()=="coach_finished">
                  <button class="coach-finish" type="button" on:click=move |_|finish_coach.with_value(|finish|finish())>"Finish"</button>
                </Show>
                {move || adaptive_status.get()
                  .filter(|_| phase.get()=="coach_finished")
                  .and_then(|status| status.guidance.and_then(|guidance| guidance.speed_offer))
                  .map(|offer| view! {
                    <button class="coach-finish" type="button" on:click=move |_| start_coach_speed_block.with_value(|start|start(offer))>
                      {match offer.kind {
                        CoachSpeedOfferKind::BuildSpeed => format!("Build speed to {} BPM", coach_status::splash_bpm(offer.bpm)),
                        CoachSpeedOfferKind::SlowDown => format!("Try slower at {} BPM", coach_status::splash_bpm(offer.bpm)),
                        CoachSpeedOfferKind::Revisit => format!("Back to {} BPM", coach_status::splash_bpm(offer.bpm)),
                      }}
                    </button>
                  })}
              </div>
            </section>
          </section>

            {library_ui::library_dialog(
              library.clone(),
              library_ui::LibraryDialogInputs {
                library_open,
                pending_import_delete,
                saved_imports,
                choose_cb,
                stop_for_import,
                imported_name,
                imported_bytes,
                exercise,
                import_error,
                selected_import,
              },
            )}

        {move || if stats_open.get(){
          view!{
            <div class="stats-backdrop" on:click=move |_|{stats_open.set(false);restore_stats_focus();}>
              <section id="stats-dialog" class="stats-modal" role="dialog" aria-modal="true" aria-labelledby="stats-title" on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
                match event.key().as_str(){
                  "Escape"=>{event.prevent_default();stats_open.set(false);restore_stats_focus();},
                  "Tab"=>trap_dialog_tab(&event,"#stats-dialog"),
                  _=>{},
                }
              }>
                <div class="stats-modal-header">
                  <div><span class="eyebrow">"YOUR PERFORMANCES"</span><h2 id="stats-title">"Performance history"</h2></div>
                  <button id="stats-close" autofocus=true aria-label="Close statistics" on:click=move |_|{stats_open.set(false);restore_stats_focus();}><X size=20/></button>
                </div>
                <div class="stats-overview">
                  <article><span>"SESSIONS"</span><strong>{move || history.get().len()}</strong></article>
                  <article><span>"PERSONAL BEST"</span><strong>{move || display_score(history.get().iter().filter_map(|session|session.summary.score).max_by(|left,right|left.total_cmp(right)))}</strong></article>
                  <article><span>"AVERAGE SCORE"</span><strong>{move || {let scores=history.get().iter().filter_map(|session|session.summary.score).collect::<Vec<_>>();if scores.is_empty(){"—".into()}else{format!("{:.1}%",scores.iter().sum::<f64>()/scores.len() as f64)}}}</strong></article>
                  <article><span>"PERFECT HITS"</span><strong>{move || history.get().iter().map(|session|session.timing_counts().0).sum::<usize>()}</strong></article>
                  <article><span>"GOOD HITS"</span><strong>{move || history.get().iter().map(|session|session.timing_counts().1).sum::<usize>()}</strong></article>
                  <article><span>"EARLY HITS"</span><strong>{move || history.get().iter().map(|session|session.timing_counts().2).sum::<usize>()}</strong></article>
                  <article><span>"LATE HITS"</span><strong>{move || history.get().iter().map(|session|session.timing_counts().3).sum::<usize>()}</strong></article>
                  <article><span>"MISSED NOTES"</span><strong>{move || history.get().iter().map(|session|session.summary.missed).sum::<usize>()}</strong></article>
                  <article class="practice-time-card"><span>"PRACTICE TIME"</span><strong>{move || practice_time_ms.get().map(format_practice_time).unwrap_or_else(||"—".into())}</strong></article>
                </div>
                <p class="practice-time-help">"Practice time is recorded on this device during playback; older sessions have no recorded duration."</p>
                <p class=move || if incomplete_history.get()!=0{"practice-time-help"}else{"practice-time-help hidden"} role="status">{move || format!("{} incomplete historical record(s) could not be displayed.",incomplete_history.get())}</p>
                {move || history_read_error.get().map(|message|view!{<p class="history-read-error" role="alert">{message}</p>})}
                <h3>"Recent sessions"</h3>
                <ol class="stats-recent">
                  {move || if history.get().is_empty(){
                    view!{<li class="stats-empty">"Complete a performance to see your statistics here."</li>}.into_any()
                  }else{
                    history.get().iter().rev().take(8).map(|session|{let selected=session.clone();view!{
                      <li>
                        <button class="stats-session" on:click=move |_|{historical_result.set(Some(selected.clone()));stats_open.set(false);// A historical result is not the tail of a live hit, so no dismiss grace applies (issue 559).
                          result_dismiss_after_ms.set(0.0);result_modal_open.set(true);focus_result_close();}>
                        <span><strong>{session.exercise_title.clone()}</strong><small>{let (perfect,good,early,late)=session.timing_counts();format!("{:.0} BPM · {} · {} · {} perfect, {} good, {} early, {} late, {} missed",session.bpm,match session.input_mode{InputSource::Demo=>"Demo",InputSource::Midi=>"MIDI"},session.ended_at.get(..10).unwrap_or_default(),perfect,good,early,late,session.summary.missed)}</small></span>
                        <b>{format!("{}/100",display_score(session.summary.score))}</b>
                        </button>
                      </li>
                    }}).collect_view().into_any()
                  }}
                </ol>
              </section>
            </div>
          }.into_any()
        }else{().into_any()}}

        {pathway_ui::pathway_dialog(pathway_ui::PathwayDialogInputs{
          learning_paths_open,
          learning_paths_detail,
          selected_learning_path,
          selected_learning_path_saved,
          history,
          exercise,
          active_pathway,
          learning_path_origin,
          pending_path_load,
          focused_stage,
          learning_stage_index,
        })}

        <aside id="settings-dialog" class=move || if settings_open.get(){"settings-drawer open"}else{"settings-drawer"} role="dialog" aria-modal="true" aria-labelledby="settings-title" aria-hidden=move || (!settings_open.get()).to_string() inert=move || !settings_open.get() on:keydown=move |event:web_sys::KeyboardEvent|{
          match event.key().as_str(){
            "Escape"=>{event.prevent_default();settings_open.set(false);restore_settings_focus();},
            "Tab"=>trap_dialog_tab(&event,"#settings-dialog"),
            _=>{},
          }
        }>
          <div class="drawer-head"><div><span class="eyebrow">"RUDIMENT SETUP"</span><h2 id="settings-title">"Sound & drums"</h2></div><button id="settings-close" aria-label="Close settings" on:click=move |_|{settings_open.set(false);restore_settings_focus();}><X size=22/></button></div>
          <div class="drawer-scroll">
            <section id="players-settings"><h3>"Players"</h3>
              {move || {
                let registry=profile_registry.get();
                if !registry.multi_user {
                  view!{
                    <p class="help">"Rudiment is set up for one player. Enable multi-user mode so everyone on this device gets their own progress, settings and history. MIDI setup stays shared."</p>
                    <button id="enable-multi-user" on:click=move |_|{profile_name.set(String::new());profile_prompt.set(Some(ProfilePrompt::Enable));}>"Enable multi-user"</button>
                  }.into_any()
                } else {
                  let active_name=registry.active_id.as_deref().and_then(|id|registry.profiles.iter().find(|profile|profile.id==id)).map(|profile|profile.name.clone());
                  view!{
                    <p class="help">{match active_name{Some(name)=>format!("Playing as {name}. "),None=>String::new()}}"Each player has separate progress, settings and history. MIDI configuration is shared by everyone. Add, rename or delete players from the player chooser."</p>
                    <div class="button-row">
                      <button id="switch-user" on:click=move |_|{profile_error.set(None);profile_prompt.set(None);settings_open.set(false);profile_picker_open.set(true);}>"Switch user"</button>
                    </div>
                  }.into_any()
                }
              }}
              {move || profile_error.get().map(|error| view!{<p class="error-row" role="alert">{error}</p>})}
            </section>
            <section><h3>"Practice display"</h3>
              <label class="toggle-row"><span>"Dark notation"<small>"Use the dark score theme for written notation."</small></span><input type="checkbox" aria-label="Dark notation" prop:checked=move || notation_dark.get() on:change=move |event|{let dark=event_target_checked(&event);notation_dark.set(dark);save_notation_theme(dark);}/></label>
            </section>
            <section><h3>"Session statistics"</h3><label class="toggle-row"><span>"Automatically show session statistics"<small>"Results are always saved after a performance."</small></span><input type="checkbox" prop:checked=move || auto_show_statistics.get() on:change=move |event|{auto_show_statistics.set(event_target_checked(&event));save_auto_statistics();}/></label></section>
            <section><h3>"Reference drums"</h3><label class="toggle-row"><span>"Play app drums"<small>"Mute this if your drum module is audible."</small></span><input type="checkbox" prop:checked=move || !snare_muted.get() on:change=move |event|{snare_muted.set(!event_target_checked(&event));set_volumes(if snare_muted.get_untracked(){0.0}else{snare_volume.get_untracked()},click_volume.get_untracked());save_snare_mute();}/></label><label>"Play drums"<select aria-label="Reference drum timing" prop:value=move || snare_reference_mode.get() on:change=move |event|{let value=event_target_value(&event);snare_reference_mode.set(if value=="notes"{"notes".into()}else{"hits".into()});save_snare_reference_mode();}><option value="hits">"With your hits"</option><option value="notes">"On written notes"</option></select><small class="help">{move || if snare_reference_mode.get()=="notes"{"Plays each written drum note as a reference; your strikes are still scored silently."}else{"Plays immediately when Rudiment receives your keyboard or MIDI strike."}}</small></label><label>"Drum volume"<input type="range" min="0" max="1" step="0.01" prop:value=move || snare_volume.get() on:input=move |event|{let value=event_target_value(&event).parse().unwrap_or(0.72);snare_volume.set(value);set_volumes(if snare_muted.get_untracked(){0.0}else{value},click_volume.get_untracked());save_snare_volume();}/></label><div class="button-row"><button aria-label="Open MIDI connection setup" on:click=move |_|{onboarding_from_settings.set(true);settings_open.set(false);onboarding_open.set(true);focus_onboarding_heading();}>"MIDI connection setup…"</button></div></section>
            <section><h3>"Coach"</h3>
              <p class="help">"Coach checks the selected bars at your chosen tempo with your current click settings. Coach listens from the first pass and two passes finish the check. If the same note needs work, Coach marks it, plays up to two focused passes, then checks the original selection once. A clean check can offer Build speed as a separate finite check. Switching Coach during a pass stops the current check."</p>
              <label>{move || format!("Minimum BPM · {}", adaptive_settings.get().min_bpm)}<input type="range" min="20" max="100" step="1" prop:value=move || adaptive_settings.get().min_bpm on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(30.0); adaptive_settings.update(|s| s.min_bpm=v); save_adaptive_settings();}/></label>
              <label>{move || format!("Maximum BPM · {}", adaptive_settings.get().max_bpm)}<input type="range" min="100" max="250" step="1" prop:value=move || adaptive_settings.get().max_bpm on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(250.0); adaptive_settings.update(|s| s.max_bpm=v); save_adaptive_settings();}/></label>
              <label>{move || format!("Tempo increase after a clean check · {} BPM", adaptive_settings.get().tempo_increase_bpm)}<input type="range" min="1" max="20" step="1" prop:value=move || adaptive_settings.get().tempo_increase_bpm on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(10.0); adaptive_settings.update(|s| s.tempo_increase_bpm=v); save_adaptive_settings();}/></label>
              <label>{move || format!("Failures before slowing · {}", adaptive_settings.get().failures_before_slowdown)}<input type="range" min="1" max="5" step="1" prop:value=move || adaptive_settings.get().failures_before_slowdown on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(3); adaptive_settings.update(|s| s.failures_before_slowdown=v); save_adaptive_settings();}/></label>
              <label>{move || format!("Slowdown · {} BPM", adaptive_settings.get().slowdown_bpm)}<input type="range" min="1" max="20" step="1" prop:value=move || adaptive_settings.get().slowdown_bpm on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(5.0); adaptive_settings.update(|s| s.slowdown_bpm=v); save_adaptive_settings();}/></label>
              <button on:click=move |_|{adaptive_settings.set(AdaptiveSettings::default()); save_adaptive_settings();}>"Restore defaults"</button>
            </section>
            <section><h3>"Practice repeats"</h3>
              <label class="toggle-row"><span>"Repeat until successful"<small>"A failed bar is tried again; every failed attempt still reduces the final performance score."</small></span><input aria-label="Repeat bar until Good" type="checkbox" disabled=move || adaptive_mode.get() || adaptive_session_active.get() || trial_prompt.get().is_some() prop:checked=move || repeat_bar_until_good.get() on:change={let save=save_repeat_bar.clone();move |event|{repeat_bar_until_good.set(event_target_checked(&event));save();}}/></label>
              <label>"Required accuracy"<select aria-label="Repeat tolerance" prop:value=move || match repeat_tolerance.get(){RepeatTolerance::Relaxed=>"relaxed",RepeatTolerance::Standard=>"standard",RepeatTolerance::Strict=>"strict"} on:change=move |event|{repeat_tolerance.set(match event_target_value(&event).as_str(){"relaxed"=>RepeatTolerance::Relaxed,"strict"=>RepeatTolerance::Strict,_=>RepeatTolerance::Standard});save_repeat_tolerance();}><option value="relaxed">"Relaxed · no misses"</option><option value="standard">"Standard · Good or Perfect"</option><option value="strict">"Strict · Perfect only"</option></select><small class="help">"Extra hits and wrong drums always fail the current attempt. This setting does not change the timing windows."</small></label>
            </section>
            <section><h3>"Timing feedback"</h3><p class="help">{format!("Perfect hits are green (±{DEFAULT_PERFECT_MS:.0} ms by default), Good hits light green, Early hits orange and Late hits purple. Unplayed notes remain neutral. Matching closes outside ±{DEFAULT_MATCH_MS:.0} ms.")}</p><label>{move || format!("Perfect window · ±{:.0} ms",excellent_ms.get())}<input type="range" min="5" max="40" step="1" prop:value=move || excellent_ms.get() on:input=move |event|{let value=event_target_value(&event).parse::<f64>().unwrap_or(DEFAULT_PERFECT_MS).min(on_time_ms.get_untracked());excellent_ms.set(value);save_excellent();}/></label><label>{move || format!("Good window · ±{:.0} ms",on_time_ms.get())}<input type="range" min="20" max="60" step="1" prop:value=move || on_time_ms.get() on:input=move |event|{let value=event_target_value(&event).parse::<f64>().unwrap_or(DEFAULT_GOOD_MS);on_time_ms.set(value);if excellent_ms.get_untracked()>value{excellent_ms.set(value);}save_on_time();}/></label></section>
            <section><h3>"Local data"</h3><p class="help">{move || format!("{} completed performance(s) stored only in this browser.",history.get().len())}</p>{move || history_read_error.get().map(|message|view!{<p class="help" role="alert">{message}</p>})}{move || history_write_error.get().map(|message|view!{<p class="help" role="alert">{message}</p>})}<div class="button-row"><button on:click=move |_|{let promise=export_history();spawn_local(async move{let _=JsFuture::from(promise).await;});}>"Export JSON"</button><button id="import-history" on:click=move |_|{
              history_import_status.set(None);
              let promise=import_history();
              spawn_local(async move{
                match JsFuture::from(promise).await{
                  Ok(value) if !value.is_null() && !value.is_undefined() => {
                    match serde_wasm_bindgen::from_value::<HistoryImportSummary>(value){
                      Ok(summary) => {
                        reload_history(history,incomplete_history,warm_up_history_ready,history_read_error).await;
                        history_import_status.set(Some(format!("Imported {} new and {} updated performance(s) from {} ({} unchanged).",summary.added,summary.updated,summary.file_name,summary.unchanged)));
                      }
                      Err(error) => history_import_status.set(Some(format!("History was imported, but the result could not be read: {error}"))),
                    }
                  }
                  Ok(_) => {}
                  Err(error) => history_import_status.set(Some(format!("History could not be imported: {}",js_error_message(&error)))),
                }
              });
            }>"Import JSON"</button><button class="danger" on:click=move |_|{pending_clear_history.set(true);}>"Clear history"</button><button class="danger" disabled=move || coach_history_forgetting.get() on:click=forget_coach_outcomes>"Forget Coach history"</button></div>{move || history_import_status.get().map(|status| view!{<p class="help" role="status">{status}</p>})}<button class="wide-button" on:click=move |_|{pending_reset_settings.set(true);}>"Reset settings & mappings"</button></section>
            <details id="diagnostics-settings" class="settings-diagnostics" prop:open=move || diagnostics_open.get() on:toggle=move |event|{let open=event.target().and_then(|target|target.dyn_into::<web_sys::HtmlDetailsElement>().ok()).map(|details|details.open()).unwrap_or(false);diagnostics_open.set(open);}><summary>"Diagnostics"</summary>
              <p class="help">{format!("Session-only diagnostic switches for investigating playhead smoothness. They are never saved with your settings, and reloading the page restores normal operation. The ?playhead-debug=1, visual-hits, metronome-animation and highway-disable URL parameters still work and these toggles reflect them. Bridge build: {}.", bridge_build())}</p>
              <label class="toggle-row"><span>"Reference playhead overlay + trace"<small>"Blue wall-clock comparison line. It adds a moving overlay of its own, so enable Performance counters alone when you want undisturbed measurements. Export the full trace from a tethered console with rudiment.exportPlayheadDebugCsv()."</small></span><input type="checkbox" aria-label="Reference playhead overlay" prop:checked=move || diagnostic_reference_overlay.get() on:change=move |event|{let value=event_target_checked(&event);diagnostic_reference_overlay.set(value);set_diagnostic("referenceOverlay",value);}/></label>
              <label class="toggle-row"><span>"Visual hit feedback"<small>"Notehead colours, accuracy halos and unmatched-strike markers. Scoring itself is unaffected."</small></span><input type="checkbox" aria-label="Visual hit feedback" prop:checked=move || diagnostic_visual_feedback.get() on:change=move |event|{let value=event_target_checked(&event);diagnostic_visual_feedback.set(value);set_diagnostic("visualFeedback",value);}/></label>
              <label class="toggle-row"><span>"Metronome beat lights"<small>"Beat labels and the current-dot highlight. The dot pulses below independently enable their own elements, even with this switch off."</small></span><input type="checkbox" aria-label="Metronome beat lights" prop:checked=move || diagnostic_metronome_visual.get() on:change=move |event|{let value=event_target_checked(&event);diagnostic_metronome_visual.set(value);set_diagnostic("metronomeVisual",value);}/></label>
              <label class="toggle-row"><span>"Beat dot pulses"<small>"Independently enables the dot highlight pulses - use alone to test the pulses in the beat-judder bisection."</small></span><input type="checkbox" aria-label="Metronome beat pulses" prop:checked=move || diagnostic_metronome_pulses.get() on:change=move |event|{let value=event_target_checked(&event);diagnostic_metronome_pulses.set(value);set_diagnostic("metronomePulses",value);}/></label>
              <label class="toggle-row"><span>"Auto-scroll camera"<small>"The score page follow-scroll. The playhead keeps moving without it."</small></span><input type="checkbox" aria-label="Auto-scroll camera" prop:checked=move || diagnostic_auto_scroll.get() on:change=move |event|{let value=event_target_checked(&event);diagnostic_auto_scroll.set(value);set_diagnostic("autoScroll",value);}/></label>
              <label class="toggle-row"><span>"Disable highway view"<small>"Removes the scrolling highway entirely - no renderer, updates or resize work - to measure its share of rendering overhead. Notation, playhead, timing and scoring continue. Turning it off restores your saved display mode."</small></span><input type="checkbox" aria-label="Disable highway view" prop:checked=move || diagnostic_highway_disabled.get() on:change=move |event|{let value=event_target_checked(&event);diagnostic_highway_disabled.set(value);set_diagnostic("highwayDisabled",value);}/></label>
              <label class="toggle-row"><span>"Scoring & UI updates"<small>"Disables the ~30 Hz scoring/state work that shares the animation frame. Transport and playhead keep running; the run shows count-in state and its result is NOT saved. This reproduces the once-observed abnormal smooth state on purpose."</small></span><input type="checkbox" aria-label="Scoring and UI updates" prop:checked=move || diagnostic_state_tick.get() on:change=move |event|{let value=event_target_checked(&event);diagnostic_state_tick.set(value);set_diagnostic("stateTick",value);if !value && matches!(phase.get_untracked().as_str(), "count_in"|"starting"|"running"|"paused"){diagnostic_run_invalid.set(true);}}/></label>
              <label class="toggle-row"><span>"Performance counters"<small>"Records callback and feedback timings in memory; read with rudiment.performanceDiagnostics(). Adds a small recording cost while on."</small></span><input type="checkbox" aria-label="Performance counters" prop:checked=move || diagnostic_perf_counters.get() on:change=move |event|{let value=event_target_checked(&event);diagnostic_perf_counters.set(value);set_diagnostic("perfCounters",value);}/></label>
              <div class="button-row"><button on:click=move |_|{set_diagnostic("stateTick",false);diagnostic_state_tick.set(false);set_diagnostic("visualFeedback",false);diagnostic_visual_feedback.set(false);set_diagnostic("metronomeVisual",false);diagnostic_metronome_visual.set(false);set_diagnostic("metronomePulses",false);diagnostic_metronome_pulses.set(false);set_diagnostic("autoScroll",true);diagnostic_auto_scroll.set(true);set_diagnostic("referenceOverlay",true);diagnostic_reference_overlay.set(true);set_diagnostic("highwayDisabled",true);diagnostic_highway_disabled.set(true);if matches!(phase.get_untracked().as_str(), "count_in"|"starting"|"running"|"paused"){diagnostic_run_invalid.set(true);}}>"Minimal playhead-only"</button><button on:click=move |_|{set_diagnostic("referenceOverlay",diagnostics_state.reference_overlay);diagnostic_reference_overlay.set(diagnostics_state.reference_overlay);set_diagnostic("visualFeedback",diagnostics_state.visual_feedback);diagnostic_visual_feedback.set(diagnostics_state.visual_feedback);set_diagnostic("metronomeVisual",diagnostics_state.metronome_visual);diagnostic_metronome_visual.set(diagnostics_state.metronome_visual);set_diagnostic("metronomePulses",diagnostics_state.metronome_pulses);diagnostic_metronome_pulses.set(diagnostics_state.metronome_pulses);set_diagnostic("stateTick",diagnostics_state.state_tick);diagnostic_state_tick.set(diagnostics_state.state_tick);set_diagnostic("autoScroll",diagnostics_state.auto_scroll);diagnostic_auto_scroll.set(diagnostics_state.auto_scroll);set_diagnostic("highwayDisabled",diagnostics_state.highway_disabled);diagnostic_highway_disabled.set(diagnostics_state.highway_disabled);set_diagnostic("perfCounters",diagnostics_state.perf_counters);diagnostic_perf_counters.set(diagnostics_state.perf_counters);}>"Reset diagnostics"</button></div>
              <p class="help">{move || format!("Open the independent reference animation at your current tempo ({:.0} BPM) beside Rudiment for a like-for-like smoothness comparison.", bpm.get())}</p>
              <a class="wide-button" href={move || format!("./public/animation-demo.html?bpm={:.0}&method=transform&fit=1&thickness=3", bpm.get())} target="_blank" rel="noopener">"Open reference animation demo"</a>
            </details>
          </div>

                 {move || pending_clear_history.get().then(|| view!{
                   <div class="delete-confirm-backdrop" on:click=move |_|{pending_clear_history.set(false);}>
                     <section id="clear-history-dialog" class="delete-confirm-dialog" role="alertdialog" aria-modal="true" aria-labelledby="clear-history-title" aria-describedby="clear-history-description" on:click=|event|event.stop_propagation()>
                       <span class="eyebrow">"CLEAR HISTORY"</span>
                       <h2 id="clear-history-title">"Clear all performance history?"</h2>
                       <p id="clear-history-description">"All completed performance records and practice time on this browser will be permanently removed."</p>
                       <div class="delete-confirm-actions">
                         <button id="clear-history-cancel" on:click=move |_|{pending_clear_history.set(false);}>"Cancel"</button>
                          <button class="delete-confirm-danger" on:click=move |_|{
                            pending_clear_history.set(false);
                            coach_clue.set(None);
                            let request = coach_clue_request_for_clear.get_value();
                            request.set(request.get().wrapping_add(1));
                            let promise=clear_history();
                           spawn_local(async move{match JsFuture::from(promise).await{Ok(_)=>{history.set(vec![]);incomplete_history.set(0);practice_time_ms.set(Some(0.0));},Err(error)=>import_error.set(Some(format!("History could not be cleared: {error:?}")))}});
                         }>"Clear history"</button>
                       </div>
                     </section>
                   </div>
                 })}
                  {move || {
                    let input_setup_evidence_for_reset_dialog =
                        input_setup_evidence_for_reset_settings;
                    let drain_for_reset_dialog = drain_for_reset_settings;
                    pending_reset_settings.get().then(|| view!{
                   <div class="delete-confirm-backdrop" on:click=move |_|{pending_reset_settings.set(false);}>
                     <section id="reset-settings-dialog" class="delete-confirm-dialog" role="alertdialog" aria-modal="true" aria-labelledby="reset-settings-title" aria-describedby="reset-settings-description" on:click=|event|event.stop_propagation()>
                       <span class="eyebrow">"RESET SETTINGS"</span>
                       <h2 id="reset-settings-title">"Reset settings & mappings?"</h2>
                       <p id="reset-settings-description">"Practice settings, mappings and local setup will be restored to defaults. Performance history, favourites and imported MIDI files are kept."</p>
                       <div class="delete-confirm-actions">
                         <button id="reset-settings-cancel" on:click=move |_|{pending_reset_settings.set(false);}>"Cancel"</button>
                          <button class="delete-confirm-danger" on:click=move |_|{
                            // The reset is an explicit choice even for fields
                            // whose default happens to equal the startup value.
                            for field in [
                                "mode", "bpm", "count_in_bars", "subdivision", "timbre",
                                "metronome", "auto_show_statistics", "auto_reset_on_miss",
                                "click_volume", "click_mix", "beat_pattern", "gap",
                                "snare_volume", "snare_muted", "snare_reference_mode",
                                "loops", "repeat_bar_until_good", "repeat_tolerance",
                                "selected_bars", "latency_ms", "on_time_ms", "excellent_ms",
                                "snare_note", "snare_channel", "midi_bindings", "adaptive",
                                "precision", "diagnosis_enabled", "diagnosis_dismissed",
                            ] {
                                touch_for_reset_settings.get_value()(field);
                            }
                            pending_reset_settings.set(false);
                            auto_reset_on_miss.set(false);
                            let promise=reset_local_setup();
                            if coach_run::input_setup_change_invalidates_attempt(&phase.get_untracked()){
                                drain_for_reset_dialog.with_value(|drain| invalidate_input_setup(input_setup_evidence_for_reset_dialog, drain));
                            }
                             app_mode.set(AppMode::Practice);
                             bpm.set(60.0);count_in.set(1);subdivision.set(1);timbre.set("woodblock".into());metronome.set(true);auto_show_statistics.set(true);click_volume.set(0.72);click_mix.set(ClickMix::default());apply_click_mix(ClickMix::default());beat_pattern.set(BeatPattern::default());set_beat_pattern("");gap_cycle.set(GapCycle::default());snare_volume.set(0.72);snare_muted.set(false);snare_reference_mode.set("hits".into());loops.set(1);repeat_bar_until_good.set(false);repeat_tolerance.set(RepeatTolerance::Standard);selected_bars.set(vec![]);latency_ms.set(0.0);on_time_ms.set(DEFAULT_GOOD_MS);excellent_ms.set(DEFAULT_PERFECT_MS);snare_note.set(38);snare_channel.set(10);midi_bindings.set(default_midi_bindings());midi_learn.set(None);selected_midi.set(None);midi_status.set("Not connected".into());adaptive_mode.set(false);adaptive_settings.set(AdaptiveSettings::default());PRECISION_RESET.with(|cell|{if let Some(tracker)=cell.borrow().as_ref(){tracker.borrow_mut().reset();}});precision_tolerance.set(DEFAULT_GOOD_MS);diagnosis_prompt.set(None);diagnosis_dismissed_key.set(None);if let Ok(mut policy)=diagnosis_policy_view.get_value().try_borrow_mut(){policy.enable();policy.reset();}diagnosis_state_view.get_value().borrow_mut().reset();trial_prompt.set(None);trial_precision_hold.set(None);trial_session_view.get_value().borrow_mut().take();selected_import.set(None);library_search.set(String::new());library_source.set("All".into());library_difficulty.set(None);library_type.set("All".into());library_technique.set("All".into());library_instruments.set("All".into());library_favourites_only.set(false);
                           spawn_local(async move{if let Err(error)=JsFuture::from(promise).await{settings_error.set(Some(format!("Local setup could not be reset: {}",error.as_string().unwrap_or_else(||format!("{error:?}")))));}});
                         }>"Reset"</button>
                       </div>
                     </section>
                   </div>
                    })
                  }}
                </aside><button class=move || if settings_open.get(){"drawer-backdrop"}else{"drawer-backdrop hidden"} aria-label="Close settings" tabindex="-1" on:click=move |_|{settings_open.set(false);restore_settings_focus();}></button>
      </main>
      // Issue 454: the shared profile dialog lives outside the workspace and
      // Settings so it stays usable while the player chooser is the open page.
      {move || profile_prompt.get().map(|prompt| {
        let (title, description, confirm, danger, needs_name) = match &prompt {
          ProfilePrompt::Enable => ("Enable multi-user".to_string(), "Name the player who is already using Rudiment. Their existing progress and settings move into this profile. You can add more players afterwards.".to_string(), "Enable".to_string(), false, true),
          ProfilePrompt::Add => ("Add player".to_string(), "The new player starts with their own empty progress and settings. MIDI setup stays shared.".to_string(), "Add player".to_string(), false, true),
          ProfilePrompt::Rename(profile) => (format!("Rename {}", profile.name), "Renaming keeps all of this player's progress and settings.".to_string(), "Save name".to_string(), false, true),
          ProfilePrompt::Delete(profile) => (format!("Delete {}?", profile.name), "This permanently removes this player's personal progress, statistics, scores, favourites and settings from this device. Other players and the shared MIDI setup are not affected. This cannot be undone.".to_string(), "Delete player".to_string(), true, false),
        };
        let prompt_for_confirm=prompt.clone();
        // Editing a player also offers deletion; it opens the same confirmation
        // prompt the chooser used to provide directly.
        let delete_target=match &prompt{ProfilePrompt::Rename(profile)=>Some(profile.clone()),_=>None};
        view!{
          <div class="delete-confirm-backdrop profile-dialog-backdrop" on:click=move |_|{profile_prompt.set(None);}>
            <section id="profile-dialog" class="delete-confirm-dialog" role="dialog" aria-modal="true" aria-labelledby="profile-dialog-title" on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{match event.key().as_str(){"Escape"=>{event.prevent_default();profile_prompt.set(None);},"Tab"=>trap_dialog_tab(&event,"#profile-dialog"),_=>{}}}>
              <span class="eyebrow">"PLAYERS"</span>
              <h2 id="profile-dialog-title">{title}</h2>
              <p>{description}</p>
              <form on:submit=move |event:web_sys::SubmitEvent|{
                event.prevent_default();let prompt=prompt_for_confirm.clone();let name=profile_name.get_untracked().trim().to_string();
                if needs_name && name.is_empty() { profile_error.set(Some("Enter a player name.".into())); return; }
                profile_busy.set(true);let promise=match &prompt {
                  ProfilePrompt::Enable=>enable_multi_user(&name),
                  ProfilePrompt::Add=>add_profile(&name),
                  ProfilePrompt::Rename(profile)=>rename_profile(&profile.id,&name),
                  ProfilePrompt::Delete(profile)=>delete_profile(&profile.id),
                };
                spawn_local(async move {
                  match JsFuture::from(promise).await {
                    Ok(value)=>{
                      profile_busy.set(false);profile_prompt.set(None);
                      match prompt {
                        ProfilePrompt::Enable=>{if let Some(window)=web_sys::window(){let _=window.location().reload();}},
                        ProfilePrompt::Delete(profile)=>{
                          if profile_registry.get_untracked().active_id.as_deref()==Some(profile.id.as_str()){
                            if let Some(window)=web_sys::window(){let _=window.location().reload();}
                          }else if let Ok(registry)=serde_wasm_bindgen::from_value::<ProfileRegistry>(value){
                            profile_registry.set(registry);
                          }
                        }
                        // Adding or renaming refreshes the open chooser in
                        // place; it must not close just because an active
                        // profile still exists.
                        _=>{if let Ok(registry)=serde_wasm_bindgen::from_value::<ProfileRegistry>(value){profile_registry.set(registry);}}
                      }
                    }
                    Err(error)=>{profile_busy.set(false);profile_error.set(Some(format!("Player update failed: {}",error.as_string().unwrap_or_else(||format!("{error:?}")))));}
                  }
                });
              }>
              {if needs_name { view!{<label class="profile-name-field">"Name"<input id="profile-name-input" type="text" maxlength="40" prop:value=move || profile_name.get() on:input=move |event|profile_name.set(event_target_value(&event))/></label>}.into_any() } else { ().into_any() }}
              <div class="delete-confirm-actions">
                {delete_target.map(|profile| {
                  let delete_name=profile.name.clone();
                  view!{
                    <button type="button" class="profile-edit-delete" disabled=move || {profile_registry.get().profiles.len()<=1} title=move || {if profile_registry.get().profiles.len()>1{format!("Delete {delete_name}")}else{"The last player cannot be deleted.".to_string()}} on:click=move |_|{profile_error.set(None);profile_prompt.set(Some(ProfilePrompt::Delete(profile.clone())));}>"Delete"</button>
                  }
                })}
                <button type="button" on:click=move |_|{profile_prompt.set(None);}>"Cancel"</button>
                <button type="submit" class=if danger{"delete-confirm-danger"}else{""} disabled=move || profile_busy.get()>{confirm}</button>
              </div>
              </form>
            </section>
          </div>
        }
      })}
    }
}

fn main() {
    console_error_panic_hook::set_once();
    mount_to_body(App);
}

#[cfg(test)]
mod default_tempo_tests {
    use super::*;

    // #238: the metronome default comes from the exercise's own tempo and is
    // clamped/rounded exactly like the load path that seeds `bpm`.
    #[test]
    fn default_tempo_reflects_the_exercise_tempo() {
        assert_eq!(default_tempo_of(&paradiddle()), 60.0);
    }

    #[test]
    fn default_tempo_is_rounded_to_a_whole_bpm() {
        let mut exercise = paradiddle();
        exercise.tempo_bpm = 72.4;
        assert_eq!(default_tempo_of(&exercise), 72.0);
    }

    #[test]
    fn default_tempo_stays_inside_the_selectable_range() {
        let mut exercise = paradiddle();
        exercise.tempo_bpm = 400.0;
        assert_eq!(default_tempo_of(&exercise), TEMPO_MAX);
        exercise.tempo_bpm = 5.0;
        assert_eq!(default_tempo_of(&exercise), TEMPO_MIN);
    }
}

#[cfg(test)]
mod metronome_indicator_tests {
    use super::*;

    #[test]
    fn groups_follow_the_metre_and_supported_subdivision() {
        assert_eq!(metronome_indicator_groups(4.0, 1), vec![1, 1, 1, 1]);
        assert_eq!(metronome_indicator_groups(4.0, 2), vec![2, 2, 2, 2]);
        assert_eq!(metronome_indicator_groups(4.0, 3), vec![3, 3, 3, 3]);
        assert_eq!(metronome_indicator_groups(4.0, 4), vec![4, 4, 4, 4]);
        assert_eq!(metronome_indicator_groups(4.0, 6), vec![6, 6, 6, 6]);
    }

    #[test]
    fn groups_are_not_hard_coded_to_four_beats() {
        assert_eq!(metronome_indicator_groups(3.0, 2), vec![2, 2, 2]);
        assert_eq!(metronome_indicator_groups(6.0, 4), vec![4; 6]);
    }

    #[test]
    fn a_fractional_bar_ends_with_a_partial_group() {
        // The strip's light count equals the click wrap period
        // (round(bar_beats * steps)), so 3/8 is not rounded up to a full beat.
        assert_eq!(metronome_indicator_groups(1.5, 4), vec![4, 2]);
        assert_eq!(metronome_indicator_groups(1.5, 1), vec![1, 1]);
        assert_eq!(metronome_indicator_groups(2.5, 4), vec![4, 4, 2]);
        assert_eq!(metronome_indicator_groups(3.5, 6), vec![6, 6, 6, 3]);
    }

    #[test]
    fn groups_clamp_degenerate_inputs() {
        assert_eq!(metronome_indicator_groups(0.0, 0), vec![1]);
        assert_eq!(metronome_indicator_groups(2.0, 0), vec![1, 1]);
        assert_eq!(metronome_indicator_groups(f64::NAN, 2), vec![1]);
    }
}

#[cfg(test)]
mod precision_projection_tests {
    use super::*;

    fn live(judgement: Judgement, error_ms: f64, excellent: bool) -> LiveJudgement {
        LiveJudgement {
            expected_id: Some("hit-0".into()),
            iteration: Some(0),
            expected_beat: Some(0.0),
            actual_beat: Some(error_ms / 1000.0),
            instrument: Instrument::Snare,
            judgement,
            error_ms,
            excellent,
            note_score: 100.0,
            event_id: Some("event-0".into()),
            confirmed: true,
            suppressed: false,
        }
    }

    fn one_projected(judgement: Judgement, error_ms: f64, tolerance: f64) -> LiveJudgement {
        project_live_for_display(&[live(judgement, error_ms, true)], tolerance)
            .into_iter()
            .next()
            .unwrap()
    }

    #[test]
    fn adaptive_projection_collapses_perfect_and_good_into_single_visible_good() {
        let tolerance = DEFAULT_GOOD_MS;
        // Perfect (the "excellent" window) and Good both become the combined
        // Good, and the Perfect/excellent styling is dropped in the practice
        // projection only.
        let perfect = one_projected(Judgement::Perfect, 10.0, tolerance);
        assert_eq!(perfect.judgement, Judgement::Good);
        assert!(!perfect.excellent);
        assert_eq!(
            one_projected(Judgement::Good, 45.0, tolerance).judgement,
            Judgement::Good
        );
        assert_eq!(
            one_projected(Judgement::OnTime, 30.0, tolerance).judgement,
            Judgement::Good
        );
        // Outside the tolerance but inside the canonical match window the
        // canonical Early/Late semantics survive by sign.
        assert_eq!(
            one_projected(Judgement::Good, 70.0, tolerance).judgement,
            Judgement::Late
        );
        assert_eq!(
            one_projected(Judgement::Good, -70.0, tolerance).judgement,
            Judgement::Early
        );
        // A widened tolerance lifts canonical Early/Late into Good; a narrowed
        // one pushes canonical Good out of the visible window again.
        assert_eq!(
            one_projected(Judgement::Late, 90.0, tolerance + 30.0).judgement,
            Judgement::Good
        );
        assert_eq!(
            one_projected(Judgement::Early, -90.0, tolerance + 30.0).judgement,
            Judgement::Good
        );
    }

    #[test]
    fn adaptive_projection_leaves_unmatched_and_out_of_window_results_alone() {
        let tolerance = DEFAULT_GOOD_MS;
        // Missed, extra and wrong-instrument results are never relabelled and
        // never become Good, whatever the tolerance says.
        for (judgement, error) in [
            (Judgement::Missed, 0.0),
            (Judgement::Extra, 0.0),
            (Judgement::WrongInstrument, 0.0),
            (Judgement::Missed, 130.0),
        ] {
            let projected = one_projected(judgement, error, tolerance);
            assert_eq!(projected.judgement, judgement, "{judgement:?} stays");
            assert!(projected.excellent, "unmatched flags are untouched");
        }
    }

    #[test]
    fn adaptive_projection_never_mutates_the_canonical_entries() {
        let tolerance = DEFAULT_GOOD_MS;
        let canonical = vec![
            live(Judgement::Perfect, 10.0, true),
            live(Judgement::Good, 70.0, false),
            live(Judgement::Missed, 0.0, false),
        ];
        let before = canonical.clone();
        let projected = project_live_for_display(&canonical, tolerance);
        assert_eq!(canonical, before, "canonical input is unchanged");
        // The projection differs from the canonical judgements (Perfect and
        // in-window Good become one visible Good) while the canonical values
        // remain intact for scores, stars and progression.
        assert_eq!(projected[0].judgement, Judgement::Good);
        assert_eq!(canonical[0].judgement, Judgement::Perfect);
        assert_eq!(canonical[1].judgement, Judgement::Good);
        assert_eq!(canonical[2].judgement, Judgement::Missed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coach_preview::coach_preview_decision;
    use crate::learning_paths::same_exercise;
    use rudiment_core::learning::{
        AttemptQuality, GuidanceAction, GuidanceOutcome, MissingPrerequisite, PrecisionAuthority,
        PrecisionRequest,
    };
    use rudiment_core::practice::loop_label;
    use rudiment_core::{Hand, PerformanceAward};

    include!("checks/coach_session.rs");
    include!("checks/coach_plan.rs");

    #[test]
    fn keyboard_strikes_keep_their_event_time_through_handler_delay() {
        // Issue 769: the OS dispatched the key at 1000 ms, but a busy main
        // thread only ran the handler at 1070 ms. The strike is on time, so
        // the later receipt must not become the scored time.
        assert_eq!(keyboard_event_time_ms(1000.0, 1070.0), 1000.0);
        assert_eq!(keyboard_event_time_ms(1000.0, 1000.2), 1000.0);
        // Missing or out-of-domain stamps fall back to receipt: an epoch
        // timestamp, a zero/negative value, NaN and a future stamp.
        assert_eq!(keyboard_event_time_ms(1_700_000_000_000.0, 1070.0), 1070.0);
        assert_eq!(keyboard_event_time_ms(0.0, 1070.0), 1070.0);
        assert_eq!(keyboard_event_time_ms(-5.0, 1070.0), 1070.0);
        assert_eq!(keyboard_event_time_ms(f64::NAN, 1070.0), 1070.0);
        assert_eq!(keyboard_event_time_ms(1200.0, 1070.0), 1070.0);
    }

    #[test]
    fn midi_learn_is_disarmed_only_when_its_surface_closes() {
        // Leaving setup disarms an armed learn target, so a later hit cannot
        // silently change the mapping (issue 310).
        assert!(midi_learn_disarmed_by_close(true, false));
        // Opening setup or keeping it open must not cancel a pending target.
        assert!(!midi_learn_disarmed_by_close(false, true));
        assert!(!midi_learn_disarmed_by_close(true, true));
        assert!(!midi_learn_disarmed_by_close(false, false));
    }

    #[test]
    fn keyboard_bindings_cover_every_mappable_kit_element_and_keep_snare_on_j() {
        use rudiment_core::Instrument;
        // The historical snare demo key must not move.
        assert_eq!(
            keyboard_drum_binding("j"),
            Some((Instrument::Snare, Articulation::Center))
        );
        // Upper and lower case both map: the handler lower-cases the event key.
        assert_eq!(
            keyboard_drum_binding("J"),
            None,
            "handler lower-cases first"
        );
        assert_eq!(
            keyboard_drum_binding("K"),
            None,
            "handler lower-cases first"
        );
        // Every mapped kit element keeps its natural articulation.
        assert_eq!(
            keyboard_drum_binding("k"),
            Some((Instrument::Kick, Articulation::Center))
        );
        assert_eq!(
            keyboard_drum_binding("h"),
            Some((Instrument::ClosedHat, Articulation::Closed))
        );
        assert_eq!(
            keyboard_drum_binding("o"),
            Some((Instrument::OpenHat, Articulation::Open))
        );
        assert_eq!(
            keyboard_drum_binding("n"),
            Some((Instrument::PedalHat, Articulation::Pedal))
        );
        for (key, instrument) in [
            ("t", Instrument::Tom1),
            ("y", Instrument::Tom2),
            ("u", Instrument::Tom3),
        ] {
            assert_eq!(
                keyboard_drum_binding(key),
                Some((instrument, Articulation::Unspecified))
            );
        }
        assert_eq!(
            keyboard_drum_binding("p"),
            Some((Instrument::Ride, Articulation::Unspecified))
        );
        assert_eq!(
            keyboard_drum_binding("c"),
            Some((Instrument::Crash, Articulation::Unspecified))
        );
        // Transport shortcuts stay reserved for their existing behaviour.
        for reserved in ["r", " ", "escape", "tab"] {
            assert_eq!(keyboard_drum_binding(reserved), None);
        }
    }

    fn observed_at(timestamp_ms: f64) -> ObservedHit {
        ObservedHit {
            timestamp_ms,
            instrument: Instrument::Snare,
            articulation: Articulation::Center,
            velocity: 100,
            source: InputSource::Demo,
            raw_note: None,
            raw_channel: None,
        }
    }

    fn two_note_bar() -> Vec<ExpectedHit> {
        vec![
            ExpectedHit {
                id: "bar-note-1".into(),
                tick: 0,
                beat: 0.0,
                notation_beat: 0.0,
                raw_duration_ticks: Some(120),
                notation_duration_beats: 0.25,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                accent: false,
                grace: false,
                hand: Hand::R,
                channel: 9,
                note: 38,
            },
            ExpectedHit {
                id: "bar-note-2".into(),
                tick: 480,
                beat: 1.0,
                notation_beat: 1.0,
                raw_duration_ticks: Some(120),
                notation_duration_beats: 0.25,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                accent: false,
                grace: false,
                hand: Hand::L,
                channel: 9,
                note: 38,
            },
        ]
    }

    #[test]
    fn unsettled_scorer_carries_its_completed_trend_past_a_seamless_start() {
        use rudiment_core::timing_trend::TimingVoice;

        let trend = TimingTrendHandle::new();
        for beat in 0..8 {
            for (instrument, midi_note, offset, error) in [
                (Instrument::Kick, 36, 0.0, -24.0),
                (Instrument::ClosedHat, 42, 1.0, 1.0),
            ] {
                let note_beat = beat as f64 * 2.0 + offset;
                trend.observe_update(
                    &[ScoringFeedback {
                        result: HitResult {
                            expected_id: Some(format!("{midi_note}-{beat}")),
                            expected_beat: Some(note_beat),
                            expected_timestamp_ms: Some(note_beat * 1_000.0),
                            observed_ms: Some(note_beat * 1_000.0 + error),
                            actual_timestamp_ms: Some(note_beat * 1_000.0 + error),
                            error_ms: Some(error),
                            window_ms: 100.0,
                            instrument,
                            midi_note: Some(midi_note),
                            judgement: Judgement::Perfect,
                            excellent: false,
                            note_score: 100.0,
                            missed: false,
                        },
                        confirmed: true,
                    }],
                    false,
                );
            }
        }
        let expected = two_note_bar();
        let tempo_map = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 60.0,
        }];
        let origin = 1_000.0;
        let mut scorer = IncrementalScorer::new(
            &expected,
            60.0,
            origin,
            ScoringConfig::default(),
            &tempo_map,
        );
        scorer.observe(observed_at(origin), origin).unwrap();
        assert!(
            scorer.unsettled_expected() > 0,
            "the outgoing result must drain"
        );
        trend.reset_for(TimingTrendBoundary::AttemptComplete);
        let mut ledger = DrainLedger {
            last_revision: Cell::new(scorer.revision()),
            scorer,
            origin_ms: origin,
            sequence: Arc::new(BarSequence::new(&paradiddle(), &[0])),
            completion: Repetition::Fixed(1).completion(),
            completed_timing: trend.completed_context(),
            metronome: (MetronomeSupport::Off, 1),
            input_setup_evidence: coach_run::InputSetupEvidence::default().launch(10, false),
            gap: GapFeedbackContext {
                cycle: GapCycle::default(),
                bar_origin: 0,
            },
            settled_event_ids: Vec::new(),
        };
        assert_eq!(
            ExecutionStart::resolve(CountIn::Off, true),
            ExecutionStart::Seamless
        );
        trend.reset_for(TimingTrendBoundary::AttemptStart);
        assert_eq!(trend.completed_context(), None);
        ledger
            .scorer
            .advance_event_time(origin + 1_000.0 + 2.0 * DEFAULT_MATCH_MS)
            .unwrap();
        assert_eq!(ledger.scorer.finish().unwrap().matched, 1);
        let outgoing = ledger
            .completed_timing
            .expect("the scorer owns its voice trend");
        assert_eq!(outgoing.snapshot.voice_sample_count(TimingVoice::Kick), 8);
        assert_eq!(outgoing.snapshot.voice_sample_count(TimingVoice::HiHat), 8);
        assert!(outgoing.snapshot.voice_bias(TimingVoice::Kick) < -20.0);
        assert!(outgoing.snapshot.voice_bias(TimingVoice::HiHat).abs() < 5.0);
    }

    #[test]
    fn unsettled_drain_setup_change_cannot_recur_with_clean_original_input() {
        let expected = two_note_bar();
        let tempo_map = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 60.0,
        }];
        let origin = 1_000.0;
        let mut scorer = IncrementalScorer::new(
            &expected,
            60.0,
            origin,
            ScoringConfig::default(),
            &tempo_map,
        );
        scorer.observe(observed_at(origin), origin).unwrap();
        assert!(scorer.unsettled_expected() > 0);

        let mut drain = Some(DrainLedger {
            last_revision: Cell::new(scorer.revision()),
            scorer,
            origin_ms: origin,
            sequence: Arc::new(BarSequence::new(&paradiddle(), &[0])),
            completion: Repetition::Fixed(1).completion(),
            completed_timing: None,
            metronome: (MetronomeSupport::Click, 1),
            input_setup_evidence: coach_run::InputSetupEvidence::default().launch(10, false),
            gap: GapFeedbackContext {
                cycle: GapCycle::default(),
                bar_origin: 0,
            },
            settled_event_ids: Vec::new(),
        });
        let mut successor = coach_run::InputSetupEvidence::default().launch(20, false);
        coach_run::invalidate_input_setup_ledgers(
            &mut successor,
            drain
                .as_mut()
                .map(|ledger| &mut ledger.input_setup_evidence),
        );
        let ledger = drain.as_mut().unwrap();
        // The old scorer is still authoritative and may settle after the
        // changed port/mapping; its setup identity must not regain A.
        ledger
            .scorer
            .advance_event_time(origin + 1_000.0 + 2.0 * DEFAULT_MATCH_MS)
            .unwrap();
        let summary = ledger.scorer.finish().unwrap();
        assert_eq!(summary.matched, 1);
        assert_eq!(summary.missed, 1);
        let mut drained_conditions =
            PracticeConditions::new(60.0, MetronomeSupport::Click, 60.0, 180.0);
        drained_conditions.input_revision = ledger.input_setup_evidence.revision();
        let mut clean_a = drained_conditions;
        clean_a.input_revision = Some(10);
        assert!(!drained_conditions.comparable_with(clean_a));
        assert_eq!(successor.revision(), None);

        // Reproduce the same missed requirement in a later clean A-only pass.
        // Without drain invalidation these settled passes would select a
        // spurious repeated missed note from the mixed-setup tail.
        let clean_summary = rudiment_core::scoring::score_session_with_config(
            &expected,
            &[observed_at(origin)],
            60.0,
            origin,
            0.0,
            ScoringConfig::default(),
        );
        assert_eq!(clean_summary.missed, summary.missed);
        let drained = diagnosis_observation(1, "exercise", &[0], drained_conditions, 4.0, &summary);
        let clean = diagnosis_observation(2, "exercise", &[0], clean_a, 4.0, &clean_summary);
        assert_eq!(drained.note_timing, clean.note_timing);
        let mut history = LearningState::new(4);
        history.record(&drained, 0);
        history.record(&clean, 0);
        assert!(
            rudiment_core::learning::select_repeated_timing_target(history.attempts(), &clean)
                .is_none()
        );
        let mut control = LearningState::new(4);
        control.record(
            &diagnosis_observation(1, "exercise", &[0], clean_a, 4.0, &summary),
            0,
        );
        control.record(&clean, 0);
        assert!(
            rudiment_core::learning::select_repeated_timing_target(control.attempts(), &clean)
                .is_some()
        );
    }

    include!("checks/records.rs");

    fn session_record(id: &str, hash: &str, version: &str, score: f64) -> SessionRecord {
        let expected = two_note_bar();
        let mut summary = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        summary.score = Some(score);
        summary.scoring_version = version.into();
        SessionRecord {
            id: id.into(),
            ended_at: "2026-11-11T18:00:00Z".into(),
            exercise_id: "exercise".into(),
            exercise_title: "Exercise".into(),
            exercise_hash: hash.into(),
            bpm: 60.0,
            input_mode: InputSource::Demo,
            scoring_version: version.into(),
            tolerance_ms: DEFAULT_GOOD_MS,
            latency_ms: 0.0,
            summary,
            observed: vec![],
            aggregates: None,
            schema_version: 1,
            mode: AppMode::Performance,
        }
    }

    fn live_feedback(expected: &[ExpectedHit], timestamps: &[f64]) -> Vec<LiveJudgement> {
        let mut matched = HashSet::new();
        let sequence = BarSequence::new(&paradiddle(), &[0]);
        timestamps
            .iter()
            .map(|timestamp| {
                live_judgement_for_hit(
                    expected,
                    &mut matched,
                    &observed_at(*timestamp),
                    &LiveTimingContext {
                        session_start_ms: 0.0,
                        bpm: 60.0,
                        tempo_map: &[],
                        sequence: &sequence,
                        latency_ms: 0.0,
                        config: ScoringConfig::default(),
                    },
                )
            })
            .collect()
    }

    #[test]
    fn greedy_live_and_final_optimal_assignments_can_disagree() {
        let mut expected = two_note_bar();
        expected[1].beat = 0.08;
        let live = live_feedback(&expected, &[60.0, 150.0]);
        assert_eq!(live[0].expected_id.as_deref(), Some("bar-note-2"));
        assert_eq!(live[1].judgement, Judgement::Extra);
        let final_result = score_session_with_tempo_map(
            &expected,
            &[observed_at(60.0), observed_at(150.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert_eq!(final_result.matched, 2);
        assert_eq!(final_result.results[0].observed_ms, Some(60.0));
        assert_eq!(final_result.results[1].observed_ms, Some(150.0));
    }

    #[test]
    fn live_and_final_can_disagree_on_wrong_instrument_after_a_match() {
        let expected = vec![two_note_bar()[0].clone()];
        let mut kick = observed_at(0.0);
        kick.instrument = Instrument::Kick;
        let sequence = BarSequence::new(&paradiddle(), &[0]);
        let timing = LiveTimingContext {
            session_start_ms: 0.0,
            bpm: 60.0,
            tempo_map: &[],
            sequence: &sequence,
            latency_ms: 0.0,
            config: ScoringConfig::default(),
        };
        let mut matched = HashSet::new();
        live_judgement_for_hit(&expected, &mut matched, &observed_at(0.0), &timing);
        let live = live_judgement_for_hit(&expected, &mut matched, &kick, &timing);
        assert_eq!(live.judgement, Judgement::Extra);
        let final_result = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), kick],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert_eq!(final_result.wrong_instrument, 1);
        assert_eq!(
            final_result.results[1].judgement,
            Judgement::WrongInstrument
        );
    }

    // Native measurement of the actual live matcher, not the browser callback.
    // Deliberately opt-in; use a release build for meaningful timings.
    #[test]
    #[ignore]
    fn scoring_study_live_matcher_benchmark() {
        use std::time::Instant;
        for (count, spacing, gap) in [
            (500, 1000.0, false),
            (500, 250.0, false),
            (500, 125.0, false),
            (500, 62.5, false),
            (1000, 31.25, false),
            (2000, 62.5, false),
            (10000, 62.5, false),
            (2000, 62.5, true),
            (10000, 62.5, true),
            (500, 0.0, false),
        ] {
            let template = two_note_bar()[0].clone();
            let expected: Vec<_> = (0..count)
                .map(|i| ExpectedHit {
                    id: format!("n{i}-loop{}", i / 16 + 1),
                    beat: i as f64 * spacing / 1000.0,
                    notation_beat: i as f64 * spacing / 1000.0,
                    ..template.clone()
                })
                .collect();
            let sequence = BarSequence::new(&paradiddle(), &[0]);
            let timing = LiveTimingContext {
                session_start_ms: 0.0,
                bpm: 60.0,
                tempo_map: &[],
                sequence: &sequence,
                latency_ms: 0.0,
                config: ScoringConfig::default(),
            };
            let mut matched = HashSet::new();
            let mut samples = Vec::with_capacity(count);
            for i in 0..count {
                if gap && i == count / 4 {
                    continue;
                }
                let hit = observed_at(i as f64 * spacing + 5.0);
                let start = Instant::now();
                std::hint::black_box(live_judgement_for_hit(
                    &expected,
                    &mut matched,
                    &hit,
                    &timing,
                ));
                samples.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            samples.sort_by(f64::total_cmp);
            let p =
                |fraction: f64| samples[((samples.len() - 1) as f64 * fraction).ceil() as usize];
            println!(
                "live count={count} spacing_ms={spacing:.2} gap={gap} p50_ms={:.4} p95_ms={:.4} p99_ms={:.4} max_ms={:.4}",
                p(0.5),
                p(0.95),
                p(0.99),
                p(1.0)
            );
        }
    }

    #[test]
    fn reference_drums_preserve_simultaneous_instruments_in_the_active_segment() {
        let mut expected = two_note_bar();
        expected[0].velocity = 42;
        let mut duplicate = expected[1].clone();
        duplicate.id = "bar-note-2-accent".into();
        duplicate.velocity = 118;
        expected.push(duplicate);
        let mut kick = expected[0].clone();
        kick.id = "kick".into();
        kick.beat = 0.5;
        kick.instrument = Instrument::Kick;
        kick.articulation = Articulation::Center;
        expected.push(kick);
        let mut next_bar = expected[0].clone();
        next_bar.id = "next-bar".into();
        next_bar.beat = 4.0;
        expected.push(next_bar);

        let scoring = expected.iter().map(ScoringHit::from).collect::<Vec<_>>();
        assert_eq!(
            reference_drum_notes(&scoring, 0.0, 4.0),
            vec![
                ReferenceDrumNote {
                    beat: 0.0,
                    velocity: 42,
                    instrument: Instrument::Snare,
                    articulation: Articulation::Center,
                },
                ReferenceDrumNote {
                    beat: 0.5,
                    velocity: 42,
                    instrument: Instrument::Kick,
                    articulation: Articulation::Center,
                },
                ReferenceDrumNote {
                    beat: 1.0,
                    velocity: 118,
                    instrument: Instrument::Snare,
                    articulation: Articulation::Center,
                },
            ]
        );
    }

    #[test]
    fn live_tempo_change_preserves_elapsed_history_and_retimes_future_beats() {
        let exercise = paradiddle();
        let original = scaled_tempo_map(&exercise, 1, 60.0);
        let sequence = BarSequence::new(&exercise, &[]);
        let changed = retime_tempo_map(&original, &exercise, &sequence, 1, 4.0, 120.0);
        let base = changed[0].bpm;
        assert!((elapsed_ms_at_beat(4.0, base, &changed) - 4_000.0).abs() < 0.01);
        assert!((elapsed_ms_at_beat(8.0, base, &changed) - 6_000.0).abs() < 0.01);
        assert_eq!(
            changed
                .iter()
                .find(|change| change.beat == 4.0)
                .unwrap()
                .bpm,
            120.0
        );
    }

    #[test]
    fn tempo_retime_keeps_the_scorer_and_run_origin_in_agreement() {
        // Mid-run: a tempo change retimes the expected-note map but never moves
        // the run origin. Re-deriving run_start_ms from the retimed map would
        // separate it from the scorer by the retimed elapsed difference,
        // shifting every expected target and scoring on-time hits late.
        let exercise = paradiddle();
        let sequence = BarSequence::new(&exercise, &[]);
        let original = scaled_tempo_map(&exercise, 1, 60.0);
        let origin = 5_000.0;
        let retimed = retime_tempo_map(&original, &exercise, &sequence, 1, 4.0, 120.0);
        let bpm = retimed.first().map(|change| change.bpm).unwrap_or(120.0);
        let mut scorer =
            IncrementalScorer::new(&[], 60.0, origin, ScoringConfig::default(), &original);
        scorer.retime(bpm, &retimed);
        assert_eq!(
            scorer.origin_ms(),
            origin,
            "mid-run: retime moved the scorer origin"
        );
        // The per-frame anchor is recomputed from the transport start and the
        // retimed map. Deliberately make it disagree with the pinned origin:
        // the frame must not adopt it without an explicit rebase.
        let start = origin + elapsed_ms_at_beat(4.1, 60.0, &original);
        let session_start = session_start_ms_at_beat(start, 4.1, bpm, &retimed);
        assert!(
            (session_start - origin).abs() > 1.0,
            "mid-run: the scenario must exercise a divergent recomputed anchor"
        );
        assert_eq!(
            count_in_origin_shift(false, Some(scorer.origin_ms()), session_start),
            None,
            "mid-run: practice has started, so the anchor must not rebase"
        );
        assert_eq!(
            frame_origin_ms(Some(scorer.origin_ms()), session_start, false),
            origin,
            "mid-run: run_start_ms must agree with the scorer origin"
        );
        assert_eq!(
            frame_origin_ms(Some(scorer.origin_ms()), session_start, true),
            session_start,
            "mid-run: only an explicit rebase adopts the transport anchor"
        );
    }

    #[test]
    fn count_in_tempo_change_rebases_to_the_transport_origin() {
        // A tempo change during the count-in legitimately moves the first
        // practice beat: the bridge re-projects the remaining count on the
        // output clock. Halfway through a four-beat count-in at 60 BPM,
        // doubling to 120 BPM brings that beat 1000 ms earlier. Before beat 0
        // there is no practice history to preserve, so the transport anchor is
        // authoritative; pinning the pre-change origin would score the first
        // on-time note 1000 ms early and miss it.
        let expected = vec![two_note_bar()[0].clone()];
        let original = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 60.0,
        }];
        let retimed = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 120.0,
        }];
        let origin = 5_000.0;
        let count_beats = 4.0;
        let elapsed_beats = 2.0;
        let old_bpm = 60.0;
        let new_bpm = 120.0;
        let mut scorer = IncrementalScorer::new(
            &expected,
            old_bpm,
            origin,
            ScoringConfig::default(),
            &original,
        );
        scorer.retime(new_bpm, &retimed);
        let remaining = count_beats - elapsed_beats;
        let transport_origin =
            origin - remaining * 60_000.0 / old_bpm + remaining * 60_000.0 / new_bpm;
        assert_eq!(transport_origin, origin - 1_000.0);
        let session_start = session_start_ms_at_beat(transport_origin, 0.0, new_bpm, &retimed);
        assert_eq!(session_start, transport_origin);
        assert_eq!(
            count_in_origin_shift(true, Some(scorer.origin_ms()), session_start),
            Some(session_start),
            "count-in: the transport anchor must rebase the scorer"
        );
        assert_eq!(
            count_in_origin_shift(false, Some(scorer.origin_ms()), session_start),
            None,
            "count-in: the origin is pinned once practice starts"
        );
        scorer.rebase_origin(session_start);
        assert_eq!(
            frame_origin_ms(Some(scorer.origin_ms()), session_start, true),
            transport_origin,
            "count-in: run_start_ms, scorer and transport origin agree"
        );
        scorer
            .observe(observed_at(transport_origin), transport_origin)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 1);
        let residual = summary.results[0]
            .error_ms
            .expect("the count-in note scored");
        assert!(
            residual.abs() <= 5.0,
            "count-in residual {residual} ms exceeds the pause/resume control plus 5 ms"
        );
        assert!(
            (origin - transport_origin).abs() > DEFAULT_MATCH_MS,
            "the pre-change origin must miss the note by more than the match window"
        );
    }

    #[test]
    fn count_in_tempo_change_rebases_an_offset_selection_to_the_transport_origin() {
        // The selection starts at beat 8, so during the count-in the exercise
        // beat stays clamped at the offset: pre-practice is `beat < offset`,
        // never `beat < 0`. The bridge must re-project the first practice beat
        // from transport progress for that launch too; otherwise Rust rebases
        // from the stale transport origin and leaves the scorer target one
        // remaining-count delta away from the audible beat.
        let mut expected = vec![two_note_bar()[0].clone()];
        expected[0].beat = 8.0;
        expected[0].notation_beat = 8.0;
        let original = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 60.0,
        }];
        let retimed = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 120.0,
        }];
        let beat_zero = 5_000.0;
        let offset = 8.0;
        let count_beats = 4.0;
        let elapsed_count_beats = 2.0;
        let old_bpm = 60.0;
        let new_bpm = 120.0;
        // The first practice beat as projected at launch, before the change.
        let stale_first_beat = beat_zero + elapsed_ms_at_beat(offset, old_bpm, &original);
        // Halfway through the count-in, the remaining two beats shrink from
        // two seconds at 60 BPM to one at 120 BPM: the audible first beat moves
        // 1000 ms earlier. This is the bridge's output-clock re-projection.
        let remaining = count_beats - elapsed_count_beats;
        let reprojected_first_beat =
            stale_first_beat - remaining * 60_000.0 / old_bpm + remaining * 60_000.0 / new_bpm;
        assert_eq!(reprojected_first_beat, stale_first_beat - 1_000.0);
        let pre_practice_beat = offset + elapsed_count_beats - count_beats;
        assert!(pre_practice_beat < offset);
        let mut scorer = IncrementalScorer::new(
            &expected,
            old_bpm,
            beat_zero,
            ScoringConfig::default(),
            &original,
        );
        scorer.retime(new_bpm, &retimed);
        let session_start =
            session_start_ms_at_beat(reprojected_first_beat, offset, new_bpm, &retimed);
        assert_eq!(
            count_in_origin_shift(true, Some(scorer.origin_ms()), session_start),
            Some(session_start),
            "count-in: the transport anchor must rebase the scorer for an offset selection"
        );
        scorer.rebase_origin(session_start);
        assert_eq!(
            frame_origin_ms(Some(scorer.origin_ms()), session_start, true),
            session_start,
            "count-in: run_start_ms, scorer and transport origin agree"
        );
        scorer
            .observe(observed_at(reprojected_first_beat), reprojected_first_beat)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 1);
        let residual = summary.results[0]
            .error_ms
            .expect("the count-in note scored");
        assert!(
            residual.abs() <= 5.0,
            "count-in residual {residual} ms exceeds the pause/resume control plus 5 ms"
        );
        // Without the bridge re-projection the stale transport origin yields a
        // target a full 1000 ms from the audible beat, well beyond the match
        // window, so the scenario distinguishes the two paths.
        let stale_session_start =
            session_start_ms_at_beat(stale_first_beat, offset, new_bpm, &retimed);
        let stale_target = stale_session_start + elapsed_ms_at_beat(offset, new_bpm, &retimed);
        assert!(
            (stale_target - reprojected_first_beat).abs() > DEFAULT_MATCH_MS,
            "the stale transport origin must miss the audible beat"
        );
    }

    #[test]
    fn tempo_change_then_resume_preserves_the_hit_origin_for_the_next_note() {
        // Evidence #347 §6.6: after a 60->120 tempo change and resume an
        // on-time hit read +13/+14 ms versus +1/+5 ms for pause/resume alone.
        // The pause marker must preserve the one run origin, not the anchor
        // last recomputed from the retimed map: rebasing the retained hits
        // from a different origin than the scorer shifts them off target.
        // This deterministic model uses the measured divergence and asserts
        // the retained hit keeps the same origin the scorer rebases from.
        let expected = two_note_bar();
        let original = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 60.0,
        }];
        let retimed = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 120.0,
        }];
        let origin = 1_000.0;
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, origin, ScoringConfig::default(), &original);
        scorer.observe(observed_at(origin), origin).unwrap();
        scorer
            .advance_event_time(origin + 2.0 * DEFAULT_MATCH_MS + 1.0)
            .unwrap();
        scorer.retime(120.0, &retimed);
        // A running frame recomputes this anchor from the retimed map.
        let recomputed_anchor = origin + 13.5;
        // Pause preserves the run origin, not that transient anchor.
        let pause_marker = frame_origin_ms(Some(scorer.origin_ms()), recomputed_anchor, false);
        assert_eq!(pause_marker, origin);
        // Resume re-anchors on the transport origin and rebases the retained
        // hits and the scorer from the same preserved origin.
        let resumed_anchor = origin;
        let mut retained_hits = vec![observed_at(origin)];
        rebase_hits_for_resume(&mut retained_hits, pause_marker, resumed_anchor);
        scorer.rebase_origin(resumed_anchor);
        let second_target = resumed_anchor + elapsed_ms_at_beat(expected[1].beat, 120.0, &retimed);
        scorer
            .observe(observed_at(second_target), second_target)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 2);
        assert_eq!(summary.missed, 0);
        let residual = summary.results[1].error_ms.expect("second note scored");
        let control_residual_ms = 0.0;
        assert!(
            residual.abs() <= control_residual_ms + 5.0,
            "tempo residual {residual} ms exceeds the pause/resume control plus 5 ms"
        );
        // Without the contract the marker would already be the recomputed
        // anchor, moving the retained hit while the scorer rebases from the
        // transport origin. The scenario must distinguish the two by more
        // than the 5 ms allowance.
        let mut legacy_hits = vec![observed_at(origin)];
        rebase_hits_for_resume(&mut legacy_hits, recomputed_anchor, resumed_anchor);
        assert!(
            (legacy_hits[0].timestamp_ms - retained_hits[0].timestamp_ms).abs() > 5.0,
            "the recomputed anchor must move the retained hit beyond 5 ms"
        );
    }

    #[test]
    fn seamless_transition_to_a_changed_tempo_needs_no_preparation() {
        use rudiment_core::practice::SeamlessTransition;
        let exercise = paradiddle();
        let running = BarSequence::new(&exercise, &[0, 1]);
        let boundary = running.pass_end();
        let target = BarSelection::from_bars(&[2]);
        let transition =
            SeamlessTransition::new(&exercise, &running, boundary, &target, Tempo::clamped(96.0))
                .expect("the pass end is a musical boundary");
        let start = transition.execution_start();
        assert_eq!(start, ExecutionStart::Seamless);
        assert_eq!(start.preparation_beats(running.bar_beats()), 0.0);
        assert!(start.continues_transport());
        // The successor's first note lands exactly on the handoff boundary and
        // the outgoing attempt's last note stays before it, so the scorer
        // handoff keeps consecutive downbeats gap-free.
        let successor = BarSequence::from_selection(&exercise, &target);
        let successor_hits = expanded_sequence_hits(&exercise, &successor, 1);
        assert_eq!(
            successor_hits.first().expect("target has notes").beat,
            boundary
        );
        let last = expanded_sequence_hits(&exercise, &running, 1)
            .last()
            .cloned()
            .expect("running has notes");
        assert!(last.beat < boundary);
        // The scorer handoff starts from the successor's own first note: every
        // expected note is matched at the new tempo with no boundary misses.
        let observed = successor_hits
            .iter()
            .map(|hit| observed_at(hit.beat * 60_000.0 / 96.0))
            .collect::<Vec<_>>();
        let summary = score_session_with_tempo_map(
            &successor_hits,
            &observed,
            96.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert_eq!(summary.matched, successor_hits.len());
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        // A tempo change is not itself a reason to count in.
        assert_eq!(transition.tempo(), Tempo::clamped(96.0));
    }

    #[test]
    fn explicit_restart_keeps_the_configured_count_in_and_seamless_repeat_does_not() {
        let bar_beats = beats_per_bar(&paradiddle());
        let restart = ExecutionStart::resolve(CountIn::Bars(1), false);
        assert_eq!(restart.preparation_beats(bar_beats), bar_beats);
        assert!(!restart.continues_transport());
        // An uninterrupted repetition of the same scope/tempo asks for the
        // seamless handoff even though a count-in is configured.
        let repeat = ExecutionStart::resolve(CountIn::Bars(1), true);
        assert_eq!(repeat, ExecutionStart::Seamless);
        assert_eq!(repeat.preparation_beats(bar_beats), 0.0);
    }

    #[test]
    fn off_grid_seamless_request_is_rejected_so_the_caller_restarts() {
        use rudiment_core::practice::{SeamlessTransition, TransitionError};
        let exercise = paradiddle();
        let running = BarSequence::new(&exercise, &[0, 1]);
        assert_eq!(
            SeamlessTransition::new(
                &exercise,
                &running,
                running.pass_end() + 1.0,
                &BarSelection::from_bars(&[2]),
                Tempo::clamped(96.0),
            ),
            Err(TransitionError::NotAMusicalBoundary)
        );
        // Safe fallback: a fresh clock with no preparation rather than
        // adopting the transport mid-bar.
        let fallback = ExecutionStart::resolve(CountIn::Off, false);
        assert_eq!(fallback.preparation_beats(running.bar_beats()), 0.0);
        assert!(!fallback.continues_transport());
    }

    #[test]
    fn deferred_handoff_revalidates_seamless_starts_and_preserves_restarts() {
        let exercise = paradiddle();
        let running = BarSequence::new(&exercise, &[0, 1]);
        let target = [2];
        let tempo = Tempo::clamped(96.0);

        // A seamless request on the running bar grid stays seamless.
        assert_eq!(
            validated_handoff_start(
                &exercise,
                &running,
                running.pass_end(),
                &target,
                tempo,
                ExecutionStart::Seamless,
            ),
            ExecutionStart::Seamless
        );

        // A restart keeps the configured count-in: the handoff boundary never
        // silently converts preparation into a continuation.
        let restart = ExecutionStart::restart(CountIn::Bars(1));
        assert_eq!(
            validated_handoff_start(
                &exercise,
                &running,
                running.pass_end(),
                &target,
                tempo,
                restart,
            ),
            restart
        );

        // Off the bar grid the transport must not be adopted mid-bar; the
        // caller falls back to a fresh clock with no preparation.
        assert_eq!(
            validated_handoff_start(
                &exercise,
                &running,
                running.pass_end() + 1.0,
                &target,
                tempo,
                ExecutionStart::Seamless,
            ),
            ExecutionStart::restart(CountIn::Off)
        );
    }

    #[test]
    fn bar_passes_only_when_every_note_is_perfect_or_good() {
        let expected = two_note_bar();
        let perfect_and_good = live_feedback(&expected, &[0.0, 1_025.0]);
        assert!(bar_attempt_is_good(
            2,
            2,
            &perfect_and_good,
            RepeatTolerance::Standard
        ));

        let early = live_feedback(&expected, &[0.0, 939.0]);
        assert!(!bar_attempt_is_good(
            2,
            2,
            &early,
            RepeatTolerance::Standard
        ));
    }

    #[test]
    fn final_note_late_window_stays_with_its_bar_across_the_boundary() {
        let mut expected = two_note_bar();
        expected[1].beat = 3.9;
        let attempt = hits_in_bar(&expected, 0.0, 4.0);
        let target = elapsed_ms_at_beat(3.9, 120.0, &[]);
        let mut matched = HashSet::new();
        let sequence = BarSequence::new(&paradiddle(), &[0]);
        let judgement = live_judgement_for_hit(
            &attempt,
            &mut matched,
            &ObservedHit {
                timestamp_ms: target + 75.0,
                ..observed_at(target + 75.0)
            },
            &LiveTimingContext {
                session_start_ms: 0.0,
                bpm: 120.0,
                tempo_map: &[],
                sequence: &sequence,
                latency_ms: 0.0,
                config: ScoringConfig::default(),
            },
        );

        assert!(target + 75.0 > elapsed_ms_at_beat(4.0, 120.0, &[]));
        assert_eq!(judgement.expected_id.as_deref(), Some("bar-note-2"));
        assert_eq!(judgement.judgement, Judgement::Late);
    }

    #[test]
    fn repeat_segments_keep_the_paused_offset_without_moving_bar_boundaries() {
        for (offset, start, end) in [
            (0.25, 0.0, 4.0),
            (3.999, 0.0, 4.0),
            (4.25, 4.0, 8.0),
            (15.9, 12.0, 16.0),
        ] {
            assert_eq!(repeat_bar_segment(offset, 4.0, 16.0), (start, end));
        }
    }

    #[test]
    fn resuming_rebases_keyboard_and_midi_hits_without_counting_paused_time() {
        for bpm in [60.0, 72.0, 120.0, 240.0] {
            for beat in [0.25, 1.5, 3.999] {
                let mut hits = [
                    ObservedHit {
                        source: InputSource::Demo,
                        ..observed_at(1_000.0 + elapsed_ms_at_beat(beat, bpm, &[]))
                    },
                    ObservedHit {
                        source: InputSource::Midi,
                        ..observed_at(1_000.0 + elapsed_ms_at_beat(beat, bpm, &[]))
                    },
                ];
                let pause_at = 1_000.0 + elapsed_ms_at_beat(beat + 0.1, bpm, &[]);
                let resume_at = pause_at + 5_000.0;
                let resumed_origin = resume_at - elapsed_ms_at_beat(beat + 0.1, bpm, &[]);

                rebase_hits_for_resume(&mut hits, 1_000.0, resumed_origin);

                let expected_hit_time = resumed_origin + elapsed_ms_at_beat(beat, bpm, &[]);
                assert!(
                    hits.iter()
                        .all(|hit| (hit.timestamp_ms - expected_hit_time).abs() < 0.001)
                );
            }
        }
    }

    #[test]
    fn pause_preserves_a_negative_run_origin() {
        // Starting at a later bar can put beat 0 before the performance clock,
        // so a negative origin is still the origin the resumed run must
        // rebase onto. Losing it would discard the scorer and its completed
        // judgements.
        assert_eq!(resumable_origin(true, -4_250.0), Some(-4_250.0));
        assert_eq!(resumable_origin(true, 0.0), Some(0.0));
        // The 0.0 sentinel with no live scorer is not an established origin.
        assert_eq!(resumable_origin(false, -4_250.0), None);
    }

    #[test]
    fn count_in_hits_score_with_a_negative_origin_but_not_before_the_run() {
        // first_hit_ms can be negative or small when the origin is negative;
        // the origin's sign alone must not reject an in-window strike.
        assert!(count_in_hit_is_scorable(true, -120.0, -150.0));
        assert!(count_in_hit_is_scorable(true, 500.0, 480.0));
        // No live scorer yet: the origin is still the 0.0 sentinel.
        assert!(!count_in_hit_is_scorable(false, 500.0, 480.0));
        // Far ahead of the first practice beat stays rejected.
        assert!(!count_in_hit_is_scorable(true, 100.0, 480.0));
    }

    #[test]
    fn exact_successor_downbeat_is_not_an_outgoing_extra() {
        // Issue 773: a 180 BPM sixteenth seam. The outgoing snare tail is at
        // beat 3.75 (2,250 ms on a 1,000 ms origin); the incoming attempt's
        // first note is its beat zero (2,333.333 ms). Both same-instrument
        // windows cover the second strike, so routing must compare them.
        fn seam_expected(id: &str, beat: f64) -> ExpectedHit {
            ExpectedHit {
                id: id.into(),
                tick: (beat * 480.0).round() as u64,
                beat,
                notation_beat: beat,
                raw_duration_ticks: Some(120),
                notation_duration_beats: 0.25,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                accent: false,
                grace: false,
                hand: rudiment_core::Hand::Unknown,
                channel: 9,
                note: 38,
            }
        }
        fn seam_strike(ms: f64) -> ObservedHit {
            ObservedHit {
                timestamp_ms: ms,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                source: InputSource::Demo,
                raw_note: Some(38),
                raw_channel: None,
            }
        }
        let outgoing_expected = [seam_expected("out", 3.75)];
        let successor_expected = [seam_expected("in", 0.0)];
        let incoming_origin = 2_333.333_333_333_333;
        let mut outgoing = IncrementalScorer::new(
            &outgoing_expected,
            180.0,
            1_000.0,
            ScoringConfig::default(),
            &[],
        );
        let mut successor = IncrementalScorer::new(
            &successor_expected,
            180.0,
            incoming_origin,
            ScoringConfig::default(),
            &[],
        );
        // First strike is exactly the outgoing tail and stays there.
        let first = 2_250.0;
        assert!(retained_owns_boundary_hit(
            &outgoing,
            Some(&successor),
            first,
            Instrument::Snare
        ));
        outgoing.observe(seam_strike(first), first).unwrap();
        // A hit still nearer the outgoing target (30 ms late) stays on it.
        assert!(
            retained_owns_boundary_hit(&outgoing, Some(&successor), 2_280.0, Instrument::Snare),
            "a true late hit stays on the outgoing note"
        );
        // The successor's exact downbeat belongs to the successor.
        let second = incoming_origin;
        assert!(
            !retained_owns_boundary_hit(&outgoing, Some(&successor), second, Instrument::Snare),
            "an exact successor downbeat belongs to the successor"
        );
        successor.observe(seam_strike(second), second).unwrap();
        let outgoing_summary = outgoing.finish().unwrap();
        let successor_summary = successor.finish().unwrap();
        assert_eq!(outgoing_summary.matched, 1);
        assert_eq!(outgoing_summary.extras, 0);
        assert_eq!(successor_summary.matched, 1);
        assert_eq!(successor_summary.missed, 0);
    }

    #[test]
    fn missing_or_extra_hits_fail_a_bar_attempt() {
        let expected = two_note_bar();
        let missing = live_feedback(&expected, &[0.0]);
        assert!(!bar_attempt_is_good(
            2,
            1,
            &missing,
            RepeatTolerance::Standard
        ));

        let extra = live_feedback(&expected, &[0.0, 1_000.0, 1_500.0]);
        assert!(!bar_attempt_is_good(
            2,
            2,
            &extra,
            RepeatTolerance::Standard
        ));
    }

    #[test]
    fn an_empty_bar_passes_when_the_player_does_not_add_a_hit() {
        assert!(bar_attempt_is_good(0, 0, &[], RepeatTolerance::Standard));

        let extra = live_feedback(&[], &[500.0]);
        assert!(!bar_attempt_is_good(
            0,
            0,
            &extra,
            RepeatTolerance::Standard
        ));
    }

    #[test]
    fn rest_only_repeat_attempt_passes_when_silent_and_fails_on_extra_hits() {
        // The production Repeat-until-Good decision reads a confirmed
        // summary, so build both cases through the real incremental scorer
        // rather than the test-only bar rule.
        let silent = {
            let mut scorer =
                IncrementalScorer::new(&[], 120.0, 1_000.0, ScoringConfig::default(), &[]);
            scorer.finish().unwrap()
        };
        assert_eq!(silent.expected, 0);
        assert_eq!(silent.extras, 0);
        assert!(confirmed_attempt_is_good(
            &silent,
            RepeatTolerance::Standard
        ));

        let noisy = {
            let mut scorer =
                IncrementalScorer::new(&[], 120.0, 1_000.0, ScoringConfig::default(), &[]);
            scorer.observe(observed_at(1_500.0), 1_500.0).unwrap();
            scorer.finish().unwrap()
        };
        assert_eq!(noisy.extras, 1);
        assert!(!confirmed_attempt_is_good(
            &noisy,
            RepeatTolerance::Standard
        ));
    }

    include!("checks/execution.rs");

    #[test]
    fn performance_stars_are_deterministic_and_penalise_extras() {
        let expected = two_note_bar();
        let perfect = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert_eq!(
            performance_rating(&perfect).award,
            PerformanceAward::Mastered
        );
        let with_extra = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0), observed_at(1_500.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert_ne!(
            performance_rating(&with_extra).award,
            PerformanceAward::Mastered
        );
        assert!(performance_rating(&with_extra).stars < 3);
    }

    #[test]
    fn new_high_score_is_strict_and_scoped_to_the_midi_file() {
        let current = session_record("current", "same-file", SCORING_VERSION, 86.0);
        assert!(!is_new_high_score(&current, std::slice::from_ref(&current)));

        let lower = session_record("lower", "same-file", SCORING_VERSION, 85.0);
        assert!(is_new_high_score(
            &current,
            &[lower.clone(), current.clone()]
        ));
        assert_eq!(lower.summary.score, Some(85.0));

        let tied = session_record("tied", "same-file", SCORING_VERSION, 86.0);
        assert!(!is_new_high_score(&current, &[tied, current.clone()]));

        let higher = session_record("higher", "same-file", SCORING_VERSION, 90.0);
        assert!(!is_new_high_score(&current, &[higher, current.clone()]));

        let other_file = session_record("other", "other-file", SCORING_VERSION, 100.0);
        let old_version = session_record("old", "same-file", "v2", 100.0);
        assert!(!is_new_high_score(
            &current,
            &[other_file, old_version, current.clone()]
        ));
    }

    include!("checks/catalogue.rs");

    #[test]
    fn production_uses_one_incremental_scorer_constructor() {
        let production_source = include_str!("main.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .expect("production source");
        let constructors = production_source.matches("IncrementalScorer::new(").count()
            + production_source
                .matches("IncrementalScorer::from_shared(")
                .count();
        assert_eq!(constructors, 1);
    }

    /// The extracted production modules must not create a second scorer.
    /// App owns the one ledger and generation shared across practice modes;
    /// these modules only hold helpers and presentation state around it.
    #[test]
    fn extracted_modules_add_no_incremental_scorer_constructors() {
        for (name, source) in [
            ("live_feedback.rs", include_str!("live_feedback.rs")),
            ("presentation.rs", include_str!("presentation.rs")),
            ("execution.rs", include_str!("execution.rs")),
        ] {
            let production_source = source
                .split("#[cfg(test)]\nmod tests")
                .next()
                .expect("production source");
            let constructors = production_source.matches("IncrementalScorer::new(").count()
                + production_source
                    .matches("IncrementalScorer::from_shared(")
                    .count();
            assert_eq!(
                constructors, 0,
                "{name} must not construct an IncrementalScorer"
            );
        }
    }

    include!("checks/diagnostics.rs");

    include!("checks/coach_observation.rs");

    include!("checks/coach_trial.rs");
}

#[cfg(test)]
mod timing_trend_lifecycle_tests {
    use super::*;

    const ALL_BOUNDARIES: [TimingTrendBoundary; 8] = [
        TimingTrendBoundary::AttemptStart,
        TimingTrendBoundary::TempoChange,
        TimingTrendBoundary::CountIn,
        TimingTrendBoundary::Pause,
        TimingTrendBoundary::Resume,
        TimingTrendBoundary::SelectionChange,
        TimingTrendBoundary::AttemptComplete,
        TimingTrendBoundary::Navigation,
    ];

    fn feedback(judgement: Judgement, error_ms: Option<f64>, confirmed: bool) -> ScoringFeedback {
        feedback_at(judgement, error_ms, confirmed, 4.0)
    }

    fn feedback_at(
        judgement: Judgement,
        error_ms: Option<f64>,
        confirmed: bool,
        beat: f64,
    ) -> ScoringFeedback {
        ScoringFeedback {
            result: HitResult {
                expected_id: Some("note-1".into()),
                expected_beat: Some(beat),
                expected_timestamp_ms: Some(beat * 1000.0),
                observed_ms: Some(beat * 1000.0 + error_ms.unwrap_or(0.0)),
                actual_timestamp_ms: Some(beat * 1000.0 + error_ms.unwrap_or(0.0)),
                error_ms,
                window_ms: 100.0,
                instrument: Instrument::Snare,
                midi_note: Some(38),
                judgement,
                excellent: false,
                note_score: 100.0,
                missed: judgement == Judgement::Missed,
            },
            confirmed,
        }
    }

    #[test]
    fn the_live_handle_counts_only_confirmed_matched_hits() {
        let trend = TimingTrendHandle::new();
        trend.observe_update(
            &[
                feedback(Judgement::Perfect, Some(5.0), true),
                feedback(Judgement::Perfect, Some(6.0), false),
                feedback(Judgement::Missed, None, true),
            ],
            false,
        );
        assert_eq!(trend.snapshot().samples, 1);
        trend.observe_update(&[feedback(Judgement::Good, Some(7.0), true)], false);
        assert_eq!(trend.snapshot().samples, 2);
    }

    #[test]
    fn outgoing_attempt_results_never_join_the_successor_trend() {
        let trend = TimingTrendHandle::new();
        trend.observe_update(&[feedback(Judgement::Late, Some(30.0), true)], false);
        assert_eq!(trend.snapshot().samples, 1);
        // The retained ledger of the attempt that handed off settles after the
        // successor started; those results are routed, not attributed here.
        trend.observe_update(&[feedback(Judgement::Late, Some(40.0), true)], true);
        assert_eq!(trend.snapshot().samples, 1);
        assert!((trend.snapshot().bias_ms - 30.0).abs() < 1e-9);
    }

    #[test]
    fn the_live_handle_publishes_a_cue_only_after_sustained_evidence_and_resets_it() {
        let trend = TimingTrendHandle::new();
        assert_eq!(trend.cue(), TimingCue::Neutral);
        // Five distinct onset positions are not yet enough, however strong the
        // hits. Late results routed from an outgoing attempt never advance it.
        for index in 0..5 {
            trend.observe_update(
                &[feedback_at(
                    Judgement::Late,
                    Some(10.0 + index as f64 * 4.0),
                    true,
                    index as f64,
                )],
                false,
            );
        }
        assert_eq!(trend.cue(), TimingCue::Neutral);
        // Truly drifting hits then earn the speed cue.
        for index in 5..12 {
            trend.observe_update(
                &[feedback_at(
                    Judgement::Late,
                    Some(10.0 + index as f64 * 4.0),
                    true,
                    index as f64,
                )],
                false,
            );
        }
        assert_eq!(trend.cue(), TimingCue::Dragging);
        trend.observe_update(&[feedback(Judgement::Early, Some(-60.0), true)], true);
        assert_eq!(trend.cue(), TimingCue::Dragging);
        trend.reset_for(TimingTrendBoundary::CountIn);
        assert_eq!(trend.cue(), TimingCue::Neutral);
        assert!(trend.snapshot().is_empty());
    }

    #[test]
    fn a_flat_offset_asks_for_placement_instead_of_speed() {
        let trend = TimingTrendHandle::new();
        for index in 0..12 {
            trend.observe_update(
                &[feedback_at(Judgement::Late, Some(30.0), true, index as f64)],
                false,
            );
        }
        assert_eq!(trend.cue(), TimingCue::Placement);
    }

    #[test]
    fn every_attempt_lifecycle_boundary_discards_the_prior_trend() {
        for boundary in ALL_BOUNDARIES {
            let trend = TimingTrendHandle::new();
            for index in 0..12 {
                trend.observe_update(
                    &[feedback_at(
                        Judgement::Late,
                        Some(10.0 + index as f64 * 4.0),
                        true,
                        index as f64,
                    )],
                    false,
                );
            }
            assert!(!trend.snapshot().is_empty(), "{boundary:?} needs history");
            assert_eq!(trend.cue(), TimingCue::Dragging, "{boundary:?} needs a cue");
            trend.reset_for(boundary);
            assert!(
                trend.snapshot().is_empty(),
                "{boundary:?} must discard the prior trend"
            );
            assert_eq!(
                trend.cue(),
                TimingCue::Neutral,
                "{boundary:?} must clear the visible cue"
            );
            if boundary == TimingTrendBoundary::AttemptComplete {
                let completed = trend
                    .completed_context()
                    .expect("attempt completion retains one boundary snapshot");
                assert_eq!(completed.snapshot.samples, 12);
                assert_eq!(completed.cue, TimingCue::Dragging);
                trend.reset_for(TimingTrendBoundary::AttemptComplete);
                assert_eq!(
                    trend.completed_context().map(|context| context.boundary_id),
                    Some(completed.boundary_id.wrapping_add(1)),
                    "a later seamlessly running placeholder gets a fresh identity"
                );
                // A following lifecycle boundary invalidates any unconsumed
                // completion snapshot; it must never leak into another run.
                trend.reset_for(TimingTrendBoundary::AttemptStart);
                assert_eq!(trend.completed_context(), None);
            } else {
                assert_eq!(trend.completed_context(), None);
            }
        }
    }

    /// The boundary behaviour above only matters if the app actually invokes
    /// each boundary. Production source is checked as a whole (the enum
    /// definition has no `TimingTrendBoundary::` prefix), so an unwired
    /// variant fails here even though it would still reset when called.
    #[test]
    fn production_wires_every_timing_trend_boundary() {
        let production_source = include_str!("main.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .expect("production source");
        for boundary in ALL_BOUNDARIES {
            let marker = format!("TimingTrendBoundary::{boundary:?}");
            assert!(
                production_source.contains(&marker),
                "{marker} is not wired into the app lifecycle"
            );
        }
    }
}
