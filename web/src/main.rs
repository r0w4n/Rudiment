use js_sys::{Array, Date, Function, Promise, Uint8Array};
use leptos::prelude::*;
use lucide_leptos::{
    ChartGantt, ChartNoAxesCombined, FastForward, FolderOpen, ListMusic, Pause, Pencil, Play, Plus,
    Rewind, RotateCcw, Route, Settings as SettingsIcon, Star, TrendingUp, UserRound, X,
};
use rudiment_core::adaptive::{
    AdaptiveAction, AdaptiveAttempt, AdaptiveDecision, AdaptivePhase, AdaptiveSettings,
};
use rudiment_core::learning::{
    AdaptiveLearningPolicy, AttemptObservation, AttemptQuality, BarObservation, BarPattern,
    BarRange, CanonicalAttemptResult, CanonicalWindows, CountInChoice, DiagnosisChoice,
    DiagnosisOutcome, DiagnosisPolicy, DiagnosisPolicyConfig, DiagnosisPreference,
    DiagnosisRecommendation, EvidenceSample, ExplanationCode, LearningDecision, LearningPolicy,
    LearningPolicyConfig, LearningSession, LearningState, MetronomeRequest, MetronomeSupport,
    PracticeConditions, PracticeIntent, PracticeMode, PracticeScope, PrecisionAuthority,
    PrecisionCommand, PrecisionHold, PrecisionMechanism, PrecisionPolicyConfig, PrecisionRequest,
    ReassessmentVerdict, SupportProgressionConfig, TempoPolicyConfig, TempoProgressionConfig,
    TempoRequest, TrialAcceptanceCriteria, TrialEvent, TrialRestoration, TrialSession, TrialStage,
    bar_patterns, baseline_accuracy_pct,
};
use rudiment_core::metadata::ExerciseMetadata;
use rudiment_core::practice::{
    BarSelection, BarSequence, CountIn, ExecutionCompletion, ExecutionStart, Repetition,
    ScoringHit, SeamlessTransition, Subdivision, TEMPO_MAX_BPM as TEMPO_MAX,
    TEMPO_MIN_BPM as TEMPO_MIN, Tempo, beats_per_bar, exercise_beats,
    expanded_sequence_scoring_hits, expanded_sequence_tempo_map, expected_notes_per_bar,
    legacy_selected_bars, repeat_bar_segment, retime_tempo_map, scaled_sequence_tempo_map,
    scaled_tempo_map, scoring_hits_in_bar, source_bar, total_bars,
};
#[cfg(test)]
use rudiment_core::practice::{expanded_sequence_hits, hits_in_bar};
use rudiment_core::precision::{
    PrecisionState, PrecisionTracker, context_cap_ms, project_judgement,
};
#[cfg(test)]
use rudiment_core::score_session_with_tempo_map;
use rudiment_core::timing_cue::{TimingCue, TimingCueState};
use rudiment_core::timing_trend::TimingTrendEstimator;
#[cfg(test)]
use rudiment_core::timing_trend::TimingTrendSnapshot;
use rudiment_core::{
    Articulation, DEFAULT_GOOD_MS, DEFAULT_MATCH_MS, DEFAULT_PERFECT_MS, DeliveryOutcome, Exercise,
    ExpectedHit, HitResult, IncrementalScorer, InputSource, Instrument, Judgement,
    MAX_MIDI_FILE_BYTES, MidiBinding, ObservedHit, SCORING_INVALID_HIT_PENALTY, SCORING_VERSION,
    ScoringConfig, ScoringFeedback, SessionSummary, TempoChange, beat_at_elapsed_ms, classify_midi,
    elapsed_ms_at_beat, paradiddle, parse_midi, performance_rating,
    performance_rating_with_perfect, summary_from_results,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashSet, VecDeque},
    rc::Rc,
    sync::Arc,
    sync::OnceLock,
    sync::atomic::{AtomicBool, Ordering},
};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};

/// Learning Paths domain/data layer (issue 165): pure path definitions and
/// selectors over the canonical built-in catalogue and saved performance
/// history. Stage 2 (navigation UI) will consume its public selectors, so the
/// domain surface is deliberately dormant (unused) until that stage lands.
#[allow(dead_code)]
mod learning_paths;
mod warm_up;

type FrameCallback = Closure<dyn FnMut(f64, f64, f64, f64)>;
type DoneCallback = Closure<dyn FnMut()>;
type CallbackSlot<T> = Rc<RefCell<Option<T>>>;
type LaunchRun = Rc<dyn Fn(f64, f64, bool, bool)>;
type LaunchSlot = Rc<RefCell<Option<LaunchRun>>>;
type StartRun = Rc<dyn Fn(ExecutionStart)>;
type StartSlot = CallbackSlot<StartRun>;
/// Adaptive advance: consumes one completed attempt; the flag reports that a
/// seamless placeholder successor is already running (issue 158 drain path).
type AdaptiveAdvance = Rc<dyn Fn(SessionSummary, bool)>;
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
    /// Metronome conditions the owning attempt launched with. The successor may
    /// already play different support, so the drain must not borrow its state.
    metronome: MetronomeSupport,
    /// Event ids of the judgements this ledger merged into the running
    /// successor's projection while it drained (issue 278 A). They are the
    /// outgoing attempt's settled tail feedback; once its summary is
    /// complete they are erased so they cannot persist as stale feedback
    /// into the repeated attempt.
    settled_event_ids: Vec<String>,
}
type DrainSlot = Rc<RefCell<Option<DrainLedger>>>;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Difficulty {
    Beginner,
    Intermediate,
    Advanced,
}

impl Difficulty {
    fn label(self) -> &'static str {
        match self {
            Self::Beginner => "Beginner",
            Self::Intermediate => "Intermediate",
            Self::Advanced => "Advanced",
        }
    }
}

fn parse_difficulty_label(label: &str) -> Option<Difficulty> {
    match label {
        "Beginner" => Some(Difficulty::Beginner),
        "Intermediate" => Some(Difficulty::Intermediate),
        "Advanced" => Some(Difficulty::Advanced),
        _ => None,
    }
}

/// One built-in catalogue entry, loaded from the authoritative versioned
/// manifest (`web/public/exercises/rudiments/manifest.json`, issue 116) instead
/// of a hand-maintained Rust list. Metadata beyond the library facets is kept
/// verbatim so future consumers (#115 dynamics, #117 interface) can rely on the
/// same contract.
#[derive(Debug, Clone, PartialEq)]
struct BuiltinRudiment {
    id: String,
    title: String,
    description: String,
    difficulty: Difficulty,
    exercise_type: String,
    technique_tags: Vec<String>,
    metadata: ExerciseMetadata,
    meter: String,
    bars: u32,
    starting_bpm: f64,
    asset_path: String,
    provenance: String,
    instruments: Vec<String>,
    note_count: usize,
    sha256: String,
    pas_number: Option<u32>,
    pas_family: Option<String>,
    pas_tier: Option<u32>,
    pas_tier_order: Option<u32>,
    pas_learning_order: Option<u32>,
}

/// Intermediate deserialisation shape; `difficulty` is validated separately so
/// unknown levels can never silently demote an entry.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
struct CatalogueManifestFile {
    exercises: Vec<CatalogueEntryFile>,
}

#[derive(Debug, Deserialize)]
struct CatalogueEntryFile {
    id: String,
    title: String,
    #[serde(default)]
    description: String,
    difficulty: String,
    exercise_type: String,
    #[serde(default)]
    technique_tags: Vec<String>,
    metadata: ExerciseMetadata,
    #[serde(default)]
    meter: String,
    #[serde(default)]
    bars: u32,
    #[serde(default)]
    starting_bpm: f64,
    asset_path: String,
    #[serde(default)]
    provenance: String,
    #[serde(default)]
    instruments: Vec<String>,
    #[serde(default)]
    note_count: usize,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    pas_number: Option<u32>,
    #[serde(default)]
    pas_family: Option<String>,
    #[serde(default)]
    pas_tier: Option<u32>,
    #[serde(default)]
    pas_tier_order: Option<u32>,
    #[serde(default)]
    pas_learning_order: Option<u32>,
}

/// The single authoritative built-in catalogue: parsed once from the embedded
/// versioned manifest. Unknown personal/import metadata is handled by the
/// library facet functions, which treat imports as matching only "All".
fn builtin_catalogue() -> &'static [BuiltinRudiment] {
    static CATALOGUE: OnceLock<Vec<BuiltinRudiment>> = OnceLock::new();
    CATALOGUE.get_or_init(|| {
        let file: CatalogueManifestFile =
            serde_json::from_str(include_str!("../public/exercises/rudiments/manifest.json"))
                .expect("built-in exercise catalogue manifest parses");
        let entries: Vec<BuiltinRudiment> = file
            .exercises
            .into_iter()
            .map(|entry| BuiltinRudiment {
                difficulty: parse_difficulty_label(&entry.difficulty)
                    .unwrap_or(Difficulty::Beginner),
                id: entry.id,
                title: entry.title,
                description: entry.description,
                exercise_type: entry.exercise_type,
                technique_tags: entry.technique_tags,
                metadata: entry.metadata,
                meter: entry.meter,
                bars: entry.bars,
                starting_bpm: entry.starting_bpm,
                asset_path: entry.asset_path,
                provenance: entry.provenance,
                instruments: entry.instruments,
                note_count: entry.note_count,
                sha256: entry.sha256,
                pas_number: entry.pas_number,
                pas_family: entry.pas_family,
                pas_tier: entry.pas_tier,
                pas_tier_order: entry.pas_tier_order,
                pas_learning_order: entry.pas_learning_order,
            })
            .collect();
        // Every exercise source shares the canonical metadata schema; the
        // embedded manifest is validated once at catalogue construction so an
        // unknown tag, duplicate ID, bad prerequisite or missing field can
        // never reach the library silently.
        let metadata: Vec<ExerciseMetadata> =
            entries.iter().map(|entry| entry.metadata.clone()).collect();
        if let Err(errors) = rudiment_core::metadata::validate_catalogue(&metadata) {
            panic!("built-in exercise metadata is invalid: {errors:?}");
        }
        entries
    })
}

#[cfg(test)]
fn builtin_count(difficulty: Option<Difficulty>) -> usize {
    builtin_catalogue()
        .iter()
        .filter(|item| difficulty.is_none_or(|level| item.difficulty == level))
        .count()
}

/// Library display order (issue 122). The catalogue keeps its grouped
/// progression — fundamentals first, then the PAS rudiments, the canonical
/// startup paradiddle and finally the structured routines — but the PAS block
/// follows the Vic Firth/John Wooton learning sequence recorded in the
/// manifest (`pas_learning_order`) instead of PAS numerical order. Official
/// PAS numbering and difficulty metadata stay untouched on each entry. The
/// sort applied over this key is stable, so filtering, search and favourites
/// only hide entries and never reorder the surviving ones.
fn library_display_order(item: &BuiltinRudiment) -> (u8, u32) {
    if item.pas_number.is_some() {
        // Every PAS entry must carry a learning order; fall back on PAS
        // numbering (deterministically behind all sequenced entries) if one is
        // ever missing.
        (1, item.pas_learning_order.unwrap_or(u32::MAX))
    } else if item.id == "single-paradiddle" {
        (2, 0)
    } else if item.id.starts_with("w") {
        (3, 0)
    } else {
        (0, 0)
    }
}

/// Canonical built-in identity (issue 122): a library load carries the
/// manifest's stable id, so the selectable exercise and the startup paradiddle
/// share one logical identity for history, high scores and favourites. The
/// override applies only when the loaded bytes hash to the catalogued asset
/// (never misattributing scores to changed musical content), and personal
/// imports (no builtin id) keep the parser's content-hash identity.
fn canonical_library_exercise(mut parsed: Exercise, builtin_id: &str) -> Exercise {
    if builtin_catalogue()
        .iter()
        .any(|entry| entry.id == builtin_id && entry.sha256 == parsed.content_hash)
    {
        parsed.id = builtin_id.to_string();
    }
    parsed
}

// Library catalogue metadata (issue 117, catalogue from #116). Built-in
// entries carry their authoritative manifest metadata: exercise type,
// technique tags and an instrument list derived from the supplied manifest's
// GM mapping. Personal imports carry unknown metadata and match only the
// "All" value of a facet.
fn builtin_type(item: &BuiltinRudiment) -> &str {
    &item.exercise_type
}

// The manifest stores lowercase tags; the library facet shows them
// title-cased. Multi-technique entries match any of their tags.
fn builtin_techniques(item: &BuiltinRudiment) -> Vec<String> {
    item.technique_tags
        .iter()
        .map(|tag| {
            let mut characters = tag.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

fn builtin_instruments(item: &BuiltinRudiment) -> String {
    let available: std::collections::BTreeSet<&str> = item
        .instruments
        .iter()
        .map(|instrument| instrument.as_str())
        .collect();
    let mut parts: Vec<&str> = Vec::new();
    if available.contains("snare") {
        parts.push("Snare");
    }
    if available.contains("closed hi-hat") || available.contains("pedal hi-hat") {
        parts.push("Hi-hat");
    }
    if available.contains("kick") {
        parts.push("Kick");
    }
    if available.contains("high tom")
        || available.contains("mid tom")
        || available.contains("floor tom")
    {
        parts.push("Toms");
    }
    if parts.is_empty() {
        // Unknown instruments stay grouped under the generic kit label.
        "Snare".to_string()
    } else {
        parts.join(", ")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Favourites {
    builtin: Vec<String>,
    personal: Vec<String>,
}

impl Favourites {
    fn toggle_builtin(&mut self, id: &str) {
        if let Some(position) = self.builtin.iter().position(|item| item == id) {
            self.builtin.remove(position);
        } else {
            self.builtin.push(id.to_string());
        }
    }

    fn toggle_personal(&mut self, hash: &str) {
        if let Some(position) = self.personal.iter().position(|item| item == hash) {
            self.personal.remove(position);
        } else {
            self.personal.push(hash.to_string());
        }
    }
}

// Shared filter rules so every view applies the same combinable predicates.
#[derive(Clone)]
struct LibraryFilters {
    search: String,
    difficulty: Option<Difficulty>,
    kind: String,
    technique: String,
    instruments: String,
    favourites_only: bool,
    favourites: Favourites,
}

impl PartialEq for LibraryFilters {
    fn eq(&self, other: &Self) -> bool {
        self.search == other.search
            && self.difficulty == other.difficulty
            && self.kind == other.kind
            && self.technique == other.technique
            && self.instruments == other.instruments
            && self.favourites_only == other.favourites_only
            && self.favourites == other.favourites
    }
}

impl LibraryFilters {
    fn matches_builtin(&self, item: &BuiltinRudiment) -> bool {
        if !self.search.is_empty() {
            let query = self.search.to_lowercase();
            let hay = format!(
                "{} {} {}",
                item.title,
                item.description,
                item.technique_tags.join(" ")
            );
            if !hay.to_lowercase().contains(&query) {
                return false;
            }
        }
        if self
            .difficulty
            .is_some_and(|level| item.difficulty != level)
        {
            return false;
        }
        if self.kind != "All" && builtin_type(item) != self.kind {
            return false;
        }
        if self.technique != "All" && !builtin_techniques(item).contains(&self.technique) {
            return false;
        }
        if self.instruments != "All" && builtin_instruments(item) != self.instruments {
            return false;
        }
        if self.favourites_only && !self.favourites.builtin.contains(&item.id) {
            return false;
        }
        true
    }

    fn matches_import(&self, item: &SavedMidiImport) -> bool {
        // Imports carry unknown difficulty/technique/instrument facets, so a
        // specific facet value excludes them; the name search and favourites
        // still apply.
        if !self.search.is_empty()
            && !item
                .name
                .to_lowercase()
                .contains(&self.search.to_lowercase())
        {
            return false;
        }
        if self.kind != "All"
            || self.difficulty.is_some()
            || self.technique != "All"
            || self.instruments != "All"
        {
            return false;
        }
        if self.favourites_only && !self.favourites.personal.contains(&item.hash) {
            return false;
        }
        true
    }
}

// Filter selections persist in local storage (issue 117 feedback) so reopening
// the library or reloading the page restores them. Only the *selections* are
// persisted: the collapsed/expanded panel state deliberately starts collapsed
// on every open. Values are sanitised against the current facet options so a
// stale stored value can never hide the whole catalogue.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SavedLibraryFilters {
    source: Option<String>,
    difficulty: Option<String>,
    kind: Option<String>,
    technique: Option<String>,
    instruments: Option<String>,
    favourites_only: Option<bool>,
}

const LIBRARY_SOURCES: [&str; 3] = ["All", "Built-in", "Your imports"];
// Facet vocabularies follow the versioned catalogue manifest (#116): exercise
// types come straight from `exercise_type`, techniques from the manifest's
// lowercase `technique_tags` (shown title-cased), and instruments from the
// manifest instrument lists (see `builtin_instruments`).
const LIBRARY_TYPES: [&str; 6] = [
    "All",
    "Rudiment",
    "Technical Exercise",
    "Pyramid",
    "Groove",
    "Warm-up",
];
const LIBRARY_TECHNIQUES: [&str; 12] = [
    "All",
    "Accents",
    "Coordination",
    "Doubles",
    "Drags",
    "Flams",
    "Ghost notes",
    "Grooves",
    "Paradiddles",
    "Rolls",
    "Singles",
    "Subdivisions",
];
const LIBRARY_INSTRUMENTS: [&str; 5] = [
    "All",
    "Snare",
    "Snare, Kick",
    "Snare, Hi-hat, Kick",
    "Snare, Hi-hat, Kick, Toms",
];

fn sanitise_library_facet(value: Option<String>, allowed: &[&str]) -> String {
    value
        .filter(|candidate| allowed.contains(&candidate.as_str()))
        .unwrap_or_else(|| "All".to_string())
}

// Favourite persistence: one IndexedDB write per toggle, failures surface in
// the existing import-error row without interrupting the library.
fn persist_favourites(value: Favourites, import_error: RwSignal<Option<String>>) {
    spawn_local(async move {
        let payload = serde_wasm_bindgen::to_value(&value).unwrap_or(JsValue::NULL);
        if let Err(error) = JsFuture::from(save_favourites(payload)).await {
            import_error.set(Some(format!(
                "Favourites could not be saved: {}",
                error.as_string().unwrap_or_else(|| format!("{error:?}"))
            )));
        }
    });
}
const CONTINUOUS_LOOP_CHUNK: u8 = 240;
// Usable metronome tempo range (#54) is defined once by the practice
// execution controls (`TEMPO_MIN_BPM`/`TEMPO_MAX_BPM`, aliased above): every
// integer BPM inside it must stay selectable, so sliders keep unit steps and
// snapping is applied to pointer input only.
/// Slider drags and taps snap to this grid; the -/+ buttons and typed values
/// keep 1 BPM precision.
const TEMPO_SLIDER_SNAP: f64 = 5.0;

/// #238: the selected exercise's own tempo is the metronome default shown in
/// the tempo settings. It is clamped and rounded exactly like the load path
/// that seeds `bpm` from a loaded exercise, so the displayed default, its
/// slider marker and the reset target always agree. Current practice or
/// adaptive tempo changes never feed this value.
fn default_tempo_of(exercise: &Exercise) -> f64 {
    Tempo::clamped(exercise.tempo_bpm).bpm().round()
}

const RESULT_DISMISS_GRACE_MS: f64 = 500.0;
/// Issue 393: two activations of Reset within this window are one deliberate
/// double gesture (opening the full-exercise confirmation) rather than two
/// independent restarts. The first activation is deferred until the window
/// expires so a double gesture never starts playback in between.
const RESTART_DOUBLE_ACTIVATION_MS: i32 = 400;
/// The monotonic deadline after which a drum hit may dismiss a freshly opened
/// result modal. The grace keeps the hit that completed the run from being
/// read as a dismissal of its own result.
fn result_dismiss_deadline() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| performance.now() + RESULT_DISMISS_GRACE_MS)
        .unwrap_or(Date::now() + RESULT_DISMISS_GRACE_MS)
}
/// Issue 181: the short, visible automatic-advancement countdown shown in the
/// results modal after a three-star pathway result. The manual "Next exercise"
/// action is available immediately and never has to wait for it.
const PATH_ADVANCE_COUNTDOWN_MS: f64 = 5000.0;
/// Tick interval of the visible countdown; fast enough to render whole
/// seconds smoothly without doing meaningful per-tick work.
const PATH_ADVANCE_TICK_MS: i32 = 200;
/// Issue 284: how long the three-star success announcement stays visible over
/// the workspace after the results modal closes during the transition. Long
/// enough to read while the next exercise loads, then it clears itself so a
/// stale message never lingers into unrelated practice.
const PATH_ADVANCE_ANNOUNCEMENT_MS: i32 = 6000;
const SCORING_DELIVERY_GRACE_MS: f64 = 32.0;
const SCORING_TAIL_MS: f64 = 2.0 * DEFAULT_MATCH_MS + SCORING_DELIVERY_GRACE_MS + 2.0;
const LIVE_UNMATCHED_FEEDBACK_LIMIT: usize = 256;

// Guided latency calibration (issue 274). The calibration is audio-led: the
// bridge schedules four count-in clicks on a distinct timbre, then twelve
// equally spaced beat cues at a fixed 80 BPM - the first two cues are
// explicitly unscored practice beats, the last ten are measured. Errors are
// `MIDI event timestamp - expected audible click timestamp` in the shared
// performance clock (Web Audio output-timestamp correlation), so the measured
// signed offset keeps the established convention and the scoring pipeline
// continues to subtract it unchanged.
const CAL_COUNT_IN_BEATS: usize = 4;
const CAL_PRACTICE_BEATS: usize = 2;
const CAL_MEASURED_BEATS: usize = 10;
/// 80 BPM - a comfortable fixed tempo for striking along with the clicks.
const CAL_BEAT_MS: f64 = 750.0;
/// Matching window, comfortably below half a beat; windows of adjacent cues
/// therefore never overlap at this tempo, so a hit can only ever be eligible
/// for one cue and nearest-eligible matching stays unambiguous.
const CAL_WINDOW_MS: f64 = 300.0;
/// Extra margin after a cue window closes before the timer marks the beat as
/// missed, so a hit stamped exactly at the window edge is still processed
/// before its window is judged.
const CAL_WINDOW_CLOSE_MARGIN_MS: f64 = 60.0;
/// Quality gate: at least seven of the ten measured beats must be well
/// matched and retained after outlier rejection.
const CAL_MIN_VALID_HITS: usize = 7;
/// Quality gate: retained errors must not be more dispersed than this robust
/// spread (scaled median absolute deviation). Deterministic and testable;
/// verified against real hardware before shipping.
const CAL_MAX_DISPERSION_MS: f64 = 30.0;
/// Outlier rejection: robust median + scaled MAD rule with a floor so an
/// unusually tight run cannot reject near-identical samples.
const CAL_OUTLIER_SIGMA_SCALE: f64 = 3.0;
const CAL_MAD_TO_SIGMA: f64 = 1.4826;
const CAL_OUTLIER_FLOOR_MS: f64 = 25.0;

/// The displayed measurement ordinal for one measured cue, 1/10 through
/// 10/10. It is derived from the audio-scheduled cue's own timer — never from
/// a hit or a closed window — so the sequence stays stable between clicks
/// regardless of early, late, duplicate, missed or unrelated hits.
fn measured_cue_ordinal(cue_index: usize) -> usize {
    debug_assert!(cue_index >= CAL_PRACTICE_BEATS);
    cue_index - CAL_PRACTICE_BEATS + 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CalibrationStage {
    Idle,
    Preparing,
    CountIn,
    Practice,
    Measuring,
    Result,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CalibrationSlot {
    Practice,
    Measured,
}

#[derive(Debug, Clone, Copy)]
struct CalibrationCue {
    /// Expected audible presentation time in the shared performance clock.
    time: f64,
    slot: CalibrationSlot,
    /// Error (ms) of the matched hit; `None` while the cue is unconsumed.
    matched: Option<f64>,
    /// Set when the cue's window closed without an eligible hit.
    missed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum CalibrationHit {
    Practice { beat: usize },
    Measured { beat: usize, error_ms: f64 },
    Extra,
}

/// Robust calibration result; `consistent` is the quality gate deciding
/// whether the suggested offset may be applied at all.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct CalibrationOutcome {
    suggested_offset_ms: Option<f64>,
    valid: usize,
    missed: usize,
    rejected: usize,
    extras: usize,
    consistent: bool,
}

/// State machine for one guided calibration attempt. Matching never zips the
/// nth hit with the nth cue: each hit is paired with the nearest eligible,
/// not-yet-consumed cue inside the window, so a stray, early, late, duplicate
/// or unrelated hit can never shift the remaining beat assignments.
#[derive(Debug, Default)]
struct CalibrationSession {
    cues: Vec<CalibrationCue>,
    extras: usize,
}

impl CalibrationSession {
    /// `cue_times` holds all practice + measured cue times in the shared
    /// performance clock, practice beats first.
    fn new(cue_times: Vec<f64>) -> Self {
        let cues = cue_times
            .into_iter()
            .enumerate()
            .map(|(index, time)| CalibrationCue {
                time,
                slot: if index < CAL_PRACTICE_BEATS {
                    CalibrationSlot::Practice
                } else {
                    CalibrationSlot::Measured
                },
                matched: None,
                missed: false,
            })
            .collect();
        Self { cues, extras: 0 }
    }

    // Retained for deterministic session accounting in the calibration tests;
    // the visible ordinals no longer read them (issue 286).
    #[cfg_attr(not(test), allow(dead_code))]
    fn practice_hit_count(&self) -> usize {
        self.cues
            .iter()
            .take(CAL_PRACTICE_BEATS)
            .filter(|cue| cue.matched.is_some())
            .count()
    }

    fn measured_matched(&self) -> usize {
        self.cues
            .iter()
            .skip(CAL_PRACTICE_BEATS)
            .filter(|cue| cue.matched.is_some())
            .count()
    }

    /// Measured beats whose window has closed - consumed by a hit or marked
    /// missed. Kept for deterministic session accounting in tests; the
    /// visible measurement ordinal is driven by the audio-scheduled cue
    /// timers, never by window closures (issue 286).
    #[cfg_attr(not(test), allow(dead_code))]
    fn measured_windows_closed(&self) -> usize {
        self.cues
            .iter()
            .skip(CAL_PRACTICE_BEATS)
            .filter(|cue| cue.matched.is_some() || cue.missed)
            .count()
    }

    /// Pair one accepted hit (snare Note On, positive velocity) with its cue.
    /// Ties resolve to the earliest eligible cue; hits outside every open
    /// window are extras and never advance the counter.
    fn record(&mut self, timestamp_ms: f64) -> CalibrationHit {
        let mut best: Option<(usize, f64)> = None;
        for (index, cue) in self.cues.iter().enumerate() {
            if cue.matched.is_some() {
                continue;
            }
            let distance = (timestamp_ms - cue.time).abs();
            if distance > CAL_WINDOW_MS {
                continue;
            }
            if best.is_none_or(|(_, best_distance)| distance < best_distance) {
                best = Some((index, distance));
            }
        }
        let Some((index, _)) = best else {
            self.extras += 1;
            return CalibrationHit::Extra;
        };
        let cue = &mut self.cues[index];
        let error_ms = timestamp_ms - cue.time;
        cue.matched = Some(error_ms);
        match cue.slot {
            CalibrationSlot::Practice => CalibrationHit::Practice { beat: index + 1 },
            CalibrationSlot::Measured => CalibrationHit::Measured {
                beat: index - CAL_PRACTICE_BEATS + 1,
                error_ms,
            },
        }
    }

    /// Close a cue's window: an unconsumed cue becomes a miss without
    /// shifting any following beat assignment.
    fn close_window(&mut self, cue_index: usize) {
        if let Some(cue) = self.cues.get_mut(cue_index)
            && cue.matched.is_none()
        {
            cue.missed = true;
        }
    }

    /// Robust offset derivation: warm-up beats are excluded by construction
    /// (only measured cues contribute), obvious outliers are rejected with a
    /// documented median + scaled-MAD rule, and the estimate itself is the
    /// median of the retained errors so one bad tap cannot skew the result.
    fn outcome(&self) -> CalibrationOutcome {
        let errors: Vec<f64> = self
            .cues
            .iter()
            .skip(CAL_PRACTICE_BEATS)
            .filter_map(|cue| cue.matched)
            .collect();
        let missed = CAL_MEASURED_BEATS.saturating_sub(errors.len());
        let mut retained = errors.clone();
        let rejected = if errors.len() < 2 {
            0
        } else {
            let med = median(&errors);
            let mad = median(
                &errors
                    .iter()
                    .map(|error| (error - med).abs())
                    .collect::<Vec<_>>(),
            );
            let spread =
                (CAL_OUTLIER_SIGMA_SCALE * CAL_MAD_TO_SIGMA * mad).max(CAL_OUTLIER_FLOOR_MS);
            let before = retained.len();
            retained.retain(|error| (error - med).abs() <= spread);
            before - retained.len()
        };
        let offset = (!retained.is_empty()).then(|| median(&retained));
        let dispersion = if retained.len() < 2 {
            0.0
        } else {
            let med = median(&retained);
            CAL_MAD_TO_SIGMA
                * median(
                    &retained
                        .iter()
                        .map(|error| (error - med).abs())
                        .collect::<Vec<_>>(),
                )
        };
        let consistent = errors.len() >= CAL_MIN_VALID_HITS
            && retained.len() >= CAL_MIN_VALID_HITS
            && dispersion <= CAL_MAX_DISPERSION_MS;
        CalibrationOutcome {
            suggested_offset_ms: offset,
            valid: errors.len(),
            missed,
            rejected,
            extras: self.extras,
            consistent,
        }
    }
}

/// Even-length samples average the two middle values; odd lengths take the
/// middle value. Sorts by total order so NaN inputs cannot reorder silently.
fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    match sorted.len() {
        0 => 0.0,
        len if len % 2 == 0 => (sorted[len / 2 - 1] + sorted[len / 2]) / 2.0,
        len => sorted[len / 2],
    }
}

/// One scheduled calibration callback. The timeout handle is retained next to
/// its closure so cancellation can clear the browser timer before the closure
/// is dropped (issue 308): dropping a `Closure` while its timeout is still
/// pending leaves the browser holding freed WASM callback memory, which
/// surfaces later as recurring uncaught closure errors.
struct CalibrationTimer {
    handle: i32,
    _closure: Closure<dyn Fn()>,
}

/// Shared timer registry for one guided calibration attempt.
type CalibrationTimers = Rc<RefCell<Vec<CalibrationTimer>>>;

/// Cancel every pending calibration timeout, then release its closure. The
/// timeout is always cleared first, so no callback can ever be invoked after
/// its WASM closure has been dropped.
fn clear_calibration_timers(timers: &CalibrationTimers) {
    let pending = timers.borrow_mut().drain(..).collect::<Vec<_>>();
    if pending.is_empty() {
        return;
    }
    let window = web_sys::window();
    for timer in pending {
        if let Some(window) = window.as_ref() {
            window.clear_timeout_with_handle(timer.handle);
        }
        drop(timer);
    }
}

/// Schedule one calibration timer. Timers are retained until the next
/// attempt, guard themselves with the session epoch, and only ever close cue
/// windows or refresh progress labels - a hit's measurement always comes from
/// its own timestamp compared against the audio-scheduled cue time.
#[allow(clippy::type_complexity)]
fn schedule_calibration_timer(
    timers: &CalibrationTimers,
    delay_ms: f64,
    task: impl Fn() + 'static,
) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let closure = Closure::wrap(Box::new(task) as Box<dyn Fn()>);
    let Ok(handle) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        closure.as_ref().unchecked_ref::<Function>(),
        delay_ms.max(0.0).round() as i32,
    ) else {
        return;
    };
    timers.borrow_mut().push(CalibrationTimer {
        handle,
        _closure: closure,
    });
}

#[cfg(test)]
mod calibration_tests {
    use super::*;

    /// A full session with cues 750 ms apart from an arbitrary base time.
    fn full_session() -> CalibrationSession {
        CalibrationSession::new(
            (0..CAL_PRACTICE_BEATS + CAL_MEASURED_BEATS)
                .map(|index| 10_000.0 + index as f64 * CAL_BEAT_MS)
                .collect(),
        )
    }

    /// Strike the cue at `cue_index` with the given signed error.
    fn strike(session: &mut CalibrationSession, cue_index: usize, error: f64) -> CalibrationHit {
        let cue_time = session.cues[cue_index].time;
        session.record(cue_time + error)
    }

    fn measured_hits(offsets: &[f64]) -> CalibrationSession {
        let mut session = full_session();
        for (measured, offset) in offsets.iter().enumerate() {
            strike(&mut session, CAL_PRACTICE_BEATS + measured, *offset);
        }
        session
    }

    #[test]
    fn perfect_hits_match_each_cue_in_order() {
        let session = measured_hits(&[0.0; CAL_MEASURED_BEATS]);
        for measured in 0..CAL_MEASURED_BEATS {
            assert!(
                session.cues[CAL_PRACTICE_BEATS + measured]
                    .matched
                    .is_some()
            );
        }
        let outcome = session.outcome();
        assert_eq!(outcome.suggested_offset_ms, Some(0.0));
        assert_eq!(outcome.valid, CAL_MEASURED_BEATS);
        assert_eq!(outcome.missed, 0);
        assert_eq!(outcome.rejected, 0);
        assert!(outcome.consistent);
    }

    #[test]
    fn consistent_offset_keeps_its_sign() {
        let early = measured_hits(&[-60.0; CAL_MEASURED_BEATS]);
        assert_eq!(early.outcome().suggested_offset_ms, Some(-60.0));
        let late = measured_hits(&[45.0; CAL_MEASURED_BEATS]);
        assert_eq!(late.outcome().suggested_offset_ms, Some(45.0));
    }

    #[test]
    fn practice_beats_are_excluded_by_design() {
        let mut session = full_session();
        for practice in 0..CAL_PRACTICE_BEATS {
            assert!(matches!(
                strike(&mut session, practice, 250.0),
                CalibrationHit::Practice { .. }
            ));
        }
        let outcome = session.outcome();
        assert_eq!(outcome.suggested_offset_ms, None);
        assert_eq!(outcome.valid, 0);
        assert_eq!(outcome.missed, CAL_MEASURED_BEATS);
        assert!(!outcome.consistent);
        // A wild-but-in-window practice error can never leak into the
        // measured estimate.
        let mut session = measured_hits(&[20.0; CAL_MEASURED_BEATS]);
        for practice in 0..CAL_PRACTICE_BEATS {
            strike(&mut session, practice, 250.0);
        }
        assert_eq!(session.outcome().suggested_offset_ms, Some(20.0));
    }

    #[test]
    fn missed_beat_does_not_shift_following_assignments() {
        let mut session = full_session();
        // Measured beats 1 and 2 are struck; beat 3 is skipped; beat 4 is
        // struck with its own signed error.
        strike(&mut session, 2, 10.0);
        strike(&mut session, 3, 14.0);
        assert_eq!(
            strike(&mut session, 5, 22.0),
            CalibrationHit::Measured {
                beat: 4,
                error_ms: 22.0
            }
        );
        session.close_window(4);
        let outcome = session.outcome();
        assert_eq!(outcome.valid, 3);
        // Every unmatched measured beat is a miss once the attempt ends.
        assert_eq!(outcome.missed, CAL_MEASURED_BEATS - outcome.valid);
        assert_eq!(outcome.suggested_offset_ms, Some(14.0));
    }

    #[test]
    fn early_hits_before_the_first_window_are_extras() {
        let mut session = full_session();
        let before = session.cues[0].time - CAL_WINDOW_MS - 1.0;
        assert_eq!(session.record(before), CalibrationHit::Extra);
        assert_eq!(session.extras, 1);
        // The premature hit did not consume anything.
        assert_eq!(session.practice_hit_count(), 0);
    }

    #[test]
    fn duplicate_and_unrelated_hits_cannot_shift_mapping() {
        let mut session = full_session();
        assert!(matches!(
            strike(&mut session, 2, 5.0),
            CalibrationHit::Measured { .. }
        ));
        // A bounced duplicate inside the same window finds no open cue.
        assert_eq!(strike(&mut session, 2, 8.0), CalibrationHit::Extra);
        // The next strike still pairs with measured beat 2, not beat 3.
        assert_eq!(
            strike(&mut session, 3, 12.0),
            CalibrationHit::Measured {
                beat: 2,
                error_ms: 12.0
            }
        );
    }

    #[test]
    fn late_hit_beyond_the_window_is_extra() {
        let mut session = full_session();
        let late = session.cues[2].time + CAL_WINDOW_MS + 1.0;
        assert_eq!(session.record(late), CalibrationHit::Extra);
    }

    #[test]
    fn nearest_eligible_cue_wins_rather_than_zipping() {
        // Compressed cues with overlapping windows: a hit between two open
        // cues must pair with the nearest one, ties to the earliest.
        let mut session = CalibrationSession::new(vec![1_000.0, 1_100.0, 1_200.0, 1_300.0]);
        assert_eq!(
            session.record(1_150.0),
            CalibrationHit::Practice { beat: 2 }
        );
        assert!(session.cues[0].matched.is_none());
        assert!(session.cues[1].matched.is_some());
    }

    #[test]
    fn closing_a_window_keeps_the_counter_honest() {
        let mut session = measured_hits(&[10.0, 12.0]);
        assert_eq!(session.measured_windows_closed(), 2);
        session.close_window(4);
        session.close_window(5);
        assert_eq!(session.measured_windows_closed(), 4);
        assert_eq!(session.outcome().missed, CAL_MEASURED_BEATS - 2);
    }

    // Issue 286: the visible measurement sequence is exactly 1 through 10 in
    // order, one ordinal per audio-scheduled measured cue, with no skipped,
    // premature or repeated ordinal. Hits and closed windows never move it.
    #[test]
    fn measured_cue_ordinals_present_one_through_ten() {
        let ordinals: Vec<usize> = (CAL_PRACTICE_BEATS..CAL_PRACTICE_BEATS + CAL_MEASURED_BEATS)
            .map(measured_cue_ordinal)
            .collect();
        assert_eq!(ordinals, (1..=CAL_MEASURED_BEATS).collect::<Vec<usize>>());
    }

    #[test]
    fn outlier_rejection_is_documented_and_bounded() {
        // Seven clean taps plus one obvious accidental that still lands
        // inside the matching window.
        let mut offsets = vec![0.0; 7];
        offsets.push(250.0);
        let outcome = measured_hits(&offsets).outcome();
        assert_eq!(outcome.rejected, 1);
        assert_eq!(outcome.suggested_offset_ms, Some(0.0));
        assert!(outcome.consistent);
        // The floor keeps an unusually tight run from rejecting itself.
        let tight = measured_hits(&[10.0; CAL_MEASURED_BEATS]).outcome();
        assert_eq!(tight.rejected, 0);
        assert!(tight.consistent);
    }

    #[test]
    fn too_few_usable_beats_cannot_save_a_value() {
        let outcome = measured_hits(&[10.0; CAL_MIN_VALID_HITS - 1]).outcome();
        assert_eq!(outcome.valid, CAL_MIN_VALID_HITS - 1);
        assert!(!outcome.consistent);
        // Jitter beyond the dispersion gate is also rejected as a whole.
        let offsets: Vec<f64> = (0..CAL_MEASURED_BEATS)
            .map(|index| if index % 2 == 0 { -80.0 } else { 80.0 })
            .collect();
        let outcome = measured_hits(&offsets).outcome();
        assert!(!outcome.consistent);
        assert!(outcome.suggested_offset_ms.is_some());
    }

    #[test]
    fn median_handles_odd_and_even_samples() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(median(&[]), 0.0);
    }
}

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

/// #362: the focused-repetition trial's user-facing state.
#[derive(Clone, PartialEq)]
enum TrialPrompt {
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
    fn range(&self) -> BarRange {
        match self {
            Self::Practising { range, .. }
            | Self::NotComparable { range, .. }
            | Self::Competent { range, .. }
            | Self::Reassessed { range, .. } => *range,
        }
    }
}
// Runtime state of the bridge's session-only diagnostic switches, seeded
// once on mount; camelCase matches the bridge's `diagnosticsSnapshot()` keys.
#[derive(Debug, Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct DiagnosticsSnapshot {
    reference_overlay: bool,
    visual_feedback: bool,
    metronome_visual: bool,
    metronome_pulses: bool,
    state_tick: bool,
    auto_scroll: bool,
    #[serde(default)]
    highway_disabled: bool,
    perf_counters: bool,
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

/// A named local player (issue 391). The id is stable across renames so the
/// profile's stored data is never re-keyed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct PlayerProfile {
    id: String,
    name: String,
}

/// Registry returned by the bridge. `needsSelection` is true only when
/// multi-user mode is active with more than one player and no player has been
/// chosen for this launch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ProfileRegistry {
    multi_user: bool,
    profiles: Vec<PlayerProfile>,
    active_id: Option<String>,
    needs_selection: bool,
}

/// Which profile dialog the player chooser or Settings is showing.
#[derive(Debug, Clone, PartialEq)]
enum ProfilePrompt {
    Enable,
    Add,
    Rename(PlayerProfile),
    Delete(PlayerProfile),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Settings {
    mode: Option<AppMode>,
    bpm: Option<f64>,
    count_in_bars: Option<u8>,
    subdivision: Option<u8>,
    timbre: Option<String>,
    metronome: Option<bool>,
    click_volume: Option<f64>,
    snare_volume: Option<f64>,
    snare_muted: Option<bool>,
    snare_reference_mode: Option<String>,
    loops: Option<u8>,
    repeat_bar_until_good: Option<bool>,
    repeat_tolerance: Option<RepeatTolerance>,
    selection_start_bar: Option<usize>,
    selection_end_bar: Option<usize>,
    selected_bars: Option<Vec<usize>>,
    latency_ms: Option<f64>,
    on_time_ms: Option<f64>,
    excellent_ms: Option<f64>,
    snare_note: Option<u8>,
    snare_channel: Option<u8>,
    midi_bindings: Option<Vec<MidiBinding>>,
    last_import_hash: Option<String>,
    auto_show_statistics: Option<bool>,
    adaptive: Option<AdaptiveSettings>,
    selected_track: Option<usize>,
    learning_path: Option<String>,
    active_pathway: Option<String>,
    /// Adaptive precision projection state (issue 209), schema-versioned in
    /// `rudiment_core::precision`. Absent/invalid/legacy data falls back to
    /// the cold-start default.
    precision: Option<PrecisionState>,
    /// Learner opt-out for adaptive observation/diagnosis (#361). Absent means
    /// the proposed practice default (enabled).
    diagnosis_enabled: Option<bool>,
    /// Persisted dismissal key for unchanged diagnosis evidence (#361), so a
    /// dismissed prompt does not return after a reload.
    diagnosis_dismissed: Option<String>,
}

/// A stored settings record read field by field. `rejected` names the fields
/// that could not be interpreted; `recovered` counts the fields that could, so
/// the caller can tell an empty record from an unreadable one.
struct RecoveredSettings {
    settings: Settings,
    rejected: Vec<String>,
    recovered: usize,
}

/// Convert a value read from IndexedDB into plain JSON. `JSON.stringify` drops
/// `undefined` members, which is exactly how the settings record is written.
fn settings_json(value: &JsValue) -> Result<serde_json::Value, String> {
    let text = js_sys::JSON::stringify(value)
        .ok()
        .and_then(|text| text.as_string())
        .ok_or_else(|| "the saved record is not valid JSON".to_string())?;
    serde_json::from_str(&text)
        .map_err(|error| format!("the saved record is not valid JSON: {error}"))
}

/// Read a stored settings object field by field. A single malformed field
/// (for example a precision state from another schema) must not discard the
/// valid fields beside it: that is how a stored 111 BPM used to reload as the
/// 60 BPM default and then get overwritten by autosave.
fn recover_settings(value: &serde_json::Value) -> Option<RecoveredSettings> {
    let object = value.as_object()?;
    let mut recovered = RecoveredSettings {
        settings: Settings::default(),
        rejected: Vec::new(),
        recovered: 0,
    };
    macro_rules! field {
        ($key:literal, $member:ident, $ty:ty) => {
            match object.get($key) {
                None | Some(serde_json::Value::Null) => {}
                Some(raw) => match serde_json::from_value::<$ty>(raw.clone()) {
                    Ok(parsed) => {
                        recovered.settings.$member = Some(parsed);
                        recovered.recovered += 1;
                    }
                    Err(_) => recovered.rejected.push($key.to_string()),
                },
            }
        };
    }
    field!("mode", mode, AppMode);
    field!("bpm", bpm, f64);
    field!("countInBars", count_in_bars, u8);
    field!("subdivision", subdivision, u8);
    field!("timbre", timbre, String);
    field!("metronome", metronome, bool);
    field!("clickVolume", click_volume, f64);
    field!("snareVolume", snare_volume, f64);
    field!("snareMuted", snare_muted, bool);
    field!("snareReferenceMode", snare_reference_mode, String);
    field!("loops", loops, u8);
    field!("repeatBarUntilGood", repeat_bar_until_good, bool);
    field!("repeatTolerance", repeat_tolerance, RepeatTolerance);
    field!("selectionStartBar", selection_start_bar, usize);
    field!("selectionEndBar", selection_end_bar, usize);
    field!("selectedBars", selected_bars, Vec<usize>);
    field!("latencyMs", latency_ms, f64);
    field!("onTimeMs", on_time_ms, f64);
    field!("excellentMs", excellent_ms, f64);
    field!("snareNote", snare_note, u8);
    field!("snareChannel", snare_channel, u8);
    field!("midiBindings", midi_bindings, Vec<MidiBinding>);
    field!("lastImportHash", last_import_hash, String);
    field!("autoShowStatistics", auto_show_statistics, bool);
    field!("adaptive", adaptive, AdaptiveSettings);
    field!("selectedTrack", selected_track, usize);
    field!("learningPath", learning_path, String);
    field!("activePathway", active_pathway, String);
    field!("precision", precision, PrecisionState);
    field!("diagnosisEnabled", diagnosis_enabled, bool);
    field!("diagnosisDismissed", diagnosis_dismissed, String);
    Some(recovered)
}

#[derive(Debug, Clone, PartialEq)]
struct AdaptiveStatus {
    phase: AdaptivePhase,
    bpm: f64,
    bars: Vec<usize>,
    explanation: String,
    /// Accuracy of the just-completed attempt, reported only for
    /// whole-selection attempts so bar and full-piece figures stay apart.
    attempt_accuracy: Option<f64>,
    /// Tempo the just-completed attempt was performed at.
    attempt_bpm: f64,
    /// Comparable improvement in percentage points versus the previous
    /// full-piece attempt at the same tempo, when meaningful.
    improvement_points: Option<f64>,
    /// Accuracy of the diagnostic baseline when the decision concludes a
    /// diagnostic attempt (issue 241); the announcement pairs it with the
    /// attempt accuracy so both comparable original-tempo scores show.
    baseline_accuracy: Option<f64>,
}

impl AdaptiveStatus {
    fn from_decision(decision: &AdaptiveDecision) -> Self {
        Self {
            phase: decision.phase,
            bpm: decision.bpm,
            bars: decision.bars.clone(),
            explanation: decision.explanation.clone(),
            attempt_accuracy: decision.attempt_accuracy,
            attempt_bpm: decision.attempt_bpm,
            improvement_points: decision.improvement_points,
            baseline_accuracy: decision.baseline_accuracy,
        }
    }

    /// The coach announcement for this decision: the learning policy's own
    /// reason text, never an internal phase name. A focused-bar decision says
    /// so in learner terms, and the upcoming tempo is appended only when the
    /// reason does not already state it.
    fn reason(&self) -> String {
        let mut reason = match self.phase {
            AdaptivePhase::BarPractice => format!("Focused bars \u{2014} {}", self.explanation),
            _ => self.explanation.clone(),
        };
        if !reason.contains("BPM") {
            reason.push_str(&format!(" \u{00b7} {} BPM", splash_bpm(self.bpm)));
        }
        reason
    }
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

/// Whole-number BPM formatting for the announcement: "80" or "77.5".
fn splash_bpm(value: f64) -> String {
    if (value - value.round()).abs() < 0.05 {
        format!("{:.0}", value.round())
    } else {
        format!("{value:.1}")
    }
}

impl AdaptiveSplash {
    /// The factual detail shared by every announcement: the completed
    /// whole-selection attempt's accuracy at its tempo plus a comparable
    /// improvement when one exists — factual data only, no praise.
    fn detail_from_status(status: &AdaptiveStatus) -> String {
        let Some(accuracy) = status.attempt_accuracy else {
            return String::new();
        };
        // Issue 241: a diagnostic result reports the two comparable
        // original-tempo scores beside each other with the signed
        // percentage-point change — factual even when performance has not
        // improved, so nothing improvement-shaped is claimed for an equal
        // or worse result.
        if let Some(baseline) = status.baseline_accuracy {
            let signed = status
                .improvement_points
                .map(|delta| format!(" ({delta:+.0} pp)"))
                .unwrap_or_default();
            return format!(
                "Baseline {:.0}% \u{2192} {:.0}% at {} BPM{signed}",
                baseline,
                accuracy,
                splash_bpm(status.attempt_bpm)
            );
        }
        let mut detail = format!(
            "{:.0}% accuracy at {} BPM",
            accuracy,
            splash_bpm(status.attempt_bpm)
        );
        if let Some(delta) = status.improvement_points {
            detail.push_str(&format!(" ({delta:+.0} pp)"));
        }
        detail
    }

    /// Build the announcement from the decision the controller returned for
    /// a completed attempt: "Bar practice · 72 BPM" over
    /// "65% accuracy at 80 BPM (+4 pp)" for whole-selection attempts, or the
    /// factual explanation for guided bar attempts, which keeps bar and
    /// full-piece scopes distinct.
    fn from_status(status: &AdaptiveStatus) -> Self {
        Self {
            heading: status.reason(),
            detail: Self::detail_from_status(status),
        }
    }

    /// The entry announcement (issue 230) shown during the count-in that
    /// precedes the first attempt of a bar-practice episode: it names the
    /// upcoming remedial bars in the displayed numbering so the learner knows
    /// what will be repeated before the count-in starts, with the completed
    /// attempt's factual detail underneath.
    fn bar_practice_entry(status: &AdaptiveStatus) -> Self {
        let accuracy = Self::detail_from_status(status);
        let bars = displayed_bar_list(&status.bars);
        Self {
            heading: status.reason(),
            detail: if accuracy.is_empty() {
                bars
            } else {
                format!("{bars} \u{00b7} {accuracy}")
            },
        }
    }

    /// The diagnostic-transition announcement (issue 241): the clear
    /// progress-check phrasing with the original target tempo, shown during
    /// the configured count-in before the full-piece attempt. No
    /// confirmation is required; the completed consolidation run's factual
    /// detail stays underneath.
    fn diagnostic_entry(status: &AdaptiveStatus) -> Self {
        let accuracy = Self::detail_from_status(status);
        let target = format!("Target tempo check \u{00b7} {} BPM", splash_bpm(status.bpm));
        Self {
            heading: status.reason(),
            detail: if accuracy.is_empty() {
                target
            } else {
                format!("{target} \u{00b7} {accuracy}")
            },
        }
    }

    /// Issue 284: the pathway advancement announcement, in the same
    /// short-heading-plus-detail presentation as the adaptive phase
    /// transitions. The destination is the actually selected next step.
    fn path_advance(next_title: &str) -> Self {
        Self {
            heading: "Congratulations \u{2014} three stars!".into(),
            detail: format!("Moving on to {next_title}."),
        }
    }

    /// Issue 284: the distinct pathway-completion announcement for the final
    /// step's three-star result. It never implies another exercise or another
    /// path is starting.
    fn path_complete(path_title: &str) -> Self {
        Self {
            heading: "Congratulations \u{2014} three stars!".into(),
            detail: format!("{path_title} complete \u{2014} every step earned."),
        }
    }
}

/// URL-gated Coach explanation preview (`?coach-preview=<Code>`).
///
/// Diagnostic only, in the spirit of the existing `?playhead-debug=1`
/// channel: the requested code is fed through the real learning policy and
/// the resulting decision is rendered by the ordinary status/splash views. It
/// never mutates practice state or saved settings, and is dormant without the
/// parameter.
fn coach_preview_code() -> Option<ExplanationCode> {
    let search = web_sys::window()?.location().search().ok()?;
    let query = search.strip_prefix('?').unwrap_or(&search);
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        (key == "coach-preview")
            .then(|| ExplanationCode::from_name(value))
            .flatten()
    })
}

fn preview_conditions(
    bpm: f64,
    metronome: MetronomeSupport,
    tolerance_ms: f64,
) -> PracticeConditions {
    PracticeConditions::new(bpm, metronome, tolerance_ms, 100.0)
}

fn preview_observation(
    attempt: u64,
    conditions: PracticeConditions,
    perfect: usize,
    expected: usize,
) -> AttemptObservation {
    let mut observation = AttemptObservation::new(attempt, "coach-preview", vec![0], conditions);
    observation.canonical = CanonicalAttemptResult {
        expected,
        perfect,
        ..CanonicalAttemptResult::default()
    };
    observation
}

/// A state whose evidence window is exactly the supplied samples, so each
/// preview scenario is deterministic and independent of scoring replay.
fn preview_state(conditions: PracticeConditions, samples: &[(f64, bool, usize)]) -> LearningState {
    let mut state = LearningState::new(8);
    for (index, (accuracy_pct, clean, bar_failures)) in samples.iter().enumerate() {
        state.evidence_mut().push(EvidenceSample {
            attempt: index as u64 + 1,
            accuracy_pct: *accuracy_pct,
            clean: *clean,
            bar_failures: *bar_failures,
            conditions,
        });
    }
    state
}

/// Run one deterministic scenario through the real adaptive policy. The
/// match is exhaustive: a new [`ExplanationCode`] variant fails compilation
/// until it has a scenario here.
fn coach_preview_decision(code: ExplanationCode) -> Option<LearningDecision> {
    // Scenarios other than Familiarising start after familiarisation so they
    // reach the assessed branches; their evidence is supplied directly.
    let config = LearningPolicyConfig {
        familiarisation_attempts: 0,
        ..LearningPolicyConfig::default()
    }
    .validated()
    .ok()?;
    let off = preview_conditions(60.0, MetronomeSupport::Off, 60.0);
    let click = preview_conditions(60.0, MetronomeSupport::Click, 60.0);
    let observation = preview_observation(1, off, 4, 4);
    let decide = |state: &LearningState, observation: &AttemptObservation, config| {
        AdaptiveLearningPolicy.decide(state, observation, config, PrecisionAuthority::PolicyOwned)
    };
    let decision = match code {
        ExplanationCode::Familiarising => {
            let config = LearningPolicyConfig {
                familiarisation_attempts: 3,
                ..config
            };
            decide(
                &LearningState::new(config.evidence_capacity),
                &observation,
                &config,
            )
        }
        ExplanationCode::ConditionBoundaryHold => {
            let mut state = LearningState::new(config.evidence_capacity);
            let changed = preview_observation(
                2,
                preview_conditions(65.0, MetronomeSupport::Off, 60.0),
                4,
                4,
            );
            state.record(&observation, 0);
            state.record(&changed, 0);
            decide(&state, &changed, &config)
        }
        ExplanationCode::EvidenceInsufficient => {
            let config = LearningPolicyConfig {
                familiarisation_attempts: 0,
                ..config
            };
            decide(
                &LearningState::new(config.evidence_capacity),
                &observation,
                &config,
            )
        }
        ExplanationCode::SupportRemoved => {
            let state = preview_state(click, &[(100.0, true, 0); 3]);
            decide(&state, &preview_observation(4, click, 4, 4), &config)
        }
        ExplanationCode::TempoAdvanced => {
            let state = preview_state(off, &[(100.0, true, 0); 3]);
            decide(&state, &observation, &config)
        }
        ExplanationCode::MasteryUnderConditions | ExplanationCode::Complete => {
            let top = preview_conditions(200.0, MetronomeSupport::Off, 60.0);
            let mut state = preview_state(top, &[(100.0, true, 0); 3]);
            if code == ExplanationCode::Complete {
                state.record_mastery(top, 100.0, 4);
            }
            decide(&state, &preview_observation(4, top, 4, 4), &config)
        }
        ExplanationCode::SustainedSuccess | ExplanationCode::PrecisionAdjusted => {
            // Two sustained successes are not yet enough for acceptance, so
            // the decision reaches the precision branch. With adaptation off
            // it holds (SustainedSuccess); with it on it tightens the window.
            let config = LearningPolicyConfig {
                sustained_attempts: 2,
                precision: PrecisionPolicyConfig {
                    adapt_on_success: code == ExplanationCode::PrecisionAdjusted,
                    ..config.precision
                },
                ..config
            };
            let state = preview_state(off, &[(100.0, true, 0); 2]);
            decide(&state, &observation, &config)
        }
        ExplanationCode::SupportAdded => {
            let state = preview_state(off, &[(50.0, true, 1); 3]);
            decide(&state, &observation, &config)
        }
        ExplanationCode::TempoReduced | ExplanationCode::PolicyHold => {
            let bpm = if code == ExplanationCode::PolicyHold {
                config.tempo.min_bpm
            } else {
                60.0
            };
            let conditions = preview_conditions(bpm, MetronomeSupport::Click, 60.0);
            let config = LearningPolicyConfig {
                precision: PrecisionPolicyConfig {
                    adapt_on_difficulty: false,
                    ..config.precision
                },
                ..config
            };
            let state = preview_state(conditions, &[(50.0, true, 1); 3]);
            decide(&state, &preview_observation(4, conditions, 4, 4), &config)
        }
    };
    (decision.explanation.code == code).then_some(decision)
}

/// Preview status built from the real decision, using the same presentation
/// mapping as a live Coach session.
fn coach_preview_status(code: ExplanationCode) -> Option<AdaptiveStatus> {
    let decision = coach_preview_decision(code)?;
    // Never substitute a different decision: PrecisionAdjusted and
    // SustainedSuccess share reason text, so a silent code drift would be
    // invisible to the rendered-text browser assertions.
    if decision.explanation.code != code {
        return None;
    }
    let bpm = match decision.tempo {
        TempoRequest::Set(bpm) => bpm,
        TempoRequest::Hold => 60.0,
    };
    let phase = phase_for_decision(
        decision.intent,
        decision.scope,
        AdaptivePhase::Assessment,
        60.0,
        bpm,
    );
    let bars = match decision.scope {
        PracticeScope::Section(range) => range.bars().collect(),
        PracticeScope::FullSelection => Vec::new(),
    };
    Some(AdaptiveStatus {
        phase,
        bpm,
        bars,
        explanation: decision.explanation.summary.clone(),
        attempt_accuracy: None,
        attempt_bpm: 60.0,
        improvement_points: None,
        baseline_accuracy: None,
    })
}

/// Displayed (1-based) description of the announced bars: "bar 3" for a
/// single bar, "bars 3–5" for a consecutive span and "bars 1, 3–5" for a
/// mix of single bars and spans, always in ascending order.
fn displayed_bar_list(bars: &[usize]) -> String {
    let mut sorted = bars.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for &bar in &sorted {
        match spans.last_mut() {
            Some((_, end)) if *end + 1 == bar => *end = bar,
            _ => spans.push((bar, bar)),
        }
    }
    let parts: Vec<String> = spans
        .iter()
        .map(|(start, end)| {
            if start == end {
                format!("{}", start + 1)
            } else {
                format!("{}\u{2013}{}", start + 1, end + 1)
            }
        })
        .collect();
    let noun = if sorted.len() == 1 { "bar" } else { "bars" };
    format!("{noun} {}", parts.join(", "))
}

/// Count-in bars for an automatic adaptive attempt transition.
///
/// Every full-sheet assessment attempt begins with the configured count-in at
/// the upcoming attempt's tempo — the initial attempt, same-tempo repeats,
/// tempo changes and the return from single-bar practice (issue 131). A tempo
/// change decided during single-bar practice also starts the next remedial
/// bar with the configured count-in at the new tempo so the player can
/// establish it before the next notes arrive (issue 194); when such a change
/// coincides with entry into remediation or another transition that already
/// requires a count-in, that one count-in serves both (issue 193). Entering
/// remediation after a completed full-piece attempt at an unchanged BPM —
/// the reduction was clamped to the supported floor or the floor switch
/// replaced it, so the decision reports a plain repeat — still counts in once
/// before the first remedial bar (issue 230). Only
/// unchanged-tempo repetitions within remediation continue seamlessly without
/// a count-in so focused repetitions remain continuous.
///
/// `previous_phase` is the controller phase the completed attempt was
/// performed in, captured before the controller observed it: it distinguishes
/// a genuine entry into remediation from any full-piece phase from repeats
/// inside remediation.
fn adaptive_count_in_bars(
    decision: &AdaptiveDecision,
    previous_phase: AdaptivePhase,
    configured_bars: u8,
) -> u8 {
    match decision.phase {
        AdaptivePhase::Assessment
        | AdaptivePhase::Reassessment
        | AdaptivePhase::Consolidation
        | AdaptivePhase::Acceleration
        | AdaptivePhase::Deceleration
        | AdaptivePhase::Diagnostic => configured_bars,
        AdaptivePhase::BarPractice => match decision.action {
            // Only these actions imply an actual tempo change: both the
            // clamped reductions and unchanged repeats use `Repeat`, and
            // passing a bar never raises the tempo.
            AdaptiveAction::IncreaseTempo | AdaptiveAction::ReduceTempo => configured_bars,
            // A genuine entry into remediation after a full-piece attempt
            // keeps the tempo but still prepares the player for the first
            // remedial bar with the one count-in (issues 193 and 230).
            AdaptiveAction::Repeat if previous_phase != AdaptivePhase::BarPractice => {
                configured_bars
            }
            // A one-bar section entered from a full-piece attempt is a scope
            // change, not a continuation of guided practice: it maps to
            // `AdvanceBar`, but it still prepares the first remedial bar with
            // the one count-in. Inside bar practice the same action is a
            // seamless handoff to the next bar.
            AdaptiveAction::AdvanceBar if previous_phase != AdaptivePhase::BarPractice => {
                configured_bars
            }
            AdaptiveAction::Start
            | AdaptiveAction::Repeat
            | AdaptiveAction::AdvanceBar
            | AdaptiveAction::BeginConsolidation
            | AdaptiveAction::BeginReassessment
            | AdaptiveAction::BeginDiagnostic => 0,
        },
        AdaptivePhase::Inactive => 0,
    }
}

/// Whether the running seamless placeholder already is the attempt a learning
/// decision asks for.
///
/// A run's bars, tempo and metronome click are fixed when it launches, so any
/// difference between the decision and the running attempt invalidates it.
/// A metronome-only decision is included deliberately: keeping the placeholder
/// would silently drop the support change the learner was supposed to hear.
#[derive(Debug, Clone, Copy, Default)]
struct PlaceholderChanges {
    metronome: bool,
    precision: bool,
}

fn placeholder_matches_decision(
    count_bars: u8,
    filler_active: bool,
    changes: PlaceholderChanges,
    decided_bpm: f64,
    running_bpm: f64,
    decided_bars: &[usize],
    running_bars: &[usize],
) -> bool {
    count_bars == 0
        && !filler_active
        && !changes.metronome
        && !changes.precision
        && (decided_bpm - running_bpm).abs() < 0.000_001
        && decided_bars == running_bars
}

/// The execution-relevant result of one learning decision. The adaptive
/// advance applies the scope and tempo through the existing practice
/// execution and the metronome request through the bridge-backed signals.
struct AdaptiveStep {
    decision: AdaptiveDecision,
    metronome: MetronomeRequest,
    precision: PrecisionCommand,
}

/// Adaptive-mode integration of the composable learning policy.
///
/// This is the runtime boundary the architecture reserves for the
/// application: it assembles an [`AttemptObservation`] from authoritative
/// scoring evidence and the actual attempt conditions, feeds
/// [`LearningSession<AdaptiveLearningPolicy>`], and translates the returned
/// [`LearningDecision`] into the existing execution settings at the attempt
/// boundary. It never matches hits, scores, schedules audio or owns the
/// transport clock. The learning policy owns the practice-only tolerance:
/// `PrecisionMechanism` only applies its safety bounds, context cap and
/// tempo-change hold, and the legacy tracker is no longer consulted here.
struct AdaptiveSession {
    learning: LearningSession<AdaptiveLearningPolicy>,
    precision: PrecisionMechanism,
    previous_attempt_bpm: Option<f64>,
    /// The user's active selection, in score order.
    selection: Vec<usize>,
    total_bars: usize,
    bar_beats: f64,
    exercise: String,
    content_hash: String,
    selected_track: usize,
    attempt: u64,
    phase: AdaptivePhase,
    current_bpm: f64,
    target_bpm: f64,
    scope: Vec<usize>,
    metronome: MetronomeSupport,
    last_attempt_accuracy: Option<f64>,
    last_attempt_bpm: f64,
    recent_full_accuracy: Option<(f64, f64)>,
    last_improvement: Option<f64>,
}

impl AdaptiveSession {
    fn new(
        settings: AdaptiveSettings,
        target_bpm: f64,
        original_bars: Vec<usize>,
        total_bars: usize,
        _expected_per_bar: Vec<usize>,
        bar_beats: f64,
    ) -> Self {
        let settings = settings.normalized();
        let target_bpm = target_bpm.max(1.0);
        let total_bars = total_bars.max(1);
        let mut selection = original_bars
            .into_iter()
            .filter(|bar| *bar < total_bars)
            .collect::<Vec<_>>();
        selection.sort_unstable();
        selection.dedup();
        if selection.is_empty() {
            selection = (0..total_bars).collect();
        }
        let min_bpm = settings.min_bpm.min(target_bpm);
        let max_bpm = settings.max_bpm.max(target_bpm);
        let config = LearningPolicyConfig {
            max_consecutive_reductions: settings.failures_before_slowdown,
            tempo: TempoPolicyConfig {
                start_bpm: target_bpm,
                min_bpm,
                max_bpm,
                step_bpm: settings.tempo_increase_bpm,
            },
            ..LearningPolicyConfig::default()
        };
        // The normalized settings keep the start tempo inside its range and
        // the default acceptance/precision parameters are valid, so this only
        // fails if the defaults themselves become invalid.
        let mut learning = LearningSession::new(AdaptiveLearningPolicy, config)
            .expect("adaptive settings must produce a valid learning configuration");
        // Coach 2/4 (#514): the adaptive session always cuts precision over to
        // the learning policy. There is no opt-in switch and no second owner:
        // after this point the legacy tracker may not move the tolerance.
        let cut_over = learning.cut_over_precision();
        debug_assert!(
            cut_over,
            "a new learning session starts with the legacy precision authority"
        );
        Self {
            learning,
            precision: PrecisionMechanism::default(),
            previous_attempt_bpm: None,
            scope: selection.clone(),
            selection,
            total_bars,
            bar_beats: bar_beats.max(0.000_001),
            exercise: String::new(),
            content_hash: String::new(),
            selected_track: 0,
            attempt: 0,
            phase: AdaptivePhase::Inactive,
            current_bpm: target_bpm,
            target_bpm,
            metronome: MetronomeSupport::Off,
            last_attempt_accuracy: None,
            last_attempt_bpm: target_bpm,
            recent_full_accuracy: None,
            last_improvement: None,
        }
    }

    /// Attach the material identity the observation records, so a track or
    /// material change cannot reuse mastery evidence from another piece.
    fn identify(&mut self, exercise: &str, content_hash: &str, selected_track: usize) {
        self.exercise = exercise.to_string();
        self.content_hash = content_hash.to_string();
        self.selected_track = selected_track;
    }

    fn phase(&self) -> AdaptivePhase {
        self.phase
    }

    /// Begin a fresh adaptive session with the full selection at the original
    /// tempo. The learning policy starts deciding from the first completed
    /// attempt; no decision is invented here beyond the launch itself.
    fn start(&mut self) -> AdaptiveDecision {
        self.phase = AdaptivePhase::Assessment;
        self.current_bpm = self.target_bpm;
        self.scope = self.selection.clone();
        self.attempt = 0;
        self.previous_attempt_bpm = None;
        self.last_attempt_accuracy = None;
        self.last_attempt_bpm = self.target_bpm;
        self.recent_full_accuracy = None;
        self.last_improvement = None;
        let bars = self.selection.clone();
        self.decision(
            AdaptiveAction::Start,
            self.target_bpm,
            bars,
            format!(
                "Coach ready at {} BPM: play the whole selection; the first decision follows your attempt.",
                splash_bpm(self.target_bpm)
            ),
        )
    }

    /// Consume one completed attempt and apply the learning decision to the
    /// next attempt's scope, tempo and metronome support.
    fn observe(
        &mut self,
        attempt: &AdaptiveAttempt,
        conditions: PracticeConditions,
    ) -> AdaptiveStep {
        self.attempt += 1;
        self.last_attempt_bpm = conditions.bpm;
        self.last_attempt_accuracy = None;
        self.last_improvement = None;
        let performed = attempt.performed_bars.clone();
        let full_scope = performed.len() == self.selection.len()
            && self.selection.iter().all(|bar| performed.contains(bar));
        let observation = self.observation(&attempt.summary, &performed, conditions);
        if full_scope {
            let accuracy = observation.canonical.accuracy_pct();
            self.last_attempt_accuracy = Some(accuracy);
            self.last_improvement =
                self.recent_full_accuracy
                    .and_then(|(recent_accuracy, recent_bpm)| {
                        if (recent_bpm - conditions.bpm).abs() <= 0.000_001 {
                            let delta = accuracy - recent_accuracy;
                            (delta.round().abs() >= 1.0).then_some(delta)
                        } else {
                            None
                        }
                    });
            self.recent_full_accuracy = Some((accuracy, conditions.bpm));
        }

        let previous_phase = self.phase;
        let previous_bpm = conditions.bpm;
        let previous_scope = self.scope.clone();
        // A boundary that follows a tempo change is not comparable timing
        // evidence: the precision mechanism holds the prior tolerance.
        let tempo_changed = self
            .previous_attempt_bpm
            .is_some_and(|previous| (previous - conditions.bpm).abs() > 0.000_001);
        self.previous_attempt_bpm = Some(conditions.bpm);
        let (
            intent,
            requested_scope,
            tempo_request,
            metronome_request,
            precision_request,
            explanation,
        ) = match self.learning.observe(&observation) {
            Ok(decision) => (
                decision.intent,
                decision.scope,
                decision.tempo,
                decision.metronome,
                decision.precision,
                decision.explanation.summary,
            ),
            Err(_) => (
                PracticeIntent::Hold,
                PracticeScope::FullSelection,
                TempoRequest::Hold,
                MetronomeRequest::Hold,
                PrecisionRequest::Hold,
                "Holding the current practice conditions at this boundary.".to_string(),
            ),
        };
        // The policy is the only precision authority after cutover; the
        // mechanism applies its request within the safety bounds, the material
        // context cap and the tempo-change hold.
        let precision = self.learning.apply_precision(
            &self.precision,
            precision_request,
            conditions.practice_tolerance_ms,
            tempo_changed,
            conditions.context_cap_ms,
            AttemptQuality::from_canonical(observation.canonical),
        );

        let bpm = match tempo_request {
            TempoRequest::Hold => conditions.bpm,
            TempoRequest::Set(bpm) => bpm,
        };
        let bars = match requested_scope {
            PracticeScope::FullSelection => self.selection.clone(),
            PracticeScope::Section(range) => self.scoped_bars(range),
        };
        self.metronome = match metronome_request {
            MetronomeRequest::Hold => self.metronome,
            MetronomeRequest::Set(metronome) => metronome,
        };
        self.current_bpm = bpm;
        self.phase = phase_for_decision(intent, requested_scope, previous_phase, previous_bpm, bpm);
        self.scope = bars.clone();
        let action = action_for_decision(
            intent,
            requested_scope,
            previous_bpm,
            bpm,
            &bars,
            &previous_scope,
        );
        AdaptiveStep {
            decision: self.decision(action, bpm, bars, explanation),
            metronome: metronome_request,
            precision,
        }
    }

    fn observation(
        &self,
        summary: &SessionSummary,
        performed: &[usize],
        conditions: PracticeConditions,
    ) -> AttemptObservation {
        let mut observation = diagnosis_observation(
            self.attempt,
            &self.exercise,
            performed,
            conditions,
            self.bar_beats,
            summary,
        );
        observation.content_hash = self.content_hash.clone();
        observation.selected_track = self.selected_track;
        observation
    }

    fn scoped_bars(&self, range: BarRange) -> Vec<usize> {
        let selected = self
            .selection
            .iter()
            .copied()
            .filter(|bar| range.contains(*bar))
            .collect::<Vec<_>>();
        if !selected.is_empty() {
            return selected;
        }
        let within_material = range
            .bars()
            .filter(|bar| *bar < self.total_bars)
            .collect::<Vec<_>>();
        if within_material.is_empty() {
            self.selection.clone()
        } else {
            within_material
        }
    }

    fn decision(
        &self,
        action: AdaptiveAction,
        bpm: f64,
        bars: Vec<usize>,
        explanation: String,
    ) -> AdaptiveDecision {
        AdaptiveDecision {
            phase: self.phase,
            action,
            bpm,
            bars,
            explanation,
            attempt_accuracy: self.last_attempt_accuracy,
            attempt_bpm: self.last_attempt_bpm,
            improvement_points: self.last_improvement,
            baseline_accuracy: None,
        }
    }
}

/// Presentation phase for a learning decision. A section scope is the
/// established bar-practice presentation; full-selection intents keep the
/// existing phase vocabulary so count-in and announcement behaviour stay
/// unchanged.
fn phase_for_decision(
    intent: PracticeIntent,
    scope: PracticeScope,
    previous_phase: AdaptivePhase,
    previous_bpm: f64,
    bpm: f64,
) -> AdaptivePhase {
    if matches!(scope, PracticeScope::Section(_)) {
        return AdaptivePhase::BarPractice;
    }
    match intent {
        PracticeIntent::Familiarise | PracticeIntent::Repeat | PracticeIntent::Hold => {
            AdaptivePhase::Assessment
        }
        PracticeIntent::Consolidate => AdaptivePhase::Consolidation,
        PracticeIntent::Advance => AdaptivePhase::Acceleration,
        PracticeIntent::Revisit => {
            if bpm < previous_bpm - 0.000_001 {
                AdaptivePhase::Deceleration
            } else {
                AdaptivePhase::Assessment
            }
        }
        PracticeIntent::AddSupport | PracticeIntent::RemoveSupport => previous_phase,
        PracticeIntent::Complete => AdaptivePhase::Consolidation,
    }
}

/// Execution action for a learning decision, preserving the existing
/// count-in/continuity rules (a scope or tempo change restarts; an unchanged
/// single-bar repeat continues seamlessly).
fn action_for_decision(
    intent: PracticeIntent,
    scope: PracticeScope,
    previous_bpm: f64,
    bpm: f64,
    bars: &[usize],
    previous_bars: &[usize],
) -> AdaptiveAction {
    if bpm > previous_bpm + 0.000_001 {
        return AdaptiveAction::IncreaseTempo;
    }
    if bpm < previous_bpm - 0.000_001 {
        return AdaptiveAction::ReduceTempo;
    }
    match intent {
        PracticeIntent::Consolidate => AdaptiveAction::BeginConsolidation,
        PracticeIntent::Complete => AdaptiveAction::BeginReassessment,
        _ if matches!(scope, PracticeScope::Section(_)) => {
            if bars != previous_bars && bars.len() == 1 {
                AdaptiveAction::AdvanceBar
            } else {
                AdaptiveAction::Repeat
            }
        }
        _ => AdaptiveAction::Repeat,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct SavedMidiImport {
    hash: String,
    name: String,
    bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct ReferenceDrumNote {
    beat: f64,
    velocity: u8,
    instrument: Instrument,
    articulation: Articulation,
}

fn reference_drum_notes(
    expected: &[ScoringHit],
    start_beat: f64,
    end_beat: f64,
) -> Vec<ReferenceDrumNote> {
    let mut notes = expected
        .iter()
        .filter(|hit| hit.beat >= start_beat - 0.000_001 && hit.beat < end_beat - 0.000_001)
        .map(|hit| ReferenceDrumNote {
            beat: hit.beat,
            velocity: hit.velocity.max(1),
            instrument: hit.instrument,
            articulation: hit.articulation,
        })
        .collect::<Vec<_>>();
    notes.sort_by(|a, b| {
        a.beat
            .total_cmp(&b.beat)
            .then_with(|| (a.instrument as u8).cmp(&(b.instrument as u8)))
            .then_with(|| (a.articulation as u8).cmp(&(b.articulation as u8)))
    });
    notes.dedup_by(|later, earlier| {
        if (later.beat - earlier.beat).abs() < 0.000_001
            && later.instrument == earlier.instrument
            && later.articulation == earlier.articulation
        {
            earlier.velocity = earlier.velocity.max(later.velocity);
            true
        } else {
            false
        }
    });
    notes
}

fn default_midi_bindings() -> Vec<MidiBinding> {
    vec![
        MidiBinding {
            note: 36,
            channel: 10,
            instrument: Instrument::Kick,
            articulation: Articulation::Center,
        },
        MidiBinding {
            note: 38,
            channel: 10,
            instrument: Instrument::Snare,
            articulation: Articulation::Center,
        },
        MidiBinding {
            note: 42,
            channel: 10,
            instrument: Instrument::ClosedHat,
            articulation: Articulation::Closed,
        },
        MidiBinding {
            note: 46,
            channel: 10,
            instrument: Instrument::OpenHat,
            articulation: Articulation::Open,
        },
    ]
}

fn learned_articulation(instrument: Instrument) -> Articulation {
    match instrument {
        Instrument::Kick | Instrument::Snare => Articulation::Center,
        Instrument::ClosedHat | Instrument::PedalHat => Articulation::Closed,
        Instrument::OpenHat => Articulation::Open,
        _ => Articulation::Unspecified,
    }
}

fn instrument_label(instrument: Instrument) -> &'static str {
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

fn instrument_key(instrument: Instrument) -> &'static str {
    match instrument {
        Instrument::Kick => "kick",
        Instrument::Snare => "snare",
        Instrument::ClosedHat => "closed_hat",
        Instrument::OpenHat => "open_hat",
        Instrument::PedalHat => "pedal_hat",
        Instrument::Ride => "ride",
        Instrument::Crash => "crash",
        Instrument::Tom => "tom",
        Instrument::Tom1 => "tom1",
        Instrument::Tom2 => "tom2",
        Instrument::Tom3 => "tom3",
        Instrument::OtherPercussion => "other_percussion",
        Instrument::Unknown => "unknown",
    }
}

fn articulation_key(articulation: Articulation) -> &'static str {
    match articulation {
        Articulation::Unspecified => "unspecified",
        Articulation::Center => "center",
        Articulation::Rim => "rim",
        Articulation::Closed => "closed",
        Articulation::Open => "open",
        Articulation::Pedal => "pedal",
        Articulation::SnareWiresOn => "snare_wires_on",
        Articulation::SnareWiresOff => "snare_wires_off",
    }
}

/// Small, view-facing aggregates derived from a session's per-hit detail.
///
/// The statistics, recent-session and result views need only these values, so
/// they can be persisted next to the summary while the (much larger) observed
/// hits and full result list live in a separate IndexedDB store and are loaded
/// lazily for export. `None` on an older record means the aggregates are
/// derived from the inline detail when it is first read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionAggregates {
    perfect: usize,
    good: usize,
    early: usize,
    late: usize,
    mastery: bool,
    stars: u8,
}

impl SessionAggregates {
    fn from_summary(summary: &SessionSummary) -> Self {
        let (perfect, good, early, late) = timing_hit_counts(summary);
        Self {
            perfect,
            good,
            early,
            late,
            mastery: is_white_mastery(summary),
            stars: performance_rating(summary).stars,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionRecord {
    id: String,
    ended_at: String,
    exercise_id: String,
    exercise_title: String,
    #[serde(default)]
    exercise_hash: String,
    bpm: f64,
    input_mode: InputSource,
    scoring_version: String,
    tolerance_ms: f64,
    latency_ms: f64,
    summary: SessionSummary,
    #[serde(default)]
    observed: Vec<ObservedHit>,
    #[serde(default)]
    aggregates: Option<SessionAggregates>,
    #[serde(default)]
    schema_version: u8,
    #[serde(default)]
    mode: AppMode,
}

impl SessionRecord {
    /// View-facing aggregates, derived from the full summary when this record
    /// predates their persistence or still carries its per-hit detail.
    fn aggregates(&self) -> SessionAggregates {
        self.aggregates
            .unwrap_or_else(|| SessionAggregates::from_summary(&self.summary))
    }

    fn timing_counts(&self) -> (usize, usize, usize, usize) {
        let aggregates = self.aggregates();
        (
            aggregates.perfect,
            aggregates.good,
            aggregates.early,
            aggregates.late,
        )
    }

    fn stars(&self) -> u8 {
        self.aggregates().stars
    }

    fn mastery(&self) -> bool {
        self.aggregates().mastery
    }

    /// Freezes the aggregates before the per-hit detail is split out for
    /// storage, so a reloaded record renders exactly like the live one.
    fn with_aggregates(mut self) -> Self {
        if self.aggregates.is_none() {
            self.aggregates = Some(SessionAggregates::from_summary(&self.summary));
        }
        self
    }

    /// Keeps only what the history views read. Used when loading: a record
    /// written before detail was split out still has its results and observed
    /// hits inline in IndexedDB (so export is unaffected), but there is no
    /// reason to hold them in memory once the aggregates are known.
    fn into_compact(mut self) -> Self {
        if self.aggregates.is_none() {
            self.aggregates = Some(SessionAggregates::from_summary(&self.summary));
        }
        self.observed = Vec::new();
        self.summary.results = Vec::new();
        self
    }
}

/// One completed warm-up, persisted separately from ordinary exercise
/// history. Warm-ups are ephemeral generated exercises, so they never enter
/// the library, high scores or mastery records; this compact record keeps only
/// what the completion chart and its comparisons need.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WarmUpSessionRecord {
    id: String,
    ended_at: String,
    score: f64,
    bpm: f64,
    difficulty: String,
    exercise_ids: Vec<String>,
}

impl WarmUpSessionRecord {
    fn from_session(session: &SessionRecord, plan: &crate::warm_up::WarmUpPlan) -> Option<Self> {
        Some(Self {
            id: session.id.clone(),
            ended_at: session.ended_at.clone(),
            score: session.summary.score?,
            bpm: session.bpm,
            difficulty: plan.difficulty.clone(),
            exercise_ids: plan.exercise_ids.clone(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct MidiPort {
    id: String,
    name: String,
    manufacturer: String,
    state: String,
    connection: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct MidiEnvelope {
    kind: String,
    #[serde(default)]
    ports: Vec<MidiPort>,
    selected_id: Option<String>,
    permission: Option<String>,
    error: Option<String>,
    #[serde(rename = "type")]
    message_type: Option<String>,
    note: Option<u8>,
    velocity: Option<u8>,
    channel: Option<u8>,
    #[serde(default)]
    timestamp: Option<f64>,
    /// performance.now() taken by the bridge the moment the wrapper delivered
    /// the message; absent when an older bridge does not send it.
    #[serde(default)]
    receipt_ms: Option<f64>,
    /// WebMidi.js wrapper version reported by the bridge's state message.
    #[serde(default)]
    wrapper_version: Option<String>,
    #[serde(default)]
    raw_bytes: Vec<u8>,
    input_id: Option<String>,
    input_name: Option<String>,
    disconnected_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SavedMidiProfile {
    id: String,
    #[serde(default)]
    bindings: Vec<MidiBinding>,
}

/// Bounded length of the recent-message ring that feeds the MIDI diagnostics
/// list, matching the previously published list length.
const DIAGNOSTICS_RING_LEN: usize = 12;
/// Lowest rate at which the visible MIDI diagnostics list is republished
/// while messages stream in, so a burst coalesces into few reactive sets.
const DIAGNOSTICS_MIN_PUBLISH_INTERVAL_MS: f64 = 100.0;

/// Delivery-policy outcome recorded after scoring handled a hit behind the
/// confirmed frontier: either it was recovered for an unconfirmed note or
/// quarantined. Diagnostics only: nothing here changes scoring.
#[derive(Clone, Copy)]
struct DeliveryNote {
    recovered: bool,
    event_ms: f64,
    watermark_ms: f64,
    instrument: &'static str,
}

/// One raw MIDI message retained for the MIDI diagnostics list. The sample is
/// stored structurally so a hidden diagnostics view can keep recent traffic in
/// a bounded non-reactive ring without formatting strings, publishing
/// reactively or mutating the DOM; lines are only formatted when a view
/// actually observes.
#[derive(Clone)]
struct DiagnosticSample {
    id: u64,
    /// The wrapper's own event timestamp, as delivered; `None` when the
    /// wrapper provided no timestamp at all.
    timestamp: Option<f64>,
    /// performance.now() taken by the bridge when the message arrived.
    receipt_ms: Option<f64>,
    message_type: String,
    channel: u8,
    note: u8,
    velocity: u8,
    raw: Vec<u8>,
    /// Set when the scorer recovered or quarantined this event behind the
    /// watermark (issue 376/416): the event time, watermark and instrument
    /// make the delivery measurable without treating it as a scoring failure.
    delivery: Option<DeliveryNote>,
}

/// A wrapper timestamp at least this far from the receipt performance clock
/// cannot be a performance-origin stamp for a live drum hit; it points at a
/// different time domain (for example an epoch-based native stamp) and must
/// be surfaced, not silently trusted by forensics.
const FOREIGN_STAMP_DOMAIN_MS: f64 = 60_000.0;
/// Receipt intervals at or below this mark one delivery burst: the wrapper
/// handed several buffered messages to the callback inside the same wake-up.
const DELIVERY_BURST_GAP_MS: f64 = 1.0;

/// Classification of a wrapper timestamp against the performance-clock
/// receipt time, used by the diagnostics audit only. Scoring keeps consuming
/// the wrapper stamp unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StampDomain {
    /// Stamp sits on the performance clock near its receipt time.
    InDomain,
    /// Stamp is far from the receipt clock: likely a foreign time domain.
    Foreign,
    /// Stamp was delivered but is not a finite number.
    NonFinite,
    /// The wrapper delivered no timestamp at all.
    Missing,
    /// No receipt time is available (bridge without `receiptMs`).
    Unknown,
}

fn wrapper_stamp_domain(stamp: Option<f64>, receipt: Option<f64>) -> StampDomain {
    let Some(stamp) = stamp else {
        return StampDomain::Missing;
    };
    if !stamp.is_finite() {
        return StampDomain::NonFinite;
    }
    let Some(receipt) = receipt else {
        return StampDomain::Unknown;
    };
    if (receipt - stamp).abs() > FOREIGN_STAMP_DOMAIN_MS {
        StampDomain::Foreign
    } else {
        StampDomain::InDomain
    }
}

/// Delivery delay implied by the wrapper stamp: receipt clock minus the
/// wrapper's own event time. `None` when either side is missing or the stamp
/// is not finite.
fn receipt_delay_ms(sample: &DiagnosticSample) -> Option<f64> {
    let stamp = sample.timestamp?;
    if !stamp.is_finite() {
        return None;
    }
    Some(sample.receipt_ms? - stamp)
}

impl DiagnosticSample {
    fn line(&self) -> String {
        let stamp = match self.timestamp {
            Some(stamp) => format!("{stamp:.3} ms"),
            None => "stamp missing".to_string(),
        };
        let mut line = format!(
            "{} · {} ch{} · note {} · velocity {} · raw {:?}",
            stamp, self.message_type, self.channel, self.note, self.velocity, self.raw
        );
        if let Some(delay) = receipt_delay_ms(self) {
            line.push_str(&format!(" · Δreceipt {delay:+.3} ms"));
            if wrapper_stamp_domain(self.timestamp, self.receipt_ms) == StampDomain::Foreign {
                line.push_str(" · ⚠ stamp-domain");
            }
        }
        if let Some(note) = self.delivery {
            if note.recovered {
                line.push_str(&format!(
                    " · recovered {} event {:.3} ms · watermark {:.3} ms",
                    note.instrument, note.event_ms, note.watermark_ms
                ));
            } else {
                line.push_str(&format!(
                    " · ⚠ quarantined {} event {:.3} ms · watermark {:.3} ms",
                    note.instrument, note.event_ms, note.watermark_ms
                ));
            }
        }
        line
    }
}

/// Ring-level audit of the recent wrapper stamps: monotonicity violations,
/// delivery bursts and the largest observed receipt delay. The audit only
/// describes the bounded recent window; it never changes scoring.
#[derive(Debug, Clone, Copy, PartialEq)]
struct StampAuditSummary {
    samples: usize,
    missing_stamps: usize,
    non_finite_stamps: usize,
    foreign_domain_stamps: usize,
    nonmonotonic_stamps: usize,
    burst_runs: usize,
    largest_burst: usize,
    max_receipt_delay_ms: Option<f64>,
    /// Hits recovered from late delivery in the same recent window.
    recovered: usize,
    /// Hits quarantined as late delivery in the same recent window.
    quarantined: usize,
}

impl StampAuditSummary {
    fn line(&self) -> String {
        let mut line = format!(
            "{} stamps · missing {} · non-finite {} · foreign-domain {} · nonmonotonic {} · bursts {}",
            self.samples,
            self.missing_stamps,
            self.non_finite_stamps,
            self.foreign_domain_stamps,
            self.nonmonotonic_stamps,
            self.burst_runs,
        );
        if self.burst_runs > 0 {
            line.push_str(&format!(" (max {})", self.largest_burst));
        }
        line.push_str(&match self.max_receipt_delay_ms {
            Some(delay) => format!(" · max Δreceipt {delay:+.3} ms"),
            None => " · max Δreceipt n/a".to_string(),
        });
        if self.recovered > 0 {
            line.push_str(&format!(" · recovered {}", self.recovered));
        }
        if self.quarantined > 0 {
            line.push_str(&format!(" · quarantined {}", self.quarantined));
        }
        line
    }
}

/// Count stamps that go backwards in arrival order. Equal stamps are allowed;
/// only a strictly earlier finite stamp than the previous finite one counts,
/// so missing and non-finite stamps do not create phantom violations.
fn nonmonotonic_stamp_count(samples: &[DiagnosticSample]) -> usize {
    let mut previous: Option<f64> = None;
    let mut violations = 0;
    for sample in samples {
        let Some(stamp) = sample.timestamp else {
            continue;
        };
        if !stamp.is_finite() {
            previous = None;
            continue;
        }
        if let Some(previous_stamp) = previous
            && stamp + 0.001 < previous_stamp
        {
            violations += 1;
        }
        previous = Some(stamp);
    }
    violations
}

/// Delivery bursts as (run count, largest run): a maximal run of consecutive
/// samples whose receipt times are at most `max_gap_ms` apart. A missing
/// receipt ends the current run.
fn delivery_burst_runs(samples: &[DiagnosticSample], max_gap_ms: f64) -> (usize, usize) {
    let mut runs = 0;
    let mut largest = 0;
    let mut run_length = 1usize;
    let mut run_open = false;
    for pair in samples.windows(2) {
        let (Some(previous), Some(current)) = (pair[0].receipt_ms, pair[1].receipt_ms) else {
            if run_open {
                largest = largest.max(run_length);
                run_open = false;
            }
            run_length = 1;
            continue;
        };
        if current - previous <= max_gap_ms && current >= previous {
            run_length += 1;
            if !run_open {
                runs += 1;
                run_open = true;
            }
        } else {
            if run_open {
                largest = largest.max(run_length);
                run_open = false;
            }
            run_length = 1;
        }
    }
    if run_open {
        largest = largest.max(run_length);
    }
    (runs, largest)
}

fn stamp_audit_summary(samples: &[DiagnosticSample]) -> StampAuditSummary {
    let mut missing = 0;
    let mut non_finite = 0;
    let mut foreign = 0;
    let mut max_delay: Option<f64> = None;
    let mut recovered = 0;
    let mut quarantined = 0;
    for sample in samples {
        if let Some(delivery) = sample.delivery {
            if delivery.recovered {
                recovered += 1;
            } else {
                quarantined += 1;
            }
        }
        match wrapper_stamp_domain(sample.timestamp, sample.receipt_ms) {
            StampDomain::Missing => missing += 1,
            StampDomain::NonFinite => non_finite += 1,
            StampDomain::Foreign => foreign += 1,
            StampDomain::InDomain | StampDomain::Unknown => {}
        }
        if let Some(delay) = receipt_delay_ms(sample) {
            max_delay = Some(max_delay.map_or(delay, |previous| previous.max(delay)));
        }
    }
    let (burst_runs, largest_burst) = delivery_burst_runs(samples, DELIVERY_BURST_GAP_MS);
    StampAuditSummary {
        samples: samples.len(),
        missing_stamps: missing,
        non_finite_stamps: non_finite,
        foreign_domain_stamps: foreign,
        nonmonotonic_stamps: nonmonotonic_stamp_count(samples),
        burst_runs,
        largest_burst,
        max_receipt_delay_ms: max_delay,
        recovered,
        quarantined,
    }
}

/// One rendered row of the visible diagnostics list, keyed by the stable
/// sample id so keyed rows are inserted and removed instead of re-rendered.
#[derive(Clone, PartialEq)]
struct DiagnosticEntry {
    id: u64,
    line: String,
}

/// Append a sample to the bounded non-reactive ring, assigning it a stable,
/// monotonically increasing key for the keyed visible list.
fn push_diagnostic_sample(
    ring: &mut VecDeque<DiagnosticSample>,
    next_id: &Cell<u64>,
    sample: DiagnosticSample,
) {
    let id = next_id.get();
    next_id.set(id + 1);
    ring.push_back(DiagnosticSample { id, ..sample });
    while ring.len() > DIAGNOSTICS_RING_LEN {
        ring.pop_front();
    }
}

/// The reactive diagnostics list, newest first, keyed by the stable sample id.
fn diagnostics_entries_from_ring(ring: &VecDeque<DiagnosticSample>) -> Vec<DiagnosticEntry> {
    ring.iter()
        .rev()
        .map(|sample| DiagnosticEntry {
            id: sample.id,
            line: sample.line(),
        })
        .collect()
}

/// Publish the ring into the visible diagnostics list at a bounded rate: an
/// immediate reactive set when the last publication is old enough, otherwise
/// one coalesced trailing flush for the whole burst. While no diagnostics view
/// observes, callers never reach this function, so no reactive publication
/// happens for hidden views.
fn publish_diagnostics(
    diagnostics: &RwSignal<Vec<DiagnosticEntry>>,
    stamp_audit: &RwSignal<Option<StampAuditSummary>>,
    ring: &RefCell<VecDeque<DiagnosticSample>>,
    last_publish_ms: &Cell<f64>,
    flush_pending: &Cell<bool>,
    flush: &Closure<dyn Fn()>,
) {
    let now = performance_now_ms();
    if now - last_publish_ms.get() >= DIAGNOSTICS_MIN_PUBLISH_INTERVAL_MS {
        last_publish_ms.set(now);
        publish_ring_snapshot(diagnostics, stamp_audit, &mut ring.borrow_mut());
        return;
    }
    if flush_pending.get() {
        return;
    }
    flush_pending.set(true);
    let delay = (DIAGNOSTICS_MIN_PUBLISH_INTERVAL_MS - (now - last_publish_ms.get())).max(0.0);
    if let Some(window) = web_sys::window() {
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            flush.as_ref().unchecked_ref::<Function>(),
            delay.round() as i32,
        );
    } else {
        // No window available: publish synchronously rather than losing the
        // burst. This path never runs in a browser.
        flush_pending.set(false);
        publish_ring_snapshot(diagnostics, stamp_audit, &mut ring.borrow_mut());
    }
}

/// Publish one ring snapshot: the keyed visible list and the stamp audit
/// summary derived from exactly the same samples, so the rendered audit line
/// can never describe a different window than the visible rows.
fn publish_ring_snapshot(
    diagnostics: &RwSignal<Vec<DiagnosticEntry>>,
    stamp_audit: &RwSignal<Option<StampAuditSummary>>,
    ring: &mut VecDeque<DiagnosticSample>,
) {
    diagnostics.set(diagnostics_entries_from_ring(&*ring));
    stamp_audit.set(Some(stamp_audit_summary(ring.make_contiguous())));
}

/// Diagnostics line combining the wrapper version recorded from the bridge's
/// state message with the recent stamp audit summary.
fn format_stamp_audit_line(
    wrapper_version: Option<&str>,
    summary: Option<StampAuditSummary>,
) -> String {
    let mut line = match wrapper_version {
        Some(version) => format!("WebMidi.js {version}"),
        None => "wrapper version unknown".to_string(),
    };
    line.push_str(&match summary {
        Some(summary) => format!(" · {}", summary.line()),
        None => " · stamp audit unavailable".to_string(),
    });
    line
}

fn performance_now_ms() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| performance.now())
        .unwrap_or(0.0)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct LiveJudgement {
    expected_id: Option<String>,
    #[serde(default)]
    iteration: Option<usize>,
    expected_beat: Option<f64>,
    actual_beat: Option<f64>,
    instrument: Instrument,
    judgement: Judgement,
    error_ms: f64,
    excellent: bool,
    note_score: f64,
    event_id: Option<String>,
    #[serde(default)]
    confirmed: bool,
}

/// Attempt-lifecycle boundaries that must discard the live timing trend
/// (issue 532): a trend never spans attempts, tempos, count-ins, pauses or
/// selections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimingTrendBoundary {
    AttemptStart,
    TempoChange,
    CountIn,
    Pause,
    Resume,
    SelectionChange,
}

/// Shared handle to the pure core [`TimingTrendEstimator`] and its hysteretic
/// [`TimingCueState`] on the practice path. The estimator is fed exactly once
/// per confirmed scoring result and reset at every attempt-lifecycle boundary.
/// It is presentation/coaching state: it never changes scoring, precision
/// ownership or learning decisions. The optional cue signal is published only
/// when the cue actually changes, so a steady trend performs no DOM work.
#[derive(Clone, Default)]
struct TimingTrendHandle {
    estimator: Rc<RefCell<TimingTrendEstimator>>,
    cue: Rc<RefCell<TimingCueState>>,
    cue_signal: Option<RwSignal<TimingCue>>,
}

impl TimingTrendHandle {
    #[cfg(test)]
    fn new() -> Self {
        Self::default()
    }

    /// Production constructor: publish cue transitions to the overlay.
    fn with_cue(cue_signal: RwSignal<TimingCue>) -> Self {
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
    fn observe_update(&self, feedback: &[ScoringFeedback], outgoing_attempt: bool) {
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
    fn publish_cue(&self, next: TimingCue) {
        let Some(signal) = self.cue_signal else {
            return;
        };
        if signal.get_untracked() != next {
            signal.set(next);
        }
    }

    /// Discard all history at a lifecycle boundary. `boundary` documents the
    /// owner at the call site and keeps the reset rule in one place.
    fn reset_for(&self, _boundary: TimingTrendBoundary) {
        self.estimator.borrow_mut().reset();
        self.reset_cue();
    }

    /// Clear only the visible cue, keeping the estimator history. Used when the
    /// Coach mode is switched, so a stale cue can never reappear.
    fn reset_cue(&self) {
        let next = self.cue.borrow_mut().reset();
        self.publish_cue(next);
    }

    /// Read-only snapshot for the coaching cue (slice 2/2).
    #[cfg(test)]
    fn snapshot(&self) -> TimingTrendSnapshot {
        self.estimator.borrow().snapshot()
    }

    /// Current coaching cue (neutral when inactive or before enough hits).
    #[cfg(test)]
    fn cue(&self) -> TimingCue {
        self.cue.borrow().cue()
    }
}

fn format_practice_time(milliseconds: f64) -> String {
    let minutes = (milliseconds.max(0.0) / 60_000.0).floor() as u64;
    let hours = minutes / 60;
    let remaining = minutes % 60;
    match (hours, remaining) {
        (0, 1) => "1 minute".into(),
        (0, _) => format!("{remaining} minutes"),
        (1, 0) => "1 hour".into(),
        (_, 0) => format!("{hours} hours"),
        (1, 1) => "1 hour 1 minute".into(),
        (1, _) => format!("1 hour {remaining} minutes"),
        (_, 1) => format!("{hours} hours 1 minute"),
        _ => format!("{hours} hours {remaining} minutes"),
    }
}

fn timing_hit_counts(summary: &SessionSummary) -> (usize, usize, usize, usize) {
    let perfect = summary
        .results
        .iter()
        .filter(|hit| hit.excellent || hit.judgement == Judgement::Perfect)
        .count();
    let good = summary
        .results
        .iter()
        .filter(|hit| {
            hit.judgement == Judgement::Good
                || (hit.judgement == Judgement::OnTime && !hit.excellent)
        })
        .count();
    let early = summary
        .results
        .iter()
        .filter(|hit| hit.judgement == Judgement::Early)
        .count();
    let late = summary
        .results
        .iter()
        .filter(|hit| hit.judgement == Judgement::Late)
        .count();
    (perfect, good, early, late)
}

fn percentage(count: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        100.0 * count as f64 / total as f64
    }
}

fn display_score(score: Option<f64>) -> String {
    score
        .map(|value| format!("{value:.0}"))
        .unwrap_or_else(|| "—".into())
}

/// Saved performances are comparable only at the same tempo: the interface
/// exposes whole BPM values, so half a BPM is a safe equality margin for the
/// stored floating-point tempo.
fn same_tempo(left: f64, right: f64) -> bool {
    (left - right).abs() < 0.5
}

/// Human-readable view of the timing diagnostics that the scoring engine
/// already records for matched hits. `None` when no matched hit has a timing
/// error (for example an empty or fully missed run), so nothing is invented.
#[derive(Debug, Clone, Copy, PartialEq)]
struct TimingDiagnostic {
    average_ms: f64,
    consistency_ms: Option<f64>,
}

impl TimingDiagnostic {
    fn average_label(self) -> String {
        // Negative error means the hit was early; positive means late.
        if self.average_ms < -0.5 {
            format!("{:.0} ms early on average", self.average_ms.abs())
        } else if self.average_ms > 0.5 {
            format!("{:.0} ms late on average", self.average_ms)
        } else {
            "on time on average".into()
        }
    }

    fn consistency_label(self) -> Option<String> {
        self.consistency_ms
            .filter(|value| value.is_finite())
            .map(|value| format!("±{value:.0} ms spread"))
    }
}

fn timing_diagnostic(summary: &SessionSummary) -> Option<TimingDiagnostic> {
    let average_ms = summary
        .signed_mean_error_ms
        .filter(|value| value.is_finite())?;
    Some(TimingDiagnostic {
        average_ms,
        consistency_ms: summary.timing_consistency_ms,
    })
}

fn is_new_high_score(current: &SessionRecord, history: &[SessionRecord]) -> bool {
    let Some(score) = current.summary.score else {
        return false;
    };
    history
        .iter()
        .filter(|session| {
            session.id != current.id
                && exercise_hash_matches(&session.exercise_hash, &current.exercise_hash)
                && session.scoring_version == current.scoring_version
                && same_tempo(session.bpm, current.bpm)
        })
        .filter_map(|session| session.summary.score)
        .max_by(f64::total_cmp)
        .is_some_and(|previous_best| score > previous_best)
}

/// Best persisted achievement for one exercise at one tempo (issue 279): the
/// highest eligible recorded gold stars, whether that star level was reached by
/// a white mastery performance, and the personal-best high score. Weaker later
/// sessions never reduce it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct BestAchievement {
    stars: u8,
    mastery: bool,
    score: Option<f64>,
}

/// Selects the best-ever achievement for the exercise of `current` from the
/// saved history at the same tempo. Eligibility mirrors the authoritative
/// `learning_paths::best_gold_stars` selector — only scored performances under
/// the current scoring version earn persistent stars — while identity follows
/// the same canonical rules as `learning_paths::same_exercise`, so personal
/// imports and the legacy paradiddle alias stay scoped to their own
/// exercise. Stars and scores from another tempo are not comparable and are
/// excluded from this result-view comparison; the saved history itself is
/// untouched. Mastery stays a distinct flag: a white mastery performance is
/// never flattened into a plain gold-star level, and a mastery at the best
/// star level keeps the white display even when another session reached the
/// same level without it.
fn best_achievement(current: &SessionRecord, history: &[SessionRecord]) -> BestAchievement {
    let mut best = BestAchievement {
        stars: 0,
        mastery: false,
        score: None,
    };
    for session in history {
        if !learning_paths::eligible_for_best(session)
            || !learning_paths::same_exercise(session, current)
            || !same_tempo(session.bpm, current.bpm)
        {
            continue;
        }
        let stars = session.stars();
        if stars > best.stars {
            best.stars = stars;
            best.mastery = session.mastery();
        } else if stars == best.stars {
            best.mastery = best.mastery || session.mastery();
        }
        if session
            .summary
            .score
            .is_some_and(|score| best.score.is_none_or(|record| score > record))
        {
            best.score = session.summary.score;
        }
    }
    best
}

fn is_white_mastery(summary: &SessionSummary) -> bool {
    let expected_results = summary
        .results
        .iter()
        .filter(|result| result.expected_id.is_some())
        .collect::<Vec<_>>();
    is_white_mastery_from(
        summary,
        expected_results.len(),
        expected_results.iter().all(|result| {
            matches!(
                result.judgement,
                Judgement::Perfect | Judgement::Good | Judgement::OnTime
            )
        }),
    )
}

/// The mastery predicate over already-folded counts, for callers that do not
/// retain the per-hit results.
fn is_white_mastery_from(
    summary: &SessionSummary,
    expected_results: usize,
    all_expected_clean: bool,
) -> bool {
    summary.expected > 0
        && expected_results == summary.expected
        && summary.missed == 0
        && summary.extras == 0
        && summary.wrong_instrument == 0
        && all_expected_clean
}

fn achievement_copy(session: &SessionRecord) -> (&'static str, &'static str) {
    if session.mastery() {
        ("Mastered!", "Every expected note landed cleanly.")
    } else {
        match session.stars() {
            3 => (
                "Exercise complete!",
                "Strong work — keep refining the details.",
            ),
            2 => ("Good job!", "You're on the right track. Keep it up!"),
            1 => (
                "Good start!",
                "Keep building consistency one run at a time.",
            ),
            _ => ("Keep going!", "Every focused attempt moves you forward."),
        }
    }
}

/// The startup paradiddle was recorded before issue 122 under a placeholder
/// hash instead of the canonical manifest asset hash. Treat it as an alias of
/// the canonical identity so previously recorded sessions and high scores keep
/// applying to the same exercise (non-destructive compatibility).
const LEGACY_PARADIDDLE_HASH: &str = "builtin-paradiddle-v1";
const CANONICAL_PARADIDDLE_HASH: &str =
    "bfe7cb6da2132783fbad28a45a43aaaa392dd914c7e3d6ee11756db811bb5f49";

fn exercise_hash_matches(left: &str, right: &str) -> bool {
    left == right
        || (left == CANONICAL_PARADIDDLE_HASH && right == LEGACY_PARADIDDLE_HASH)
        || (left == LEGACY_PARADIDDLE_HASH && right == CANONICAL_PARADIDDLE_HASH)
}

fn progress_sessions(current: &SessionRecord, history: &[SessionRecord]) -> Vec<(String, f64)> {
    let mut matching = history
        .iter()
        .filter(|session| {
            learning_paths::same_exercise(session, current)
                && session.summary.score.is_some()
                && (session.ended_at.as_str(), session.id.as_str())
                    <= (current.ended_at.as_str(), current.id.as_str())
        })
        .collect::<Vec<_>>();
    matching.sort_by(|left, right| {
        left.ended_at
            .cmp(&right.ended_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    let mut scores = matching
        .into_iter()
        .filter_map(|session| {
            session
                .summary
                .score
                .map(|score| (session.id.clone(), score))
        })
        .collect::<Vec<_>>();
    if !history.iter().any(|session| session.id == current.id)
        && let Some(score) = current.summary.score
    {
        scores.push((current.id.clone(), score));
    }
    scores
}

/// Chart entries for one completed run.
///
/// Warm-ups are transient generated exercises that never enter ordinary
/// history. Their chart instead reads the separate warm-up history, so
/// repeated sessions accumulate without affecting exercise high scores.
fn progress_entries(current: &SessionRecord, history: &[SessionRecord]) -> Vec<(String, f64)> {
    progress_sessions(current, history)
}

fn sorted_warm_up_sessions(sessions: &[WarmUpSessionRecord]) -> Vec<&WarmUpSessionRecord> {
    let mut ordered = sessions.iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| {
        left.ended_at
            .cmp(&right.ended_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    ordered
}

fn warm_up_progress_entries(
    current: &SessionRecord,
    sessions: &[WarmUpSessionRecord],
) -> Vec<(String, f64)> {
    let Some(score) = current.summary.score else {
        return Vec::new();
    };
    let mut entries = sorted_warm_up_sessions(sessions)
        .into_iter()
        .filter(|session| {
            (session.ended_at.as_str(), session.id.as_str())
                <= (current.ended_at.as_str(), current.id.as_str())
        })
        .map(|session| (session.id.clone(), session.score))
        .collect::<Vec<_>>();
    if !entries.iter().any(|(id, _)| id == &current.id) {
        entries.push((current.id.clone(), score));
    }
    entries
}

/// Compares a warm-up with the recorded session immediately before it. A raw
/// score change is only presented as progress when tempo and exercise mix are
/// the same; otherwise the material difference is named instead.
fn warm_up_comparison(current: &WarmUpSessionRecord, sessions: &[WarmUpSessionRecord]) -> String {
    let ordered = sorted_warm_up_sessions(sessions);
    let Some(index) = ordered.iter().position(|session| session.id == current.id) else {
        return String::new();
    };
    let Some(previous) = index.checked_sub(1).and_then(|index| ordered.get(index)) else {
        return "First recorded warm-up. Your next session will appear here for comparison.".into();
    };
    if same_tempo(previous.bpm, current.bpm)
        && previous.exercise_ids == current.exercise_ids
        && previous.difficulty == current.difficulty
    {
        let delta = current.score - previous.score;
        if delta.abs() < 0.5 {
            "Same score as the previous warm-up.".into()
        } else {
            format!("{delta:+.0} points from the previous warm-up.")
        }
    } else {
        let mut differences = Vec::new();
        if !same_tempo(previous.bpm, current.bpm) {
            differences.push(format!(
                "tempo {:.0} → {:.0} BPM",
                previous.bpm, current.bpm
            ));
        }
        if previous.exercise_ids != current.exercise_ids {
            differences.push("exercise mix changed".into());
        }
        if previous.difficulty != current.difficulty {
            differences.push(format!(
                "difficulty {} → {}",
                previous.difficulty, current.difficulty
            ));
        }
        format!(
            "Not directly comparable with the previous warm-up ({}).",
            differences.join(", ")
        )
    }
}

fn progress_chart_points(scores: &[f64]) -> Vec<(f64, f64)> {
    const LEFT: f64 = 48.0;
    const RIGHT: f64 = 712.0;
    const TOP: f64 = 14.0;
    const BOTTOM: f64 = 146.0;
    scores
        .iter()
        .enumerate()
        .map(|(index, score)| {
            let x = if scores.len() <= 1 {
                (LEFT + RIGHT) / 2.0
            } else {
                LEFT + (RIGHT - LEFT) * index as f64 / (scores.len() - 1) as f64
            };
            let y = BOTTOM - (BOTTOM - TOP) * score.clamp(0.0, 100.0) / 100.0;
            (x, y)
        })
        .collect()
}

fn json_compatible<T: Serialize>(value: &T) -> Result<JsValue, serde_wasm_bindgen::Error> {
    value.serialize(&serde_wasm_bindgen::Serializer::json_compatible())
}

#[derive(Serialize)]
struct PresentationHit<'a> {
    #[serde(flatten)]
    hit: &'a ExpectedHit,
    source_bar: usize,
}

#[derive(Serialize)]
struct PresentationExercise<'a> {
    meter_numerator: u8,
    meter_denominator: u8,
    ticks_per_beat: u16,
    hits: Vec<PresentationHit<'a>>,
}

fn presentation_exercise(exercise: &Exercise) -> PresentationExercise<'_> {
    let bar_beats = beats_per_bar(exercise);
    PresentationExercise {
        meter_numerator: exercise.meter_numerator,
        meter_denominator: exercise.meter_denominator,
        ticks_per_beat: exercise.ticks_per_beat,
        hits: exercise
            .hits
            .iter()
            .map(|hit| PresentationHit {
                hit,
                source_bar: source_bar(hit, bar_beats),
            })
            .collect(),
    }
}

/// Indicators per beat group in the visual metronome: the main-beat light
/// followed by one light per remaining click subdivision. Grouping follows the
/// exercise's metre, so the display is never hard-coded to four beats.
fn metronome_indicator_groups(beats: usize, subdivision: u8) -> Vec<usize> {
    vec![usize::from(subdivision.max(1)); beats.max(1)]
}

fn rebase_hits_for_resume(hits: &mut [ObservedHit], previous_start_ms: f64, next_start_ms: f64) {
    let shift = next_start_ms - previous_start_ms;
    for hit in hits {
        hit.timestamp_ms += shift;
    }
}

/// The scoring origin a pause must preserve, or `None` when no run has
/// established one yet.
///
/// Every finite origin is resumable, including a negative one: starting
/// practice at a later bar can place beat 0 before the page's performance
/// clock began. `run_start_ms` uses 0.0 as its "no run yet" sentinel, so its
/// sign cannot decide validity; the live scorer, created in the same transport
/// frame that records the origin, is the reliable indicator.
fn resumable_origin(scorer_active: bool, run_start_ms: f64) -> Option<f64> {
    scorer_active.then_some(run_start_ms)
}

/// Whether a strike that arrives during count-in/starting may be scored.
///
/// The origin may legitimately be negative, so validity comes from the live
/// scorer rather than the origin's sign. The timing window still rejects a hit
/// that lands far ahead of the first practice beat.
fn count_in_hit_is_scorable(scorer_active: bool, timestamp_ms: f64, first_hit_ms: f64) -> bool {
    scorer_active && timestamp_ms >= first_hit_ms - DEFAULT_MATCH_MS
}

/// Resolve the start of a deferred adaptive attempt at its handoff boundary.
///
/// A seamless request is revalidated through the practice engine's
/// [`SeamlessTransition`] against the sequence that just ran. Adopting the
/// transport off the bar grid would desynchronise notation from the clock, so
/// a rejected request falls back to a fresh clock with no preparation instead.
/// A restart keeps its configured count-in unchanged.
fn validated_handoff_start(
    exercise: &Exercise,
    running: &BarSequence,
    boundary: f64,
    target_bars: &[usize],
    tempo: Tempo,
    requested: ExecutionStart,
) -> ExecutionStart {
    if !requested.continues_transport() {
        return requested;
    }
    SeamlessTransition::new(
        exercise,
        running,
        boundary,
        &BarSelection::Bars(target_bars.to_vec()),
        tempo,
    )
    .map(|transition| transition.execution_start())
    .unwrap_or_else(|_| ExecutionStart::restart(CountIn::Off))
}

fn session_start_ms_at_beat(
    start_ms: f64,
    offset: f64,
    bpm: f64,
    tempo_map: &[TempoChange],
) -> f64 {
    start_ms - elapsed_ms_at_beat(offset, bpm, tempo_map)
}

/// Resolve the authoritative scoring origin for one transport frame.
///
/// The run has exactly one origin: the performance time of timeline beat 0.
/// It is pinned when the run's scorer is created and moves only at an explicit
/// rebase - resuming a paused run, the one-shot cold-start origin correction,
/// or a tempo change during the count-in (which re-projects the first practice
/// beat before any practice history exists). A mid-run tempo change retimes the
/// expected-note map but must not move the origin: the transport's beat axis is
/// already anchored to it, so re-deriving `run_start_ms` from the retimed map
/// would separate it from the scorer and score on-time hits late by the
/// difference. Keeping one origin is the contract;
/// [`IncrementalScorer::retime`] preserves the scorer's origin for the same
/// reason.
fn frame_origin_ms(scorer_origin: Option<f64>, session_start_ms: f64, rebase: bool) -> f64 {
    match scorer_origin {
        Some(origin) if !rebase => origin,
        _ => session_start_ms,
    }
}

/// Resolve a count-in origin rebase.
///
/// A tempo change during the count-in legitimately moves the first practice
/// beat: the bridge re-projects it on the output clock and the remaining
/// count beats shrink or grow with the new tempo. Before practice begins
/// there is no elapsed practice history to preserve, so the transport anchor
/// is authoritative and the scorer must follow it. Once beat `offset` is
/// reached the origin is pinned again; a mid-run tempo change only retimes the
/// expected-note map. Returns the next origin only when a rebase is required.
fn count_in_origin_shift(
    pre_practice: bool,
    scorer_origin: Option<f64>,
    session_start_ms: f64,
) -> Option<f64> {
    match scorer_origin {
        Some(origin) if pre_practice && origin != session_start_ms => Some(session_start_ms),
        _ => None,
    }
}

#[cfg(test)]
fn bar_attempt_is_good(
    expected_count: usize,
    matched_expected_count: usize,
    judgements: &[LiveJudgement],
    tolerance: RepeatTolerance,
) -> bool {
    matched_expected_count == expected_count
        && judgements.len() == expected_count
        && judgements.iter().all(|result| {
            result.expected_beat.is_some()
                && match tolerance {
                    RepeatTolerance::Relaxed => matches!(
                        result.judgement,
                        Judgement::Perfect | Judgement::Good | Judgement::Early | Judgement::Late
                    ),
                    RepeatTolerance::Standard => {
                        matches!(result.judgement, Judgement::Perfect | Judgement::Good)
                    }
                    RepeatTolerance::Strict => result.judgement == Judgement::Perfect,
                }
        })
}

#[cfg(test)]
fn include_failed_repeat_attempts(
    summary: &mut SessionSummary,
    attempts: &[(usize, Vec<LiveJudgement>)],
) {
    let mut score_sum = summary
        .results
        .iter()
        .filter(|result| result.expected_id.is_some())
        .map(|result| result.note_score)
        .sum::<f64>();
    let mut invalid_hits = summary.extras + summary.wrong_instrument;
    for (expected_count, judgements) in attempts {
        let matched = judgements
            .iter()
            .filter(|judgement| judgement.expected_id.is_some())
            .count();
        summary.expected += *expected_count;
        summary.matched += matched;
        summary.missed += expected_count.saturating_sub(matched);
        for judgement in judgements {
            score_sum += judgement.note_score;
            if judgement.expected_id.is_none() {
                invalid_hits += 1;
                if judgement.judgement == Judgement::WrongInstrument {
                    summary.wrong_instrument += 1;
                } else {
                    summary.extras += 1;
                }
            }
            summary.results.push(HitResult {
                expected_id: judgement.expected_id.clone(),
                expected_beat: judgement.expected_beat,
                expected_timestamp_ms: None,
                observed_ms: None,
                actual_timestamp_ms: None,
                error_ms: (judgement.expected_id.is_some()).then_some(judgement.error_ms),
                window_ms: DEFAULT_MATCH_MS,
                instrument: judgement.instrument,
                midi_note: None,
                judgement: judgement.judgement,
                excellent: judgement.excellent,
                note_score: judgement.note_score,
                missed: false,
            });
        }
        for _ in matched..*expected_count {
            summary.results.push(HitResult {
                expected_id: Some("failed-repeat-miss".into()),
                expected_beat: None,
                expected_timestamp_ms: None,
                observed_ms: None,
                actual_timestamp_ms: None,
                error_ms: None,
                window_ms: DEFAULT_MATCH_MS,
                instrument: Instrument::Unknown,
                midi_note: None,
                judgement: Judgement::Missed,
                excellent: false,
                note_score: 0.0,
                missed: true,
            });
        }
    }
    summary.score = (summary.expected > 0).then(|| {
        (((score_sum - 50.0 * invalid_hits as f64) / summary.expected as f64).clamp(0.0, 100.0)
            * 10.0)
            .round()
            / 10.0
    });
}

fn display_expected_id(id: &str) -> String {
    id.rsplit_once("-loop")
        .filter(|(_, repetition)| repetition.parse::<u8>().is_ok())
        .map(|(base, _)| base.to_string())
        .unwrap_or_else(|| id.to_string())
}

fn live_feedback_from_scoring(
    feedback: &[ScoringFeedback],
    sequence: &BarSequence,
    bpm: f64,
    tempo_map: &[TempoChange],
    origin_ms: f64,
    latency_ms: f64,
) -> Vec<LiveJudgement> {
    feedback
        .iter()
        .enumerate()
        .map(|(index, feedback)| {
            let result = &feedback.result;
            let expanded_id = result.expected_id.as_deref();
            let actual_timeline_beat = result.actual_timestamp_ms.map(|timestamp| {
                beat_at_elapsed_ms(timestamp - latency_ms - origin_ms, bpm, tempo_map)
            });
            LiveJudgement {
                expected_id: expanded_id.map(display_expected_id),
                iteration: expanded_id
                    .and_then(|id| id.rsplit_once("-loop"))
                    .and_then(|(_, suffix)| suffix.parse::<usize>().ok())
                    .and_then(|value| value.checked_sub(1))
                    .or_else(|| {
                        actual_timeline_beat.map(|beat| {
                            ((beat - sequence.origin()).max(0.0) / sequence.length()).floor()
                                as usize
                        })
                    }),
                expected_beat: result.expected_beat.map(|beat| sequence.display_beat(beat)),
                actual_beat: actual_timeline_beat
                    .map(|beat| sequence.display_beat(beat.max(sequence.origin()))),
                instrument: result.instrument,
                judgement: result.judgement,
                error_ms: result.error_ms.unwrap_or(0.0),
                excellent: result.excellent,
                note_score: result.note_score,
                event_id: Some(format!(
                    "{}:{}:{}",
                    expanded_id.unwrap_or("unmatched"),
                    result
                        .actual_timestamp_ms
                        .map(|value| format!("{value:.3}"))
                        .unwrap_or_else(|| "none".into()),
                    index
                )),
                confirmed: feedback.confirmed,
            }
        })
        .collect()
}

/// Merge a scoring update into the authoritative projection in place and
/// report whether the projection changed. The update is keyed: expected
/// judgements by (expected id, iteration) and unmatched strikes by event id,
/// so a hit only rewrites the entries it produced.
fn merge_live_feedback(current: &mut Vec<LiveJudgement>, update: Vec<LiveJudgement>) -> bool {
    // Every update carries the complete current provisional projection. Keep
    // only its final value for each key, then replace matching confirmed
    // values in one pass. Repeated retain calls made a burst of provisional
    // invalid strikes quadratic before any renderer work began.
    let mut expected_keys = HashSet::new();
    let mut event_keys = HashSet::new();
    let mut replacement = update
        .into_iter()
        .rev()
        .filter(|judgement| {
            if let Some(expected_id) = &judgement.expected_id {
                expected_keys.insert((expected_id.clone(), judgement.iteration))
            } else if let Some(event_id) = &judgement.event_id {
                event_keys.insert(event_id.clone())
            } else {
                true
            }
        })
        .collect::<Vec<_>>();
    replacement.reverse();
    // Content changes whenever entries are replaced, removed or appended.
    // Track that while the keyed sets are already built instead of
    // re-comparing whole projections afterwards.
    let mut changed = !replacement.is_empty();
    current.retain(|judgement| {
        let keep = judgement.confirmed
            && if let Some(expected_id) = &judgement.expected_id {
                !expected_keys.contains(&(expected_id.clone(), judgement.iteration))
            } else if let Some(event_id) = &judgement.event_id {
                !event_keys.contains(event_id)
            } else {
                true
            };
        if !keep {
            changed = true;
        }
        keep
    });
    current.extend(replacement);
    // The scorer retains every confirmed invalid hit for the authoritative
    // summary. Only bound the visual projection: thousands of overlapping
    // unmatched markers are no longer readable and would make a long
    // continuous practice session progressively more expensive to render.
    let unmatched = current
        .iter()
        .filter(|judgement| judgement.expected_id.is_none())
        .count();
    let mut discard = unmatched.saturating_sub(LIVE_UNMATCHED_FEEDBACK_LIMIT);
    changed |= discard > 0;
    current.retain(|judgement| {
        if judgement.expected_id.is_none() && discard > 0 {
            discard -= 1;
            false
        } else {
            true
        }
    });
    changed
}

/// Remove judgements whose event id is listed in `ids`, reporting whether the
/// projection changed (issue 278 A). The boundary drain's settled tail
/// feedback belongs to the outgoing attempt; once its summary is complete the
/// repeated attempt must begin unjudged, while judgements the successor
/// itself produced (different event ids, including re-judgements of the same
/// notes) survive untouched.
fn remove_drained_events(visible: &mut Vec<LiveJudgement>, ids: &[String]) -> bool {
    if ids.is_empty() {
        return false;
    }
    let before = visible.len();
    visible.retain(|judgement| {
        judgement
            .event_id
            .as_ref()
            .is_none_or(|event_id| !ids.contains(event_id))
    });
    before != visible.len()
}

/// Keyed, revisioned presentation state for the live feedback projection.
///
/// The authoritative projection stays in the `live` signal and is merged in
/// place: a scored hit never clones the current-loop vector, never re-compares
/// whole projections and never serializes it. Every mutation marks the state
/// dirty, and the serialized notation projection is produced at most once per
/// visual commit - by the transport frame's feedback turn or by an explicit
/// flush on pause - instead of once per hit. Confirmation ticks and hits
/// therefore share the same single commit in a frame.
struct FeedbackPresenter {
    live: RwSignal<Vec<LiveJudgement>>,
    /// Monotonic counter bumped whenever the projection content changes.
    revision: Cell<u64>,
    /// Whether the projection changed since the last visual commit.
    dirty: Cell<bool>,
    /// Optional display-only projection (adaptive precision, issue 209)
    /// applied when the projection is serialized for feedback. It never
    /// mutates the stored canonical judgements.
    projector: FeedbackProjector,
}

/// Practice-only visible feedback projection for adaptive precision
/// (issue 209). Applied only while Adaptive mode is on, and only to the
/// display/feedback payloads: the canonical `SessionSummary`, scores, stars,
/// high scores and progression always keep the fixed scoring. Matched
/// in-window hits collapse Perfect/Good into a single visible Good within
/// the current adaptive tolerance; everything else keeps its canonical
/// judgement.
fn project_live_for_display(entries: &[LiveJudgement], tolerance_ms: f64) -> Vec<LiveJudgement> {
    entries
        .iter()
        .map(|entry| {
            let mut projected = entry.clone();
            projected.judgement = project_judgement(
                entry.judgement,
                entry.error_ms,
                tolerance_ms,
                DEFAULT_MATCH_MS,
            );
            // Perfect collapses into the combined Good category in the
            // practice projection only.
            if projected.judgement == Judgement::Good && entry.judgement == Judgement::Perfect {
                projected.excellent = false;
            }
            projected
        })
        .collect()
}

type FeedbackProjector = RefCell<Option<Rc<dyn Fn(&[LiveJudgement]) -> Vec<LiveJudgement>>>>;

impl FeedbackPresenter {
    fn new(live: RwSignal<Vec<LiveJudgement>>) -> Self {
        Self {
            live,
            revision: Cell::new(0),
            dirty: true.into(),
            projector: RefCell::new(None),
        }
    }

    /// Install the adaptive-precision display projector (issue 209). Dormant
    /// (identity) unless adaptive mode is on with a valid tolerance.
    fn set_projector(&self, projector: impl Fn(&[LiveJudgement]) -> Vec<LiveJudgement> + 'static) {
        *self.projector.borrow_mut() = Some(Rc::new(projector));
    }

    /// Replace the projection wholesale (loop, attempt and run resets keep
    /// the existing clear semantics of the previous behaviour).
    fn replace(&self, entries: Vec<LiveJudgement>) {
        self.live.set(entries);
        self.bump();
    }

    /// Merge one scoring update in place. `post` applies the caller's
    /// loop-iteration filter after the keyed merge and reports whether it
    /// removed anything. No presentation work happens here.
    fn merge(
        &self,
        update: Vec<LiveJudgement>,
        post: impl FnOnce(&mut Vec<LiveJudgement>) -> bool,
    ) -> bool {
        if update.is_empty() {
            return false;
        }
        let mut changed = false;
        self.live.update(|visible| {
            changed = merge_live_feedback(visible, update);
            changed |= post(visible);
        });
        if changed {
            self.bump();
        }
        changed
    }

    /// Serialize the projection once per visual commit, or report that
    /// nothing changed since the previous one. Unchanged feedback is neither
    /// cloned nor serialized again, whatever the hit rate.
    fn take_commit(&self) -> Option<JsValue> {
        if !self.dirty.get() {
            return None;
        }
        self.dirty.set(false);
        let projection = self.live.read_untracked();
        let projection = match &*self.projector.borrow() {
            Some(project) => project(&projection),
            None => projection.clone(),
        };
        Some(serde_wasm_bindgen::to_value(&projection).unwrap_or(JsValue::NULL))
    }

    fn mark_dirty(&self) {
        self.dirty.set(true);
    }

    /// Remove judgements by event id, keyed and in place (issue 278 A). The
    /// drained boundary ledger merges the outgoing attempt's settled tail
    /// feedback into the successor's projection so a boundary hit stays
    /// briefly visible; once the outgoing attempt's summary is complete those
    /// judgements belong to the previous attempt and must not persist as
    /// stale feedback into the repeated one. Entries the successor itself
    /// re-judged carry different event ids and survive.
    fn remove_event_ids(&self, ids: &[String]) -> bool {
        let mut changed = false;
        self.live.update(|visible| {
            changed = remove_drained_events(visible, ids);
        });
        if changed {
            self.bump();
        }
        changed
    }

    fn mark_clean(&self) {
        self.dirty.set(false);
    }

    fn bump(&self) {
        self.revision.set(self.revision.get() + 1);
        self.dirty.set(true);
    }
}

/// Running aggregate over the attempt summaries of one repeat-practice run.
///
/// Combining attempt summaries is a pure function, so each attempt is folded
/// into this accumulator instead of being retained. Per-hit results are not
/// kept: every view reads the aggregate fields (and the small counts derived
/// from them), so a run's memory stays constant in the number of attempts.
/// Diagnosis input is folded too: canonical counts plus one count record per
/// performed bar, which is bounded by the selection rather than by attempts.
#[derive(Debug, Clone, Default)]
struct RepeatAttemptAggregate {
    attempts: usize,
    expected: usize,
    matched: usize,
    extras: usize,
    wrong_instrument: usize,
    score_sum: f64,
    error_count: usize,
    error_sum: f64,
    error_abs_sum: f64,
    error_square_sum: f64,
    expected_results: usize,
    expected_perfect: usize,
    expected_unclean: bool,
    perfect: usize,
    good: usize,
    early: usize,
    late: usize,
    /// Canonical judgement counts over every attempt. `expected` is filled
    /// from the running total when an observation is built.
    canonical: CanonicalAttemptResult,
    /// Per-bar diagnosis counts keyed by source bar. The map is bounded by the
    /// performed selection. `matched_errors_ms` is deliberately not retained:
    /// it grows with attempts, `LearningState` stores only the counts, and the
    /// precision tracker receives the live attempt's errors separately.
    bars: BTreeMap<usize, BarObservation>,
}

impl RepeatAttemptAggregate {
    fn is_empty(&self) -> bool {
        self.attempts == 0
    }

    /// Folds one completed attempt into the running totals. The arithmetic
    /// mirrors `summary_from_results` so the combined aggregate matches the
    /// previous all-at-once combination.
    fn push(&mut self, summary: &SessionSummary, bar_beats: f64, performed_bars: &[usize]) {
        self.attempts += 1;
        self.expected += summary.expected;
        let bar_map = DiagnosisBarMap::new(bar_beats, performed_bars);
        for result in &summary.results {
            self.canonical.record(result.judgement);
            if let Some(bar_map) = &bar_map
                && let Some(bar) = result
                    .expected_beat
                    .and_then(|beat| bar_map.source_bar(beat))
            {
                let entry = self
                    .bars
                    .entry(bar)
                    .or_insert_with(|| empty_bar_observation(bar));
                record_bar_judgement(entry, result.judgement);
            }
            if result.judgement == Judgement::Extra {
                self.extras += 1;
            }
            if result.judgement == Judgement::WrongInstrument {
                self.wrong_instrument += 1;
            }
            if result.excellent || result.judgement == Judgement::Perfect {
                self.perfect += 1;
            }
            if result.judgement == Judgement::Good
                || (result.judgement == Judgement::OnTime && !result.excellent)
            {
                self.good += 1;
            }
            if result.judgement == Judgement::Early {
                self.early += 1;
            }
            if result.judgement == Judgement::Late {
                self.late += 1;
            }
            if result.expected_id.is_some() {
                self.expected_results += 1;
                if result.judgement == Judgement::Perfect {
                    self.expected_perfect += 1;
                }
                if !matches!(
                    result.judgement,
                    Judgement::Perfect | Judgement::Good | Judgement::OnTime
                ) {
                    self.expected_unclean = true;
                }
            }
            if let (Some(_), Some(error)) = (&result.expected_id, result.error_ms) {
                self.matched += 1;
                self.score_sum += result.note_score;
                self.error_count += 1;
                self.error_sum += error;
                self.error_abs_sum += error.abs();
                self.error_square_sum += error * error;
            }
        }
    }

    fn summary(&self) -> SessionSummary {
        let matched = self.matched;
        let missed = self.expected.saturating_sub(matched);
        let invalid_penalty =
            SCORING_INVALID_HIT_PENALTY * (self.extras + self.wrong_instrument) as f64;
        let score = (self.expected > 0).then(|| {
            (((self.score_sum - invalid_penalty) / self.expected as f64).clamp(0.0, 100.0) * 10.0)
                .round()
                / 10.0
        });
        let mean_abs_error_ms =
            (self.error_count > 0).then(|| self.error_abs_sum / self.error_count as f64);
        let signed_mean_error_ms =
            (self.error_count > 0).then(|| self.error_sum / self.error_count as f64);
        let timing_consistency_ms = signed_mean_error_ms.map(|mean| {
            (self.error_square_sum / self.error_count as f64 - mean * mean)
                .max(0.0)
                .sqrt()
        });
        SessionSummary {
            score,
            matched,
            expected: self.expected,
            missed,
            extras: self.extras,
            wrong_instrument: self.wrong_instrument,
            mean_abs_error_ms,
            signed_mean_error_ms,
            timing_consistency_ms,
            scoring_version: SCORING_VERSION.into(),
            results: Vec::new(),
        }
    }

    fn aggregates(&self) -> SessionAggregates {
        let summary = self.summary();
        SessionAggregates {
            perfect: self.perfect,
            good: self.good,
            early: self.early,
            late: self.late,
            mastery: is_white_mastery_from(&summary, self.expected_results, !self.expected_unclean),
            stars: performance_rating_with_perfect(&summary, self.expected_perfect).stars,
        }
    }

    /// The diagnosis observation for the whole repeat run, folded from the
    /// per-attempt evidence exactly as the previous concatenated summary
    /// produced it (minus the unread per-hit error lists).
    fn observation(
        &self,
        attempt: u64,
        exercise: &str,
        performed_bars: &[usize],
        conditions: PracticeConditions,
    ) -> AttemptObservation {
        let mut observation =
            AttemptObservation::new(attempt, exercise, performed_bars.to_vec(), conditions);
        let mut canonical = self.canonical;
        canonical.expected = self.expected;
        observation.canonical = canonical;
        observation.bars = self.bars.values().cloned().collect();
        observation
    }
}

#[cfg(test)]
fn combined_summaries(summaries: &[SessionSummary]) -> SessionSummary {
    let expected = summaries.iter().map(|summary| summary.expected).sum();
    let results = summaries
        .iter()
        .flat_map(|summary| summary.results.iter().cloned())
        .collect();
    summary_from_results(expected, results)
}

/// Facts about one transport run that turn its settled summary into
/// independent per-repetition attempts (#444).
///
/// A looped run scores every musical repetition in one continuous ledger.
/// Diagnosis must see each repetition as its own settled attempt, so this
/// context partitions that ledger on the expected-note timeline. It never
/// re-scores: each partition is the same canonical summary arithmetic over the
/// results the authoritative scorer already produced, so a scoring tail stays
/// owned by the repetition whose expected note it belongs to.
#[derive(Debug, Clone)]
struct RepetitionDiagnosisContext {
    exercise: String,
    content_hash: String,
    selected_track: usize,
    performed_bars: Vec<usize>,
    patterns: Vec<BarPattern>,
    conditions: PracticeConditions,
    bar_beats: f64,
    sequence_origin: f64,
    sequence_length: f64,
    expected_per_repetition: usize,
    origin_ms: f64,
    bpm: f64,
    tempo_map: Vec<TempoChange>,
}

impl RepetitionDiagnosisContext {
    /// Zero-based repetition of one expected timeline beat.
    fn repetition_of_beat(&self, beat: f64) -> Option<usize> {
        if !beat.is_finite() || self.sequence_length <= 0.0 {
            return None;
        }
        let relative = beat - self.sequence_origin;
        if relative < -0.000_001 {
            return None;
        }
        Some((relative.max(0.0) / self.sequence_length).floor() as usize)
    }

    /// Performance-time bounds of one repetition, on the same origin the
    /// scorer used.
    fn repetition_bounds_ms(&self, repetition: usize) -> (f64, f64) {
        let start = self.sequence_origin + repetition as f64 * self.sequence_length;
        let end = start + self.sequence_length;
        (
            self.origin_ms + elapsed_ms_at_beat(start, self.bpm, &self.tempo_map),
            self.origin_ms + elapsed_ms_at_beat(end, self.bpm, &self.tempo_map),
        )
    }

    /// Repetition that owns an unaddressed hit (extra or wrong instrument) at
    /// a performance time. These carry no expected beat, so the performed
    /// timeline is the only honest owner.
    fn repetition_of_time(&self, time_ms: f64, repetitions: usize) -> usize {
        if repetitions == 0 || !time_ms.is_finite() {
            return 0;
        }
        for repetition in 0..repetitions {
            if time_ms < self.repetition_bounds_ms(repetition).1 {
                return repetition;
            }
        }
        repetitions - 1
    }

    /// The canonical summary of one repetition inside a longer run.
    fn summary_for(
        &self,
        summary: &SessionSummary,
        repetition: usize,
        repetitions: usize,
    ) -> SessionSummary {
        if repetitions == 0 {
            return summary_from_results(0, Vec::new());
        }
        let repetition = repetition.min(repetitions - 1);
        let mut grouped: Vec<Vec<HitResult>> = vec![Vec::new(); repetitions];
        for result in &summary.results {
            let index = match result.expected_beat {
                Some(beat) => self
                    .repetition_of_beat(beat)
                    .unwrap_or(0)
                    .min(repetitions - 1),
                None => result
                    .actual_timestamp_ms
                    .or(result.observed_ms)
                    .map(|time| self.repetition_of_time(time, repetitions))
                    .unwrap_or(repetitions - 1),
            };
            grouped[index].push(result.clone());
        }
        summary_from_results(
            self.expected_per_repetition,
            std::mem::take(&mut grouped[repetition]),
        )
    }

    /// Fully attributed attempt observation for one repetition.
    fn observation(&self, attempt: u64, summary: &SessionSummary) -> AttemptObservation {
        let mut observation = diagnosis_observation(
            attempt,
            &self.exercise,
            &self.performed_bars,
            self.conditions,
            self.bar_beats,
            summary,
        );
        observation.content_hash = self.content_hash.clone();
        observation.selected_track = self.selected_track;
        observation.patterns = self.patterns.clone();
        observation
    }
}

/// Per-repetition diagnosis of a continuous ordinary-practice run.
///
/// It reads the authoritative scorer; it never owns a second ledger. A
/// repetition is consumed only once its scoring tail has settled
/// (`target + 2 * match` behind the scorer watermark), so a boundary hit or a
/// late delivery cannot be attributed to the following repetition.
struct ContinuousRepetitionDiagnosis {
    context: RepetitionDiagnosisContext,
    next: usize,
    match_ms: f64,
}

impl ContinuousRepetitionDiagnosis {
    fn settled(&mut self, scorer: &IncrementalScorer, repetitions: usize) -> Vec<SessionSummary> {
        let watermark = scorer.watermark_ms();
        if !watermark.is_finite() {
            return Vec::new();
        }
        let mut count = 0;
        while self.next + count < repetitions {
            let (_, end_ms) = self.context.repetition_bounds_ms(self.next + count);
            if watermark < end_ms + 2.0 * self.match_ms {
                break;
            }
            count += 1;
        }
        if count == 0 {
            return Vec::new();
        }
        let summary = scorer.summary();
        let mut settled = Vec::with_capacity(count);
        for _ in 0..count {
            settled.push(self.context.summary_for(&summary, self.next, repetitions));
            self.next += 1;
        }
        settled
    }

    /// Every repetition still outstanding after the run's final settlement.
    fn remaining(&mut self, summary: &SessionSummary, repetitions: usize) -> Vec<SessionSummary> {
        let mut remaining = Vec::new();
        while self.next < repetitions {
            remaining.push(self.context.summary_for(summary, self.next, repetitions));
            self.next += 1;
        }
        remaining
    }
}

/// UI signals for a surfaced diagnosis prompt.
struct DiagnosisPromptSignals<'a> {
    prompt: &'a RwSignal<Option<DiagnosisRecommendation>>,
    dismissed: &'a RwSignal<Option<String>>,
    run_dismissed: &'a RwSignal<Option<String>>,
}

/// Record settled repetition summaries as independent diagnosis attempts.
///
/// One attempt id, one `LearningState` record and at most one policy decision
/// per repetition: a long loop session therefore produces exactly one
/// observation per completed musical repetition, never one per transport chunk
/// and never a duplicate for the same repetition.
fn record_repetition_summaries(
    state: &Rc<RefCell<LearningState>>,
    policy: &Rc<RefCell<DiagnosisPolicy>>,
    attempt_counter: &Rc<Cell<u64>>,
    signals: &DiagnosisPromptSignals,
    context: &RepetitionDiagnosisContext,
    summaries: &[SessionSummary],
    consult_policy: bool,
) {
    if summaries.is_empty() {
        return;
    }
    let mut state = state.borrow_mut();
    let mut policy = policy.borrow_mut();
    for summary in summaries {
        let attempt = attempt_counter.get() + 1;
        attempt_counter.set(attempt);
        let observation = context.observation(attempt, summary);
        state.record(&observation, 0);
        if !consult_policy {
            continue;
        }
        if let DiagnosisOutcome::Recommendation(recommendation) =
            policy.observe(&state, &observation, PracticeMode::Practice)
        {
            if diagnosis_prompt_suppressed(
                &recommendation,
                signals.dismissed.get_untracked().as_deref(),
                signals.run_dismissed.get_untracked().as_deref(),
            ) {
                policy.choose(DiagnosisChoice::Dismiss, &recommendation);
            } else {
                signals.prompt.set(Some(recommendation));
            }
        }
    }
}

/// Metronome support active for an attempt, in the diagnosis policy's terms.
fn diagnosis_metronome_support(metronome: bool, subdivision: u8) -> MetronomeSupport {
    if !metronome {
        MetronomeSupport::Off
    } else if subdivision > 1 {
        MetronomeSupport::Subdivision
    } else {
        MetronomeSupport::Click
    }
}

/// The metronome conditions an attempt actually ran with.
///
/// A drained attempt keeps the value captured at its own launch; support
/// applied while its seamless successor is already playing must not be
/// attributed to it. An ordinary attempt uses its own launched conditions.
fn attempt_metronome_support(
    drained: Option<MetronomeSupport>,
    launched: MetronomeSupport,
) -> MetronomeSupport {
    drained.unwrap_or(launched)
}

/// Maps timeline beats back to source bars for diagnosis.
///
/// `expected_beat` is a timeline beat from the expanded sequence, not a source
/// beat. The playback layer expands the selection onto a contiguous timeline
/// starting at the first performed bar, so the timeline bar maps back through
/// the performed sequence: `position = timeline_bar - first`, then
/// `performed[position % performed.len()]` for loops.
struct DiagnosisBarMap<'a> {
    bar_beats: f64,
    performed_bars: &'a [usize],
}

impl<'a> DiagnosisBarMap<'a> {
    fn new(bar_beats: f64, performed_bars: &'a [usize]) -> Option<Self> {
        if !bar_beats.is_finite() || bar_beats <= 0.0 || performed_bars.is_empty() {
            return None;
        }
        Some(Self {
            bar_beats,
            performed_bars,
        })
    }

    fn source_bar(&self, beat: f64) -> Option<usize> {
        if !beat.is_finite() {
            return None;
        }
        let timeline_bar = (beat.max(0.0) / self.bar_beats).floor() as usize;
        let first = *self.performed_bars.first()?;
        let position = timeline_bar.checked_sub(first)?;
        self.performed_bars
            .get(position % self.performed_bars.len())
            .copied()
    }
}

fn empty_bar_observation(bar: usize) -> BarObservation {
    BarObservation {
        bar,
        expected: 0,
        perfect: 0,
        good: 0,
        early: 0,
        late: 0,
        missed: 0,
        extra: 0,
        wrong_instrument: 0,
        matched_errors_ms: Vec::new(),
    }
}

fn record_bar_judgement(entry: &mut BarObservation, judgement: Judgement) {
    entry.expected += 1;
    match judgement {
        Judgement::Perfect => entry.perfect += 1,
        Judgement::Good | Judgement::OnTime => entry.good += 1,
        Judgement::Early => entry.early += 1,
        Judgement::Late => entry.late += 1,
        Judgement::Missed => entry.missed += 1,
        Judgement::Extra => entry.extra += 1,
        Judgement::WrongInstrument => entry.wrong_instrument += 1,
    }
}

/// Group canonical hit results into per-bar observations for diagnosis.
///
/// Extra hits carry no expected beat and stay in the attempt-level canonical
/// counts.
fn diagnosis_bar_observations(
    results: &[rudiment_core::HitResult],
    bar_beats: f64,
    performed_bars: &[usize],
) -> Vec<BarObservation> {
    let Some(bar_map) = DiagnosisBarMap::new(bar_beats, performed_bars) else {
        return Vec::new();
    };
    let mut bars: BTreeMap<usize, BarObservation> = BTreeMap::new();
    for result in results {
        let Some(bar) = result
            .expected_beat
            .and_then(|beat| bar_map.source_bar(beat))
        else {
            continue;
        };
        let entry = bars
            .entry(bar)
            .or_insert_with(|| empty_bar_observation(bar));
        record_bar_judgement(entry, result.judgement);
        if matches!(
            result.judgement,
            Judgement::Perfect
                | Judgement::Good
                | Judgement::OnTime
                | Judgement::Early
                | Judgement::Late
        ) && let Some(error) = result.error_ms
        {
            entry.matched_errors_ms.push(error);
        }
    }
    bars.into_values().collect()
}

/// Build the read-only attempt observation the diagnosis policy consumes.
fn diagnosis_observation(
    attempt: u64,
    exercise: &str,
    performed_bars: &[usize],
    conditions: PracticeConditions,
    bar_beats: f64,
    summary: &SessionSummary,
) -> AttemptObservation {
    let mut observation =
        AttemptObservation::new(attempt, exercise, performed_bars.to_vec(), conditions);
    observation.canonical =
        CanonicalAttemptResult::from_results(summary.expected, &summary.results);
    observation.bars = diagnosis_bar_observations(&summary.results, bar_beats, performed_bars);
    observation
}

/// Stable identity of a surfaced recommendation for persisted dismissal.
///
/// It mirrors the policy's own prompt key: the same exercise, section,
/// practice conditions and evidence digest never re-prompt after a dismissal,
/// while changed or worsening evidence produces a new key.
fn diagnosis_prompt_key(recommendation: &DiagnosisRecommendation) -> String {
    let evidence = &recommendation.evidence;
    format!(
        "{}|{}|{}|{}|{}",
        diagnosis_recommendation_identity(recommendation),
        evidence.failing_attempts,
        evidence.failed_required,
        evidence.wrong_instrument,
        evidence.extra,
    )
}

/// The part of a recommendation's identity that does not grow with every
/// further failing repetition: exercise, suggested section and the conditions
/// the evidence was performed under.
///
/// During one continuous loop run the evidence counts increase monotonically
/// while the weakness itself is unchanged. Dismissal is therefore remembered
/// by this stable identity for the rest of the run, so dismissing a suggestion
/// and continuing to loop does not bring it straight back.
fn diagnosis_recommendation_identity(recommendation: &DiagnosisRecommendation) -> String {
    let evidence = &recommendation.evidence;
    let conditions = evidence.conditions;
    let canonical = conditions.canonical;
    format!(
        "{}|{}|{}|{:.6}|{}|{:.9}|{:.9}|{:.6}|{:.6}|{:.6}",
        evidence.exercise,
        recommendation.range.start,
        recommendation.range.end,
        conditions.bpm,
        conditions.metronome.label(),
        conditions.practice_tolerance_ms,
        conditions.context_cap_ms,
        canonical.perfect_ms,
        canonical.good_ms,
        canonical.match_ms,
    )
}

/// Whether a surfaced recommendation is already dismissed.
///
/// The persisted key suppresses the exact evidence across reloads. The
/// run-scoped identity additionally suppresses the same section and conditions
/// while a continuous loop keeps producing more of the same evidence.
fn diagnosis_prompt_suppressed(
    recommendation: &DiagnosisRecommendation,
    persisted: Option<&str>,
    run_dismissed: Option<&str>,
) -> bool {
    persisted == Some(diagnosis_prompt_key(recommendation).as_str())
        || run_dismissed == Some(diagnosis_recommendation_identity(recommendation).as_str())
}

/// #362: what a settled focused-trial attempt should do with the running
/// seamless placeholder, if there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrialBoundaryAction {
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

fn trial_boundary_action(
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
fn trial_continues_after_attempt(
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
fn restore_trial_settings(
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
fn discard_trial_for_exercise_reset(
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
fn apply_metronome_support(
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
fn restore_metronome_support(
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
fn resolve_practice_tolerance(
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

fn confirmed_attempt_is_good(summary: &SessionSummary, tolerance: RepeatTolerance) -> bool {
    // A rest-only bar expects no notes, so it is a valid attempt that passes
    // exactly when the player stayed silent: every expected note (none) was
    // matched and no extra or wrong-instrument hit occurred. Requiring an
    // expected note would trap such a bar in Repeat-until-Good forever. A
    // bar with notes still has to match all of them, and the per-note
    // tolerance check below applies to the confirmed results.
    summary.matched == summary.expected
        && summary.extras == 0
        && summary.wrong_instrument == 0
        && summary
            .results
            .iter()
            .filter(|result| result.expected_id.is_some())
            .all(|result| match tolerance {
                RepeatTolerance::Relaxed => matches!(
                    result.judgement,
                    Judgement::Perfect | Judgement::Good | Judgement::Early | Judgement::Late
                ),
                RepeatTolerance::Standard => {
                    matches!(result.judgement, Judgement::Perfect | Judgement::Good)
                }
                RepeatTolerance::Strict => result.judgement == Judgement::Perfect,
            })
}

#[cfg(test)]
struct LiveTimingContext<'a> {
    session_start_ms: f64,
    bpm: f64,
    tempo_map: &'a [TempoChange],
    sequence: &'a BarSequence,
    latency_ms: f64,
    config: ScoringConfig,
}

#[cfg(test)]
fn live_judgement_for_hit(
    expected: &[ExpectedHit],
    matched_expected_ids: &mut HashSet<String>,
    observed: &ObservedHit,
    context: &LiveTimingContext<'_>,
) -> LiveJudgement {
    let actual_beat = beat_at_elapsed_ms(
        observed.timestamp_ms - context.latency_ms - context.session_start_ms,
        context.bpm,
        context.tempo_map,
    );
    let match_ms = context
        .config
        .match_ms
        .max(context.config.good_ms)
        .max(context.config.perfect_ms);
    let timing_error = |hit: &ExpectedHit| {
        observed.timestamp_ms
            - context.latency_ms
            - (context.session_start_ms
                + elapsed_ms_at_beat(hit.beat, context.bpm, context.tempo_map))
    };
    let nearest = expected
        .iter()
        .filter(|hit| {
            hit.instrument == observed.instrument && !matched_expected_ids.contains(&hit.id)
        })
        .filter_map(|hit| {
            let error = timing_error(hit);
            (error.is_finite() && error.abs() <= match_ms).then_some((hit, error))
        })
        .min_by(|(left_hit, left_error), (right_hit, right_error)| {
            left_error
                .abs()
                .total_cmp(&right_error.abs())
                .then_with(|| left_hit.beat.total_cmp(&right_hit.beat))
        });

    if let Some((hit, error_ms)) = nearest {
        matched_expected_ids.insert(hit.id.clone());
        let judgement = context.config.classify(error_ms);
        return LiveJudgement {
            expected_id: Some(display_expected_id(&hit.id)),
            iteration: hit
                .id
                .rsplit_once("-loop")
                .and_then(|(_, suffix)| suffix.parse::<usize>().ok())
                .and_then(|value| value.checked_sub(1)),
            expected_beat: Some(context.sequence.display_beat(hit.beat)),
            actual_beat: Some(context.sequence.display_beat(actual_beat)),
            instrument: observed.instrument,
            judgement,
            error_ms,
            excellent: judgement == Judgement::Perfect,
            note_score: context.config.note_score(error_ms),
            event_id: Some(format!("{:.3}", observed.timestamp_ms)),
            confirmed: false,
        };
    }

    let wrong_instrument = expected.iter().any(|hit| {
        hit.instrument != observed.instrument
            && !matched_expected_ids.contains(&hit.id)
            && timing_error(hit).abs() <= match_ms
    });
    LiveJudgement {
        expected_id: None,
        iteration: None,
        expected_beat: None,
        actual_beat: Some(
            context
                .sequence
                .display_beat(actual_beat.max(context.sequence.origin())),
        ),
        instrument: observed.instrument,
        judgement: if wrong_instrument {
            Judgement::WrongInstrument
        } else {
            Judgement::Extra
        },
        error_ms: 0.0,
        excellent: false,
        note_score: 0.0,
        event_id: Some(format!("{:.3}", observed.timestamp_ms)),
        confirmed: false,
    }
}

fn persist_settings(settings: Settings, error: RwSignal<Option<String>>) {
    match serde_wasm_bindgen::to_value(&settings) {
        Ok(value) => spawn_local(async move {
            if let Err(failure) = JsFuture::from(save_settings(value)).await {
                error.set(Some(format!(
                    "Settings could not be saved: {}",
                    failure
                        .as_string()
                        .unwrap_or_else(|| format!("{failure:?}"))
                )));
            }
        }),
        Err(failure) => error.set(Some(format!("Settings could not be saved: {failure}"))),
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

fn restore_library_focus() {
    if let Some(button) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("midi-library-trigger"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

fn focus_library_close() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("midi-library-close"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

fn restore_learning_paths_focus() {
    if let Some(button) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("learning-paths-trigger"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

fn focus_learning_paths_close() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("learning-paths-close"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

/// Loads a canonical built-in exercise chosen from a learning path through the
/// exact same shared bundle-loading mechanism the library uses, closing the
/// learning-paths modal without starting playback (issue 166). The initiating
/// path is recorded so the result dialog can show path context (issue 167).
/// Issue 180: loading a step also keeps that pathway as the active context, so
/// the highlighted trigger and roadmap survive practising individual exercises.
fn load_bundled_path_step(
    path_id: &'static str,
    exercise_id: &'static str,
    learning_paths_open: RwSignal<bool>,
    learning_paths_detail: RwSignal<bool>,
    pending_path_load: RwSignal<Option<String>>,
    active_pathway: RwSignal<Option<String>>,
) {
    learning_paths_open.set(false);
    learning_paths_detail.set(false);
    restore_learning_paths_focus();
    pending_path_load.set(Some(path_id.to_string()));
    active_pathway.set(Some(path_id.to_string()));
    let url = format!("public/exercises/rudiments/{exercise_id}.mid");
    let title = learning_paths::catalogue_entry(exercise_id)
        .map(|entry| entry.title.clone())
        .unwrap_or_else(|| exercise_id.to_string());
    let display_name = format!("{title}.mid");
    load_bundled_from_library(&url, &display_name, exercise_id);
}

/// Brings one roadmap step into view inside the learning-paths modal after the
/// modal has rendered, without scrolling the page behind the modal: only the
/// modal's own scroll container is moved, mirroring `scrollIntoView(nearest)`.
fn scroll_learning_path_step_into_view(position: usize) {
    let callback = Closure::once_into_js(move || {
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        let Some(list) = document
            .get_element_by_id("learning-path-step-list")
            .and_then(|element| element.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let Some(step) = document
            .get_element_by_id(&format!("learning-path-step-{position}"))
            .and_then(|element| element.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let list_rect = list.get_bounding_client_rect();
        let step_rect = step.get_bounding_client_rect();
        let top = step_rect.top() - list_rect.top() + list.scroll_top() as f64;
        let bottom = top + step_rect.height();
        if top < list.scroll_top() as f64 {
            list.set_scroll_top(top.round() as i32);
        } else if bottom > list.scroll_top() as f64 + list.client_height() as f64 {
            list.set_scroll_top((bottom - list.client_height() as f64).round() as i32);
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

fn focus_import_delete(hash: String) {
    let callback = Closure::once_into_js(move || {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id(&format!("delete-import-{hash}")))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

fn focus_import_delete_cancel() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("import-delete-cancel"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

fn dismiss_import_delete(pending_import_delete: RwSignal<Option<(String, String)>>, hash: String) {
    pending_import_delete.set(None);
    focus_import_delete(hash);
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

fn focus_reset_exercise_cancel() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("reset-exercise-cancel"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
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

/// Shared holder for a self-rechaining `setTimeout` callback closure.
type TimeoutClosureHolder = Rc<RefCell<Option<Closure<dyn Fn()>>>>;

/// Issue 181: drives the automatic-advancement countdown armed for a
/// three-star pathway result. The chain ticks the visible remaining seconds
/// and fires the shared advancement exactly once when the deadline passes.
/// `token`/`generation` are the cancellation mechanism: any manual selection,
/// pause, dismissal or new exercise load bumps the token, so a pending tick
/// sees a superseded generation and stops without firing — the countdown and
/// the manual action can therefore never advance twice.
fn schedule_path_advance_tick(
    deadline_ms: f64,
    generation: u64,
    token: Rc<Cell<u64>>,
    remaining: RwSignal<Option<f64>>,
    fire: Rc<dyn Fn()>,
) {
    let holder: TimeoutClosureHolder = Rc::new(RefCell::new(None));
    let tick: Closure<dyn Fn()> = {
        let holder = holder.clone();
        let fire = fire.clone();
        Closure::new(move || {
            if token.get() != generation {
                return;
            }
            let now = performance_now_ms();
            if now >= deadline_ms {
                remaining.set(None);
                fire();
                return;
            }
            remaining.set(Some((deadline_ms - now) / 1000.0));
            if let Some(window) = web_sys::window() {
                let callback = holder
                    .borrow()
                    .as_ref()
                    .map(|closure| closure.as_ref().unchecked_ref::<Function>().clone());
                if let Some(callback) = callback {
                    let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                        &callback,
                        PATH_ADVANCE_TICK_MS,
                    );
                }
            }
        })
    };
    *holder.borrow_mut() = Some(tick);
    if let Some(window) = web_sys::window() {
        let callback = holder
            .borrow()
            .as_ref()
            .map(|closure| closure.as_ref().unchecked_ref::<Function>().clone());
        if let Some(callback) = callback {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&callback, 0);
        }
    }
}

/// The guided-latency-calibration surface. It belongs to the first-run
/// onboarding/MIDI setup page (issue 286); the duplicate metronome-popover
/// copy was removed in issue 345. It is mounted only while onboarding is open,
/// so no duplicate live regions, DOM ids or test selectors coexist. The
/// audible cue timers own the visible count-in and measurement ordinals;
/// matched hits, closed windows and statistics stay in the session and never
/// move the counters.
#[component]
fn CalibrationSection(
    latency_ms: RwSignal<f64>,
    calibration_stage: RwSignal<CalibrationStage>,
    calibration_pulse: RwSignal<usize>,
    calibration_count_in_left: RwSignal<usize>,
    calibration_cue_number: RwSignal<usize>,
    calibration_result: RwSignal<Option<CalibrationOutcome>>,
    calibration_error: RwSignal<Option<String>>,
    start: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    apply: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    retry: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    cancel: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    reset: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    save_manual: StoredValue<Rc<dyn Fn()>, LocalStorage>,
) -> impl IntoView {
    view! {
      <p class="help">"Listen to the clicks and strike your snare on each beat — or press J to follow along with the keyboard. After a four-beat count-in, ten beats are measured. This tunes the offset for your current listening setup (speakers or headphones) and MIDI input, so recalibrate when either changes. It is a practical alignment offset, not a hardware latency measurement."</p>
      <strong class="cal-value">{move || format!("{:+.0} ms",latency_ms.get())}</strong>
      <Show when=move || calibration_stage.get()==CalibrationStage::Idle && calibration_result.get().is_none()>
        <div class="button-row">
          <button on:click=move |_|{let start=start.get_value();start();}>"Start guided calibration"</button>
          <button on:click=move |_|{let reset=reset.get_value();reset();}>"Reset"</button>
        </div>
      </Show>
      <Show when=move || calibration_error.get().is_some()>
        <p class="cal-warning" role="alert">{move || calibration_error.get().unwrap_or_default()}</p>
      </Show>
      <Show when=move || matches!(calibration_stage.get(),CalibrationStage::Preparing|CalibrationStage::CountIn|CalibrationStage::Practice|CalibrationStage::Measuring)>
        <div class="cal-status" aria-live="polite">
          <span class=move || format!("cal-beat {}",if calibration_pulse.get().is_multiple_of(2){"cal-pulse-a"}else{"cal-pulse-b"})>
            {move || match calibration_stage.get(){
              CalibrationStage::CountIn=>calibration_count_in_left.get().to_string(),
              // The two settling cues are an internal measurement detail
              // (issue 286): unnumbered pulses carrying the same concise
              // instruction as the measured phase, then the measurement
              // sequence 1/10 through 10/10 driven by the cue timers.
              CalibrationStage::Practice=>"·".to_string(),
              CalibrationStage::Measuring=>calibration_cue_number.get().to_string(),
              _=>"·".to_string(),
            }}
          </span>
          <div class="cal-copy">
            <span class="cal-label">{move || match calibration_stage.get(){
              CalibrationStage::Preparing=>"Preparing audio…".to_string(),
              CalibrationStage::CountIn=>"Get ready — listen for the count-in".to_string(),
              CalibrationStage::Practice=>"Strike on each click".to_string(),
              CalibrationStage::Measuring=>format!("Calibrating {}/{}",calibration_cue_number.get(),CAL_MEASURED_BEATS),
              _=>String::new(),
            }}</span>
            <small class="help">"Strike on each click; the click is the timing reference."</small>
          </div>
          <button aria-label="Cancel calibration" on:click=move |_|{let cancel=cancel.get_value();cancel();}>"Cancel"</button>
        </div>
      </Show>
      <Show when=move || calibration_result.get().is_some()>
        <div class="cal-result">
          <Show when=move || calibration_result.get().is_some_and(|outcome|outcome.consistent)>
            <div>
              <strong class="cal-suggested">{move || {let outcome=calibration_result.get().unwrap_or_default();format!("{:+.0} ms",outcome.suggested_offset_ms.unwrap_or(0.0))}}</strong>
              <p class="help">{move || {let outcome=calibration_result.get().unwrap_or_default();format!("From {} of {} measured beats · {} missed · {} rejected as outliers · {} uncounted extra hits. Timing is consistent — apply this offset?",outcome.valid,CAL_MEASURED_BEATS,outcome.missed,outcome.rejected,outcome.extras)}}</p>
            </div>
            <div class="button-row">
              <button on:click=move |_|{let apply=apply.get_value();apply();}>"Apply offset"</button>
              <button on:click=move |_|{let retry=retry.get_value();retry();}>"Retry calibration"</button>
              <button on:click=move |_|{let cancel=cancel.get_value();cancel();}>"Cancel calibration"</button>
            </div>
          </Show>
          <Show when=move || calibration_result.get().is_some_and(|outcome|!outcome.consistent)>
            <div>
              <p class="cal-warning" role="alert">"Results inconsistent — try again."</p>
              <p class="help">{move || {let outcome=calibration_result.get().unwrap_or_default();format!("Only {} of {} measured beats were usable · {} missed · {} rejected · {} extra hits. Your saved offset is unchanged.",outcome.valid+outcome.rejected,CAL_MEASURED_BEATS,outcome.missed,outcome.rejected,outcome.extras)}}</p>
            </div>
            <div class="button-row">
              <button on:click=move |_|{let retry=retry.get_value();retry();}>"Retry calibration"</button>
              <button on:click=move |_|{let cancel=cancel.get_value();cancel();}>"Cancel calibration"</button>
            </div>
          </Show>
        </div>
      </Show>
      <label>"Manual offset"<input type="range" min="-200" max="200" step="1" prop:value=move || latency_ms.get() on:input=move |event|{latency_ms.set(event_target_value(&event).parse().unwrap_or(0.0));let save=save_manual.get_value();save();}/></label>
    }
}

/// A pending MIDI Learn target belongs to the setup surface that armed it.
/// Closing setup must disarm it so a later ordinary hit cannot silently
/// rewrite a mapping (issue 310).
fn midi_learn_disarmed_by_close(previous: bool, current: bool) -> bool {
    previous && !current
}

/// The one MIDI configuration surface on the startup setup page. It renders
/// the connection state, device selection, pad mapping and diagnostics, and
/// can retry the connection.
#[component]
fn MidiConfigSection(
    midi_status: RwSignal<String>,
    midi_ports: RwSignal<Vec<MidiPort>>,
    selected_midi: RwSignal<Option<String>>,
    midi_learn: RwSignal<Option<Instrument>>,
    midi_bindings: RwSignal<Vec<MidiBinding>>,
    diagnostics: RwSignal<Vec<DiagnosticEntry>>,
    stamp_audit: RwSignal<Option<StampAuditSummary>>,
    midi_wrapper_version: RwSignal<Option<String>>,
    diagnostics_ring: Rc<RefCell<VecDeque<DiagnosticSample>>>,
    diagnostics_observers: RwSignal<usize>,
    surface_open: RwSignal<bool>,
    connect: Rc<dyn Fn()>,
) -> impl IntoView {
    let connect_retry = connect.clone();
    // This section's diagnostics view only observes while its containing
    // surface (the startup setup page) is open and the diagnostics
    // disclosure is expanded. The shared observer count gates the reactive
    // publication in the MIDI callback; when observation starts, the visible
    // list is seeded from the bounded non-reactive ring so reopening shows the
    // traffic received while every view was hidden.
    let details_open = RwSignal::new(false);
    let observing_view = RwSignal::new(false);
    let observing = Arc::new(AtomicBool::new(false));
    Effect::new({
        let observing = observing.clone();
        move |_| {
            let shown = surface_open.get() && details_open.get();
            if observing.load(Ordering::Relaxed) != shown {
                observing.store(shown, Ordering::Relaxed);
                observing_view.set(shown);
                diagnostics_observers.update(|count| {
                    if shown {
                        *count += 1;
                    } else {
                        *count = count.saturating_sub(1);
                    }
                });
                if shown {
                    publish_ring_snapshot(
                        &diagnostics,
                        &stamp_audit,
                        &mut diagnostics_ring.borrow_mut(),
                    );
                }
            }
        }
    });
    on_cleanup({
        let observing = observing.clone();
        move || {
            if observing.swap(false, Ordering::Relaxed) {
                diagnostics_observers.update(|count| *count = count.saturating_sub(1));
            }
        }
    });
    view! {
      <div class="midi-config">
        <p class="midi-state">{move || midi_status.get()}</p>
        <button class="midi-retry" on:click=move |_|connect_retry()>"Retry connection"</button>
        <label class=move || if midi_ports.get().is_empty(){"hidden"}else{""}>"Input device"<select prop:value=move || selected_midi.get().unwrap_or_default() on:change=move |event|select_midi(&event_target_value(&event))><option value="" disabled=true hidden=true>"Choose a MIDI input"</option>{move || midi_ports.get().into_iter().map(|port|view!{<option value=port.id.clone()>{format!("{} · {}",port.manufacturer,port.name)}</option>}).collect_view()}</select></label>
        <div class="learn-card midi-mapping-card">
          <strong>{move || midi_learn.get().map(|instrument|format!("Hit your {} now…",instrument_label(instrument))).unwrap_or_else(||"Quick MIDI Learn".into())}</strong>
          <p class="help">"Map each pad independently. Unchanged General MIDI notes remain available as fallbacks."</p>
          <For
            each=move || vec![Instrument::Kick,Instrument::Snare,Instrument::ClosedHat,Instrument::OpenHat,Instrument::Tom1,Instrument::Tom2,Instrument::Tom3,Instrument::Crash,Instrument::Ride]
            key=|instrument|*instrument as u8
            children=move |instrument|{
              view!{
                <div class="midi-mapping-row">
                  <span>{move || midi_bindings.get().iter().find(|binding|binding.instrument==instrument).map(|binding|format!("{} · note {}, channel {}",instrument_label(instrument),binding.note,binding.channel)).unwrap_or_else(||format!("{} · General MIDI",instrument_label(instrument)))}</span>
                  <button aria-label=format!("Learn {}",instrument_label(instrument)) on:click=move |_|{
                    midi_learn.set(Some(instrument));
                  }>{move || if midi_learn.get()==Some(instrument){"Listening…"}else{"Learn"}}</button>
                </div>
              }
            }
          />
        </div>
        <details class="midi-diagnostics" on:toggle=move |event|{let open=event.target().and_then(|target|target.dyn_into::<web_sys::HtmlDetailsElement>().ok()).map(|details|details.open()).unwrap_or(false);details_open.set(open);}><summary>"MIDI diagnostics"</summary><div class="diagnostics">{move || if !observing_view.get()||diagnostics.get().is_empty(){view!{<p>"No MIDI messages received yet."</p>}.into_any()}else{view!{<p class="midi-stamp-audit">{move || format_stamp_audit_line(midi_wrapper_version.get().as_deref(), stamp_audit.get())}</p><For each=move || diagnostics.get() key=|entry|entry.id children=move |entry|view!{<code>{entry.line.clone()}</code>}/>}.into_any()}}</div></details>
      </div>
    }
}

#[component]
fn TempoNumberInput(
    bpm: RwSignal<f64>,
    change_tempo: Rc<dyn Fn(f64)>,
    save: Rc<dyn Fn()>,
    bpm_display: NodeRef<leptos::html::Input>,
) -> impl IntoView {
    let tempo_input = change_tempo.clone();
    let tempo_enter = change_tempo.clone();
    let tempo_commit = change_tempo;
    let save_input = save.clone();
    let save_enter = save.clone();
    let save_commit = save;
    view! {
      <input
        aria-label="Tempo in BPM"
        title=format!("Type a tempo from {} to {} BPM", TEMPO_MIN, TEMPO_MAX)
        type="number"
        inputmode="numeric"
        min=format!("{TEMPO_MIN}")
        max=format!("{TEMPO_MAX}")
        step="1"
        node_ref=bpm_display
        prop:value=move || bpm.get().round().to_string()
        on:focus=move |event|{event_target::<web_sys::HtmlInputElement>(&event).select();}
        on:input=move |event|{
          if let Ok(value)=event_target_value(&event).parse::<f64>() && (TEMPO_MIN..=TEMPO_MAX).contains(&value){
            tempo_input(value.round());save_input();
          }
        }
        on:keydown=move |event: web_sys::KeyboardEvent|{
          if event.key()=="Enter" {
            event.prevent_default();
            event.stop_propagation();
            let input=event_target::<web_sys::HtmlInputElement>(&event);
            let value=Tempo::clamped(input.value().parse::<f64>().ok().filter(|value|value.is_finite()).unwrap_or_else(||bpm.get_untracked()).round()).bpm();
            tempo_enter(value);input.set_value(&bpm.get_untracked().round().to_string());save_enter();
          }
        }
        on:change=move |event|{
          let input=event_target::<web_sys::HtmlInputElement>(&event);
          let value=Tempo::clamped(input.value().parse::<f64>().ok().filter(|value|value.is_finite()).unwrap_or_else(||bpm.get_untracked()).round()).bpm();
          tempo_commit(value);input.set_value(&bpm.get_untracked().round().to_string());save_commit();
        }
      />
    }
}

#[component]
fn TempoSlider(
    bpm: RwSignal<f64>,
    change_tempo: Rc<dyn Fn(f64)>,
    save: Rc<dyn Fn()>,
    bpm_display: NodeRef<leptos::html::Input>,
    // #238: the selected exercise's default tempo, marked on the slider and
    // offered as the reset target.
    default_bpm: Memo<f64>,
    // Pointer drags and taps snap to `TEMPO_SLIDER_SNAP`; keyboard input keeps
    // 1 BPM steps so fine-adjusted values stay reachable on the slider itself.
    snap: bool,
) -> impl IntoView {
    let tempo_input = change_tempo.clone();
    let tempo_commit = change_tempo.clone();
    let save_input = save.clone();
    let save_commit = save.clone();
    // #238: the exercise's default tempo is marked on the slider and the
    // default label doubles as the reset control. The marker is reactive only
    // in the loaded exercise (`default_bpm`), so changing, adapting or
    // retiming the current tempo never moves or rewrites it. When the current
    // tempo matches the default the label says so explicitly instead of
    // relying on the marker's position or colour alone.
    let reset_default = change_tempo.clone();
    let save_default = save_input.clone();
    // The BPM value beside the slider must follow the thumb live. The reactive
    // `prop:value` bindings already track `bpm`, but dragging was observed
    // leaving displays stale (#18), so input/change events also mirror the
    // authoritative tempo into both displays. Reading `bpm` after
    // `change_tempo` keeps the mirrors desync-safe: when tempo changes are
    // suppressed (adaptive sessions) or clamped, the unchanged tempo is
    // mirrored instead of the raw slider position.
    let mirror_display = move || {
        if let Some(display) = bpm_display.get() {
            display.set_value(&bpm.get_untracked().round().to_string());
        }
    };
    let mirror_on_input = mirror_display;
    // Tracks whether the live input event stream comes from a pointer
    // interaction so only drags and taps snap; the next change, keydown or
    // pointercancel closes it.
    let pointer_active = Rc::new(Cell::new(false));
    let pointer_down = pointer_active.clone();
    let pointer_input = pointer_active.clone();
    let pointer_key = pointer_active.clone();
    let pointer_cancelled = pointer_active.clone();
    let pointer_change = pointer_active;
    let snap_input = move |raw: f64| {
        if snap {
            (raw / TEMPO_SLIDER_SNAP).round() * TEMPO_SLIDER_SNAP
        } else {
            raw
        }
    };
    let snap_commit = snap_input;
    // #238: the exercise's default tempo is marked on the slider and the
    // default label doubles as the reset control. The marker is reactive only
    // in the loaded exercise (`default_bpm`), so changing, adapting or
    // retiming the current tempo never moves or rewrites it. When the current
    // tempo matches the default the label says so explicitly instead of
    // relying on the marker's position or colour alone.
    // #488: emphasise the reset control only when it would change the tempo.
    // At the default it stays subdued; above or below it uses the bright style.
    let at_default = move || bpm.get().round() == default_bpm.get();
    view! {
      <div class="tempo-slider-wrap">
        <span
          class="tempo-default-tick"
          aria-hidden="true"
          style=move || format!("--tempo-default-ratio:{:.6}", ((default_bpm.get()-TEMPO_MIN)/(TEMPO_MAX-TEMPO_MIN)).clamp(0.0,1.0))
        ></span>
        <input
        type="range"
        class="tempo-slider"
        aria-label="Tempo slider"
        title=move || format!("Drag to change tempo from {} to {} BPM", TEMPO_MIN, TEMPO_MAX)
        min=format!("{TEMPO_MIN}")
        max=format!("{TEMPO_MAX}")
        step="1"
        prop:value=move || bpm.get().round().to_string()
        on:pointerdown=move |_|{pointer_down.set(true);}
        on:pointercancel=move |_|{pointer_cancelled.set(false);}
        on:keydown=move |_|{pointer_key.set(false);}
        on:input=move |event|{
          let input=event_target::<web_sys::HtmlInputElement>(&event);
          if let Ok(raw)=event_target_value(&event).parse::<f64>() {
            let value=if pointer_input.get(){snap_input(raw.round())}else{raw.round()};
            tempo_input(value);save_input();
            let applied=bpm.get_untracked().round().to_string();
            input.set_value(&applied);mirror_on_input();
          }
        }
        on:change=move |event|{
          let was_pointer=pointer_change.get();pointer_change.set(false);
          let input=event_target::<web_sys::HtmlInputElement>(&event);
          let raw=input.value().parse::<f64>().ok().filter(|value|value.is_finite()).unwrap_or_else(||bpm.get_untracked()).round();
          let value=if was_pointer{snap_commit(raw)}else{raw};
          tempo_commit(value);
          let applied=bpm.get_untracked().round().to_string();
          input.set_value(&applied);mirror_display();save_commit();
        }
      />
        <button
          type="button"
          class=move || if at_default(){"tempo-default-reset"}else{"tempo-default-reset is-away-from-default"}
          title=move || format!("Set tempo to the exercise default of {:.0} BPM", default_bpm.get())
          on:click=move |_|{reset_default(default_bpm.get_untracked());save_default();}
        >
          {move || format!("Default: {:.0} BPM", default_bpm.get())}
        </button>
      </div>
    }
}

// #54: the metronome pop-up gives tempo its own full-width section at the
// bottom (slider that snaps to 5 BPM plus -/+ buttons for 1 BPM precision),
// while the Settings drawer keeps its compact tempo field. Both edit the same
// `bpm` signal through `change_tempo`, so persistence and playback behave
// identically.
#[component]
fn TempoControl(
    bpm: RwSignal<f64>,
    change_tempo: Rc<dyn Fn(f64)>,
    save: Rc<dyn Fn()>,
    default_bpm: Memo<f64>,
    popup: bool,
) -> impl IntoView {
    let bpm_display = NodeRef::<leptos::html::Input>::new();
    if popup {
        let step_down = change_tempo.clone();
        let step_up = change_tempo.clone();
        let slider_tempo = change_tempo.clone();
        let save_down = save.clone();
        let save_up = save.clone();
        let slider_save = save.clone();
        let number_display = bpm_display;
        view! {
          <div class="metronome-tempo">
            <div class="metronome-tempo-head">
              <span class="metronome-tempo-label">"Tempo"</span>
            </div>
            <div class="metronome-tempo-adjust">
              <button type="button" class="metronome-tempo-step" aria-label="Decrease tempo by 1 BPM" title="Decrease tempo by 1 BPM"
                prop:disabled=move || { Tempo::clamped(bpm.get()).is_at_min() }
                on:click=move |_|{step_down(Tempo::clamped(bpm.get_untracked()).adjusted(-1.0).bpm());save_down();}
              >"−"</button>
              <div class="metronome-tempo-value">
                <TempoNumberInput bpm=bpm change_tempo=change_tempo save=save bpm_display=number_display/>
                <span>"BPM"</span>
              </div>
              <button type="button" class="metronome-tempo-step" aria-label="Increase tempo by 1 BPM" title="Increase tempo by 1 BPM"
                prop:disabled=move || { Tempo::clamped(bpm.get()).is_at_max() }
                on:click=move |_|{step_up(Tempo::clamped(bpm.get_untracked()).adjusted(1.0).bpm());save_up();}
              >"+"</button>
            </div>
            <TempoSlider bpm=bpm change_tempo=slider_tempo save=slider_save bpm_display=bpm_display default_bpm=default_bpm snap=true/>
          </div>
        }
        .into_any()
    } else {
        view! {
          <div class="tempo-field"><span>"Tempo (BPM)"</span>
            <div class="tempo-value">
              <TempoNumberInput bpm=bpm change_tempo=change_tempo.clone() save=save.clone() bpm_display=bpm_display/>
              <span>"BPM"</span>
            </div>
            <TempoSlider bpm=bpm change_tempo=change_tempo save=save bpm_display=bpm_display default_bpm=default_bpm snap=false/>
          </div>
        }
        .into_any()
    }
}

#[component]
fn MetronomeEnabledToggle(metronome: RwSignal<bool>, save: Rc<dyn Fn()>) -> impl IntoView {
    view! {
      <label class="toggle-row metronome-enabled"><span>"Click during exercise"</span><input type="checkbox" prop:checked=move || metronome.get() on:change=move |event|{metronome.set(event_target_checked(&event));save();}/></label>
    }
}

#[component]
fn MetronomeSharedFields(
    count_in: RwSignal<u8>,
    subdivision: RwSignal<u8>,
    timbre: RwSignal<String>,
    error: RwSignal<Option<String>>,
    click_volume: RwSignal<f64>,
    snare_volume: RwSignal<f64>,
    snare_muted: RwSignal<bool>,
    save: Rc<dyn Fn()>,
) -> impl IntoView {
    let save_count = save.clone();
    let save_subdivision = save.clone();
    let save_timbre = save.clone();
    view! {
      <label class="metronome-count-in">"Count-in"<select prop:value=move || count_in.get().to_string() on:change=move |event|{count_in.set(CountIn::from_stored(event_target_value(&event).parse().unwrap_or(1)).stored());save_count();}><option value="0">"Off"</option><option value="3">"Half bar"</option><option value="1">"1 bar"</option><option value="2">"2 bars"</option></select></label>
      <label class="metronome-subdivision">"Subdivision"<select prop:value=move || subdivision.get().to_string() on:change=move |event|{subdivision.set(Subdivision::from_stored(event_target_value(&event).parse().unwrap_or(1)).steps());save_subdivision();}><option value="1">"Quarter notes"</option><option value="2">"Eighth notes"</option><option value="4">"Sixteenth notes"</option></select></label>
      <label class="metronome-timbre">"Click timbre"<div class="inline-select"><select prop:value=move || timbre.get() on:change=move |event|{timbre.set(event_target_value(&event));save_timbre();}><option value="woodblock">"Warm woodblock"</option><option value="crisp">"Crisp click"</option><option value="cowbell">"Cowbell"</option></select><button type="button" on:click=move |_|{
        error.set(None);
        let promise=preview_click(&timbre.get_untracked());
        spawn_local(async move{
          if let Err(detail)=JsFuture::from(promise).await{
            let detail=detail.as_string().unwrap_or_else(||format!("{detail:?}"));
            error.set(Some(format!("Metronome preview failed: {detail}")));
          }
        });
      }>"Preview"</button></div></label>
      <small role="alert" class=move || if error.get().is_some(){"metronome-preview-error"}else{"metronome-preview-error hidden"}>{move || error.get().unwrap_or_default()}</small>
      <label class="metronome-volume">"Metronome volume"<input type="range" min="0" max="1" step="0.01" prop:value=move || click_volume.get() on:input=move |event|{let value=event_target_value(&event).parse().unwrap_or(0.72);click_volume.set(value);set_volumes(if snare_muted.get_untracked(){0.0}else{snare_volume.get_untracked()},value);save();}/></label>
    }
}

#[component]
fn MetronomeSettings(
    bpm: RwSignal<f64>,
    count_in: RwSignal<u8>,
    subdivision: RwSignal<u8>,
    timbre: RwSignal<String>,
    metronome: RwSignal<bool>,
    click_volume: RwSignal<f64>,
    snare_volume: RwSignal<f64>,
    snare_muted: RwSignal<bool>,
    error: RwSignal<Option<String>>,
    change_tempo: Rc<dyn Fn(f64)>,
    save: Rc<dyn Fn()>,
    // #238: the selected exercise's default tempo, shown and marked in both
    // metronome settings surfaces.
    default_bpm: Memo<f64>,
    // The metronome pop-up places the tempo control in its own full-width
    // section at the bottom; the Settings drawer keeps the compact field.
    popup: bool,
) -> impl IntoView {
    if popup {
        view! {
          <MetronomeEnabledToggle metronome=metronome save=save.clone()/>
          <MetronomeSharedFields count_in=count_in subdivision=subdivision timbre=timbre error=error click_volume=click_volume snare_volume=snare_volume snare_muted=snare_muted save=save.clone()/>
          <small class="metronome-scheduling-help">"Count-in applies on the next start; subdivision, timbre and click enablement on the next start or resume."</small>
          <TempoControl bpm=bpm change_tempo=change_tempo.clone() save=save.clone() default_bpm=default_bpm popup=true/>
        }
        .into_any()
    } else {
        view! {
          <MetronomeEnabledToggle metronome=metronome save=save.clone()/>
          <TempoControl bpm=bpm change_tempo=change_tempo.clone() save=save.clone() default_bpm=default_bpm popup=false/>
          <MetronomeSharedFields count_in=count_in subdivision=subdivision timbre=timbre error=error click_volume=click_volume snare_volume=snare_volume snare_muted=snare_muted save=save.clone()/>
          <small class="metronome-scheduling-help">"Count-in applies on the next start; subdivision, timbre and click enablement on the next start or resume."</small>
        }
        .into_any()
    }
}

/// Counts returned by the bridge after a history import merge (issue 463).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct HistoryImportSummary {
    added: usize,
    updated: usize,
    unchanged: usize,
    file_name: String,
    schema_version: u32,
}

/// Message of a rejected JS promise, whether it rejected with a string or an
/// Error object.
fn js_error_message(error: &JsValue) -> String {
    error
        .as_string()
        .or_else(|| {
            js_sys::Reflect::get(error, &JsValue::from_str("message"))
                .ok()
                .and_then(|message| message.as_string())
        })
        .unwrap_or_else(|| format!("{error:?}"))
}

/// Reads the session index in bounded pages and publishes the compact records.
///
/// Issue 380 revision: each page is a small JS array; every record is
/// deserialised, compacted and dropped before the next one, so legacy inline
/// detail is never held for the whole store at once. Reused after a history
/// import so the views see the merged store without a reload.
async fn reload_history(
    history: RwSignal<Vec<SessionRecord>>,
    incomplete_history: RwSignal<usize>,
    warm_up_history_ready: RwSignal<bool>,
) {
    const SESSION_PAGE_SIZE: usize = 20;
    let mut items = Vec::new();
    let mut total = 0usize;
    let mut after: Option<String> = None;
    loop {
        let Ok(value) = JsFuture::from(load_session_page(after.clone(), SESSION_PAGE_SIZE)).await
        else {
            break;
        };
        let records = Array::from(&value);
        let count = records.length() as usize;
        if count == 0 {
            break;
        }
        total += count;
        for record in records.iter() {
            if let Ok(parsed) = serde_wasm_bindgen::from_value::<SessionRecord>(record) {
                items.push(parsed.into_compact());
            }
        }
        let last_id = records.iter().last().and_then(|record| {
            js_sys::Reflect::get(&record, &JsValue::from_str("id"))
                .ok()
                .and_then(|id| id.as_string())
        });
        if count < SESSION_PAGE_SIZE {
            break;
        }
        match last_id {
            Some(id) => after = Some(id),
            None => break,
        }
    }
    incomplete_history.set(total.saturating_sub(items.len()));
    items.sort_by(|left, right| {
        left.ended_at
            .cmp(&right.ended_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    history.set(items);
    warm_up_history_ready.set(true);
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
    let timbre = RwSignal::new("woodblock".to_string());
    let metronome = RwSignal::new(true);
    let click_volume = RwSignal::new(0.72);
    let snare_volume = RwSignal::new(0.72);
    let snare_muted = RwSignal::new(false);
    let snare_reference_mode = RwSignal::new("hits".to_string());
    let app_mode = RwSignal::new(AppMode::Practice);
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
    // The brief phase announcement (issue 208), shown only while the
    // configured count-in precedes the upcoming attempt and cleared the
    // moment the transport starts running so it never obscures playing notes
    // or adds playback delay.
    let adaptive_splash = RwSignal::new(None::<AdaptiveSplash>);
    // Diagnostic-only explanation preview (`?coach-preview=<Code>`): it feeds
    // a real policy decision into the ordinary status/splash rendering and is
    // dormant without the parameter. It never touches practice state or saved
    // settings.
    let coach_preview = coach_preview_code().and_then(coach_preview_status);
    let coach_preview_active = coach_preview.is_some();
    // The splash signal is cleared by the ordinary session lifecycle, so the
    // preview keeps its own immutable announcement as a dormant fallback.
    let coach_preview_splash = coach_preview.as_ref().map(AdaptiveSplash::from_status);
    let coach_preview_codes = ExplanationCode::ALL
        .iter()
        .map(|code| code.as_str())
        .collect::<Vec<_>>()
        .join(",");
    if let Some(status) = coach_preview {
        adaptive_status.set(Some(status));
    }
    let adaptive_original_bpm = RwSignal::new(60.0);
    let adaptive_original_loops = RwSignal::new(1u8);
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
    // Metronome conditions captured when the current run was launched. The
    // click is scheduled at launch, so an attempt must be observed with what
    // it actually played even if support changes while it is still running.
    let run_metronome = Rc::new(Cell::new(diagnosis_metronome_support(
        metronome.get_untracked(),
        subdivision.get_untracked(),
    )));
    // A retained attempt's launch-time metronome, set just before its drained
    // summary is handed to the advance callback.
    let drained_metronome: Rc<Cell<Option<MetronomeSupport>>> = Rc::new(Cell::new(None));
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
    let displayed_result = Signal::derive(move || historical_result.get().or_else(|| result.get()));
    let history = RwSignal::new(Vec::<SessionRecord>::new());
    let warm_up_active = RwSignal::new(false);
    let pending_warm_up_load = RwSignal::new(false);
    let warm_up_request = RwSignal::new(0u64);
    let warm_up_loading = RwSignal::new(false);
    let warm_up_offer = RwSignal::new(true);
    let warm_up_error = RwSignal::new(None::<String>);
    let warm_up_history_ready = RwSignal::new(false);
    let warm_up_favourites_ready = RwSignal::new(false);
    let warm_up_sessions = RwSignal::new(Vec::<WarmUpSessionRecord>::new());
    let warm_up_plan = RwSignal::new(None::<crate::warm_up::WarmUpPlan>);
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
    let pending_import_delete = RwSignal::new(None::<(String, String)>);
    let pending_clear_history = RwSignal::new(false);
    let history_import_status = RwSignal::new(None::<String>);
    let pending_reset_settings = RwSignal::new(false);
    // Issue 393: a rapid double activation of Reset asks whether to restore the
    // loaded exercise's own configuration. The dialog is only a request: no
    // full-reset change is applied until it is confirmed.
    let pending_exercise_reset = RwSignal::new(false);
    // One unified list: a compact source filter replaces the former tabs.
    // Filter selections are restored from local storage before the derived
    // memos are created, so a reload reopens the library already filtered.
    let saved_library_filters: SavedLibraryFilters =
        serde_wasm_bindgen::from_value(saved_library_filters()).unwrap_or_default();
    let library_source = RwSignal::new(sanitise_library_facet(
        saved_library_filters.source,
        &LIBRARY_SOURCES,
    ));
    let library_search = RwSignal::new(String::new());
    let library_difficulty = RwSignal::new(
        saved_library_filters
            .difficulty
            .as_deref()
            .and_then(parse_difficulty_label),
    );
    let library_type = RwSignal::new(sanitise_library_facet(
        saved_library_filters.kind,
        &LIBRARY_TYPES,
    ));
    let library_technique = RwSignal::new(sanitise_library_facet(
        saved_library_filters.technique,
        &LIBRARY_TECHNIQUES,
    ));
    let library_instruments = RwSignal::new(sanitise_library_facet(
        saved_library_filters.instruments,
        &LIBRARY_INSTRUMENTS,
    ));
    let library_favourites_only =
        RwSignal::new(saved_library_filters.favourites_only.unwrap_or(false));
    // The filter panel starts collapsed every time the library opens; only
    // the selections persist, never the expanded state.
    let library_filters_expanded = RwSignal::new(false);
    let favourites = RwSignal::new(Favourites::default());
    // Combinable library filters (issue 117): search, the source filter and
    // facet selections derive the visible list.
    let library_filters = Memo::new(move |_| LibraryFilters {
        search: library_search.get(),
        difficulty: library_difficulty.get(),
        kind: library_type.get(),
        technique: library_technique.get(),
        instruments: library_instruments.get(),
        favourites_only: library_favourites_only.get(),
        favourites: favourites.get(),
    });
    let library_builtin_results = Memo::new(move |_| {
        if library_source.get() == "Your imports" {
            return Vec::new();
        }
        let filters = library_filters.get();
        let mut results = builtin_catalogue()
            .iter()
            .filter(|item| filters.matches_builtin(item))
            .collect::<Vec<&'static BuiltinRudiment>>();
        // Stable ordering retains relative order under filtering/search/
        // favourites while presenting the PAS block in its learning sequence.
        results.sort_by_key(|item| library_display_order(item));
        results
    });
    let library_import_results = Memo::new(move |_| {
        if library_source.get() == "Built-in" {
            return Vec::new();
        }
        let filters = library_filters.get();
        saved_imports
            .get()
            .into_iter()
            .filter(|item| filters.matches_import(item))
            .collect::<Vec<SavedMidiImport>>()
    });
    // Number of filters currently not at their neutral value, shown on the
    // compact toggle even while the panel is collapsed.
    let library_active_filters = Memo::new(move |_| {
        [
            library_source.get() != "All",
            library_difficulty.get().is_some(),
            library_type.get() != "All",
            library_technique.get() != "All",
            library_instruments.get() != "All",
            library_favourites_only.get(),
        ]
        .into_iter()
        .filter(|active| *active)
        .count()
    });
    // Filter selections persist in local storage; an all-default state clears
    // the stored value, so "Clear all" removes the persisted state too.
    Effect::new(move |_| {
        let all_default = library_source.get() == "All"
            && library_difficulty.get().is_none()
            && library_type.get() == "All"
            && library_technique.get() == "All"
            && library_instruments.get() == "All"
            && !library_favourites_only.get();
        let payload = if all_default {
            JsValue::NULL
        } else {
            serde_wasm_bindgen::to_value(&SavedLibraryFilters {
                source: Some(library_source.get()),
                difficulty: library_difficulty
                    .get()
                    .map(|level| level.label().to_string()),
                kind: Some(library_type.get()),
                technique: Some(library_technique.get()),
                instruments: Some(library_instruments.get()),
                favourites_only: Some(library_favourites_only.get()),
            })
            .unwrap_or(JsValue::NULL)
        };
        save_library_filters(payload);
    });
    // The panel collapses every time the library opens; collapsing never
    // resets the selections.
    Effect::new(move |_| {
        if library_open.get() {
            library_filters_expanded.set(false);
        }
    });
    // Whenever a path roadmap opens (first open, reopen, or a different path),
    // the first not-yet-3-star step in path order is brought into view. The
    // scroll fires once per open/path change and reads the history untracked,
    // so later performances and manual browsing inside the open modal never
    // move the list behind the reader (issue 166).
    Effect::new(move |_| {
        if learning_paths_open.get() && learning_paths_detail.get() {
            let path_id = selected_learning_path.get_untracked();
            let next = learning_paths::next_recommended_step(&path_id, &history.get_untracked());
            if let Some(position) = next.map(|step| step.position) {
                scroll_learning_path_step_into_view(position);
            }
        }
    });
    // Closing the modal always returns to the path overview.
    Effect::new(move |_| {
        if !learning_paths_open.get() {
            learning_paths_detail.set(false);
        }
    });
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
    // Issue 181: automatic-advancement countdown state for a three-star
    // pathway result. The results modal arms a short, visible countdown that
    // loads the next pathway step when it expires; the manual "Next exercise"
    // action shares the same advancement entry point and is available
    // immediately. `path_advance_token` is the cancellation generation:
    // dismissing the modal, pausing, cancelling, loading any other exercise
    // or selecting the manual action bumps it, so a pending timer tick stops
    // without firing and the action and the countdown can never advance twice.
    let path_advance_token: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let path_advance_target: RwSignal<Option<(&'static str, &'static str)>> = RwSignal::new(None);
    let path_advance_deadline: RwSignal<Option<f64>> = RwSignal::new(None);
    let path_advance_paused: RwSignal<bool> = RwSignal::new(false);
    let path_advance_remaining: RwSignal<Option<f64>> = RwSignal::new(None);
    // Issue 284: the shared success announcement for a qualifying three-star
    // pathway result. It reuses the adaptive transition presentation
    // (issue 208) and is shown prominently in the results modal while the
    // countdown runs, then — after the modal closes with the advancement —
    // stays visible over the workspace while the next exercise loads, before
    // clearing itself. Cancellation, pausing, dismissal, a new run or a
    // lower result clear it, so it never claims an advancement that is not
    // happening.
    let path_announcement: RwSignal<Option<AdaptiveSplash>> = RwSignal::new(None);
    // Guards the announcement's self-clear timer: every set or clear bumps
    // the epoch, so a superseded timer is inert and can never remove a newer
    // announcement.
    let path_announcement_epoch: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let clear_path_announcement: Rc<dyn Fn()> = {
        let announcement = path_announcement;
        let epoch = path_announcement_epoch.clone();
        Rc::new(move || {
            epoch.set(epoch.get() + 1);
            announcement.set(None);
        })
    };
    let show_path_announcement: Rc<dyn Fn(AdaptiveSplash)> = {
        let announcement = path_announcement;
        let epoch = path_announcement_epoch.clone();
        Rc::new(move |splash: AdaptiveSplash| {
            epoch.set(epoch.get() + 1);
            announcement.set(Some(splash));
        })
    };
    let clear_path_announcement_after: Rc<dyn Fn()> = {
        let epoch = path_announcement_epoch.clone();
        let clear = clear_path_announcement.clone();
        Rc::new(move || {
            let generation = epoch.get();
            let clear = clear.clone();
            let epoch = epoch.clone();
            let callback = Closure::once_into_js(move || {
                if epoch.get() == generation {
                    clear();
                }
            });
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                    callback.unchecked_ref::<Function>(),
                    PATH_ADVANCE_ANNOUNCEMENT_MS,
                );
            }
        })
    };

    // Issue 284: set when an advancement hands off to the shared bundled
    // file-load mechanism; the load callback re-states the announcement from
    // the exercise that actually loaded, so the message survives the
    // transition that load itself performs.
    let path_advance_load_flag: Rc<Cell<bool>> = Rc::new(Cell::new(false));

    let cancel_path_advance: Rc<dyn Fn()> = {
        let token = path_advance_token.clone();
        let clear_announcement = clear_path_announcement.clone();
        Rc::new(move || {
            token.set(token.get() + 1);
            path_advance_target.set(None);
            path_advance_deadline.set(None);
            path_advance_paused.set(false);
            path_advance_remaining.set(None);
            // Issue 284: a cancelled countdown must never leave an
            // announcement claiming an advancement that is no longer
            // happening.
            clear_announcement();
        })
    };
    // The single advancement entry point shared by the manual "Next exercise"
    // action and the countdown expiry: it dismisses the results modal and
    // loads the next step through the exact pathway load mechanism, which
    // re-asserts the active pathway and applies the issue 196 practice
    // initialisation (adaptive off, full bar selection, single pass).
    let fire_path_advance: Rc<dyn Fn()> = {
        let cancel = cancel_path_advance.clone();
        let load_flag = path_advance_load_flag.clone();
        Rc::new(move || {
            let Some((path_id, exercise_id)) = path_advance_target.get_untracked() else {
                return;
            };
            // Exactly one advancement: bumping the token here supersedes a
            // racing countdown tick, and the guard keeps an already-dismissed
            // modal from advancing anything.
            cancel();
            if !result_modal_open.get_untracked() {
                return;
            }
            dismiss_result(
                result_modal_open,
                result_dismiss_after_ms,
                historical_result,
                stats_open,
                &cancel,
            );
            // Issue 284: the announcement is re-stated by the shared file-load
            // callback once the next exercise actually loaded (the same
            // callback would otherwise clear it as an exercise change), so
            // the success message stays visible across the transition and
            // then self-clears.
            load_flag.set(true);
            load_bundled_path_step(
                path_id,
                exercise_id,
                learning_paths_open,
                learning_paths_detail,
                pending_path_load,
                active_pathway,
            );
        })
    };
    // Arms (or re-arms, after a resume) the countdown chain at `delay_ms`.
    let start_path_advance: Rc<dyn Fn(f64)> = {
        let token = path_advance_token.clone();
        let fire = fire_path_advance.clone();
        Rc::new(move |delay_ms: f64| {
            let delay_ms = delay_ms.max(0.0);
            token.set(token.get() + 1);
            let generation = token.get();
            let deadline = performance_now_ms() + delay_ms;
            path_advance_deadline.set(Some(deadline));
            path_advance_paused.set(false);
            path_advance_remaining.set(Some(delay_ms / 1000.0));
            schedule_path_advance_tick(
                deadline,
                generation,
                token.clone(),
                path_advance_remaining,
                fire.clone(),
            );
        })
    };
    // Pausing stops the ticking chain by bumping the generation and freezes
    // the visible remaining time; the manual action stays available and the
    // countdown can be resumed or cancelled. Issue 284: while paused, the
    // announcement must not claim the learner is advancing, so it clears and
    // is re-stated on resume.
    let pause_path_advance: Rc<dyn Fn()> = {
        let token = path_advance_token.clone();
        let clear_announcement = clear_path_announcement.clone();
        Rc::new(move || {
            if path_advance_deadline.get_untracked().is_some()
                && !path_advance_paused.get_untracked()
            {
                token.set(token.get() + 1);
                path_advance_paused.set(true);
                if let Some(deadline) = path_advance_deadline.get_untracked() {
                    path_advance_remaining
                        .set(Some(((deadline - performance_now_ms()) / 1000.0).max(0.0)));
                }
                clear_announcement();
            }
        })
    };
    let resume_path_advance: Rc<dyn Fn()> = {
        let start = start_path_advance.clone();
        let fire = fire_path_advance.clone();
        let show = show_path_announcement.clone();
        Rc::new(move || {
            if !path_advance_paused.get_untracked() {
                return;
            }
            let remaining = path_advance_remaining.get_untracked().unwrap_or(0.0);
            path_advance_paused.set(false);
            if remaining <= 0.0 {
                fire();
            } else {
                start(remaining * 1000.0);
                // Issue 284: resuming re-arms the advancing claim from the
                // still-armed target.
                if let Some((_, exercise_id)) = path_advance_target.get_untracked() {
                    let next_title = learning_paths::catalogue_entry(exercise_id)
                        .map(|entry| entry.title.clone())
                        .unwrap_or_else(|| exercise_id.to_string());
                    show(AdaptiveSplash::path_advance(&next_title));
                }
            }
        })
    };
    let auto_show_statistics = RwSignal::new(true);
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
    // Issue 391: while the player picker is deciding startup, per-profile
    // onboarding is deferred. Only shared MIDI readiness gates the picker, and
    // this records a deliberate "continue without MIDI" for the launch.
    let startup_setup_dismissed = RwSignal::new(false);
    // Issue 391: local player selection. The registry is loaded from the
    // bridge after first paint; the blocking picker opens only when several
    // players are active and none has been chosen for this launch.
    let profile_registry = RwSignal::new(ProfileRegistry::default());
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
    Effect::new(move |_| {
        let exercise_open =
            !onboarding_open.get() && !library_open.get() && !profile_picker_open.get();
        set_wake_lock_active(exercise_open);
    });
    let import_error = RwSignal::new(None::<String>);
    let settings_error = RwSignal::new(None::<String>);
    let metronome_preview_error = RwSignal::new(None::<String>);
    let midi_status = RwSignal::new("Checking for MIDI drums…".to_string());
    let midi_ports = RwSignal::new(Vec::<MidiPort>::new());
    let selected_midi = RwSignal::new(None::<String>);
    // Issue 391: the startup order is MIDI setup (only when needed), then the
    // player picker, then the selected player's own onboarding/workspace. While
    // selection is pending the shared MIDI state decides whether setup is
    // required; no single player's stored onboarding preference is consulted.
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
        let selected = selected_midi.get();
        let midi_ready = selected.is_some()
            && configured_midi_input_id()
                .is_none_or(|configured| selected.as_deref() == Some(configured.as_str()));
        if midi_ready || startup_setup_dismissed.get() {
            onboarding_open.set(false);
        } else {
            onboarding_open.set(true);
        }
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
        {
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
        adaptive: Some(adaptive_settings.get()),
        selected_track: Some(exercise.get().selected_track),
        learning_path: Some(selected_learning_path.get()),
        active_pathway: active_pathway.get(),
        precision: Some(precision_for_snapshot.borrow().state().clone()),
        diagnosis_enabled: Some(
            diagnosis_policy_for_snapshot.borrow().preference() == DiagnosisPreference::Enabled,
        ),
        diagnosis_dismissed: diagnosis_dismissed_key.get(),
    });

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
    let trial_observe_boundary: Rc<dyn Fn(&AttemptObservation)> = {
        let trial_session = trial_session.clone();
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
    };
    let trial_observe_for_finish = trial_observe_boundary.clone();
    let run_metronome_for_finish = run_metronome.clone();
    let finish_run: Rc<dyn Fn()> = Rc::new(move || {
        set_practice_active(false);
        phase.set("finishing".into());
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
        if (app_mode.get_untracked() == AppMode::Practice || trial_active)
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
                    metronome: run_metronome_for_finish.get(),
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
                if let Ok(value) = serde_wasm_bindgen::to_value(&record) {
                    spawn_local(async move {
                        let _ = JsFuture::from(save_warm_up_session(value)).await;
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
        if let Ok(value) = serde_wasm_bindgen::to_value(&current) {
            spawn_local(async move {
                let _ = JsFuture::from(save_session(value)).await;
            });
        }
        history.update(|items| items.push(current.clone()));
        // Issue 181: the fresh three-star check must read the just-finished
        // record before it is moved into the result signal.
        let fresh_stars = current.stars();
        result.set(Some(current));
        phase.set("complete".into());
        if auto_show_statistics.get_untracked() {
            result_dismiss_after_ms.set(result_dismiss_deadline());
            result_modal_open.set(true);
            focus_result_close();
            // Issue 181: a three-star performance inside the pathway that
            // initiated the run arms the short, visible automatic-advancement
            // countdown next to the immediately available manual action. Any
            // lower result, a finished path and every non-path performance
            // never arm it, so failed attempts cannot advance; progress was
            // saved exactly once by the store above and is untouched here.
            let history_value = history.get_untracked();
            let next_step = learning_path_origin.get_untracked().and_then(|path_id| {
                learning_paths::next_recommended_step(&path_id, &history_value)
            });
            // Issue 284: any non-qualifying outcome clears any leftover
            // announcement before a qualifying one is stated below.
            cancel_for_finish();
            if fresh_stars == 3 {
                if let Some(step) = next_step {
                    // Issue 284: acknowledge the three-star achievement and
                    // explain the imminent next step — named from the actual
                    // selected target — alongside the existing countdown.
                    let next_title = learning_paths::catalogue_entry(step.exercise_id)
                        .map(|entry| entry.title.clone())
                        .unwrap_or_else(|| step.exercise_id.to_string());
                    show_for_finish(AdaptiveSplash::path_advance(&next_title));
                    path_advance_target.set(Some((step.path_id, step.exercise_id)));
                    start_for_finish(PATH_ADVANCE_COUNTDOWN_MS);
                } else if let Some(path_id) = learning_path_origin.get_untracked() {
                    // Issue 284: the final step's three-star result completes
                    // the whole pathway: a distinct congratulatory completion
                    // message that never implies another exercise or another
                    // path is starting, and no automatic path selection.
                    let path_title = learning_paths::path(&path_id)
                        .map(|definition| definition.title.to_string())
                        .unwrap_or_else(|| path_id.clone());
                    show_for_finish(AdaptiveSplash::path_complete(&path_title));
                }
            }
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
    let adaptive_advance_holder_for_launch = adaptive_advance_holder.clone();
    let trial_advance_holder_for_launch = trial_advance_holder.clone();
    let trial_placeholder_stage_for_launch = trial_placeholder_stage.clone();
    let trial_pending_for_launch = trial_pending.clone();
    let adaptive_session_for_launch = adaptive_session_active;
    let filler_sequence_slot_for_launch = filler_sequence_slot.clone();
    let filler_active_for_launch = placeholder_is_filler.clone();
    let run_metronome_for_launch = run_metronome.clone();
    let drained_metronome_for_launch = drained_metronome.clone();
    let launch_run: LaunchRun = {
        let finish_run = finish_run.clone();
        let frame_holder = frame_holder.clone();
        let done_holder = done_holder.clone();
        let launch_holder = launch_holder.clone();
        let scoring_for_launch = scoring_engine.clone();
        let presenter_frame = presenter.clone();
        let timing_trend_for_frame = timing_trend.clone();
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
            // The click for this run is scheduled from these values, so keep
            // them with the run for honest attempt observations.
            run_metronome_for_launch.set(diagnosis_metronome_support(
                metronome.get_untracked(),
                subdivision.get_untracked(),
            ));
            // #444: ordinary continuous practice observes each musical
            // repetition as it settles. The tracker reads the authoritative
            // scorer; it adds no scheduler and no second ledger.
            let expected_per_repetition =
                expanded_sequence_scoring_hits(&current_exercise, &sequence, 1).len();
            let continuous_diagnosis = if !repeat_enabled
                && repetition == Repetition::Continuous
                && app_mode.get_untracked() == AppMode::Practice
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
                            metronome: run_metronome_for_launch.get(),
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
            let options=json_compatible(&serde_json::json!({"bpm":bpm.get_untracked(),"sourceBpm":current_exercise.tempo_bpm,"tempoMap":tempo_events,"countInBeats":count_beats,"meter":bar_beats,"exerciseBeats":exercise_length,"displayRangeStart":range_start,"displayRangeBeats":sequence.length(),"displayBars":sequence.bars(),"totalBeats":segment_end,"offsetBeat":offset,"immediate":immediate,"continuation":continuation,"continuationCandidate":continuation_candidate,"subdivision":Subdivision::from_stored(subdivision.get_untracked()).steps(),"metronome":metronome.get_untracked(),"timbre":timbre.get_untracked(),"referenceNotes":reference_notes,"scoringTailBeats":scoring_tail_beats})).unwrap_or(JsValue::NULL);
            let origin_set = Rc::new(Cell::new(false));
            let tracking_started = Rc::new(Cell::new(false));
            let initial_visible_loop = sequence.repetition_at(offset);
            visible_loop_index.set(initial_visible_loop);
            let scoring_for_frame = scoring_for_launch.clone();
            let frame_sequence = sequence.clone();
            let last_scoring_revision = Cell::new(u64::MAX);
            let drain_for_frame = drain_slot_for_launch.clone();
            let pending_launch_for_frame = pending_launch_for_launch.clone();
            let advance_holder_for_drain = adaptive_advance_holder_for_launch.clone();
            let trial_for_drain = trial_session_for_launch.clone();
            let trial_advance_for_drain = trial_advance_holder_for_launch.clone();
            let drained_metronome_for_drain = drained_metronome_for_launch.clone();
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
                                        advance(summary, true);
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
                    if scoring_for_frame.borrow().is_none() {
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
                    if beat >= offset - 0.000_001 {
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
            let repeat_launch = launch_holder.clone();
            let trial_session_for_done = trial_session_for_done.clone();
            let start_holder_for_done = start_holder_for_done.clone();
            let scoring_for_done = scoring_for_launch.clone();
            let value = adaptive_advance_holder_for_launch.clone();
            let diagnosis_state_for_done = diagnosis_state_for_launch.clone();
            let diagnosis_policy_for_done = diagnosis_policy_for_launch.clone();
            let diagnosis_attempt_for_done = diagnosis_attempt_for_launch.clone();
            let trial_begin_for_done = trial_begin_for_launch.clone();
            let pending_trial_for_done = pending_trial_for_launch.clone();
            let done = Closure::wrap(Box::new(move || {
                // A replaced run's completion must not finish the successor.
                if run_generation.get_untracked() != generation {
                    return;
                }
                set_practice_active(false);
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
                    presenter_done.replace(vec![]);
                    live_matched_expected.set(HashSet::new());
                    clear_score_feedback_preserve_viewport();
                    scoring_for_done.borrow_mut().take();
                    // #514: precision is policy-owned in an adaptive session.
                    // The completed attempt is observed by the learning
                    // session, which resolves the tolerance through the single
                    // authority; the legacy tracker is never advanced here.
                    let advance = value.borrow().as_ref().cloned();
                    if let Some(advance) = advance {
                        advance(attempt_summary, false);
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
            let drained_metronome_for_handoff = drained_metronome_for_launch.clone();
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
                            start(start_choice);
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
                        let full_piece_with_count_in =
                            !CountIn::from_stored(count_in.get_untracked()).is_off()
                                && adaptive_controller_for_handoff
                                    .borrow()
                                    .as_ref()
                                    .is_some_and(|controller| {
                                        controller.phase() != AdaptivePhase::BarPractice
                                    });
                        if full_piece_with_count_in {
                            return;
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
                        let assessment_phase = adaptive_controller_for_handoff
                            .borrow()
                            .as_ref()
                            .is_some_and(|controller| {
                                controller.phase() == AdaptivePhase::Assessment
                            });
                        let stalled_ledger = drain_for_handoff.borrow_mut().take();
                        if let Some(mut ledger) = stalled_ledger {
                            if ledger.scorer.unsettled_expected() == 0 {
                                let drained_metronome = ledger.metronome;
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
                                            advance(summary, true);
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
                            metronome: run_metronome_for_handoff.get(),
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
                presenter_for_handoff.replace(vec![]);
                live_matched_expected.set(HashSet::new());
                clear_score_feedback_preserve_viewport();
                scoring_for_handoff.borrow_mut().take();
                // Boundary-hit ownership policy (issue 127/158): with the
                // results complete, no expected note can still match a
                // boundary hit, so closing the ledger here discards nothing;
                // hits delivered after the handoff belong to the successor
                // attempt by their own event identity.
                run_generation.set(generation + 1);
                let advance = if trial_handoff {
                    trial_advance_for_handoff.borrow().as_ref().cloned()
                } else {
                    advance_holder_for_handoff.borrow().as_ref().cloned()
                };
                if let Some(advance) = advance {
                    advance(attempt_summary, false);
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
        Rc::new(move || {
            if phase.get_untracked() == "paused" {
                timing_trend_for_resume.reset_for(if selection_changed.get_untracked() {
                    TimingTrendBoundary::SelectionChange
                } else {
                    TimingTrendBoundary::Resume
                });
                if selection_changed.get_untracked() {
                    if let Some(start) = start_holder.borrow().as_ref() {
                        start(ExecutionStart::resolve(
                            CountIn::from_stored(count_in.get_untracked()),
                            false,
                        ));
                    }
                } else {
                    let position = progress.get_untracked();
                    let segment_start = active_segment_start.get_untracked();
                    if position < segment_start {
                        launch(segment_start, segment_start - position, true, false);
                    } else {
                        launch(position.max(0.0), 0.0, true, false);
                    }
                }
            }
        })
    };

    // Adaptive training is a standalone mode toggle (issue 138), independent
    // of playback: toggling it never starts, pauses, restarts or resets a run.
    // Enabling only selects the mode; the next Start opens the adaptive
    // session. Disabling keeps the current position, tempo and loop scope so
    // an active run continues as ordinary practice without a jump or reset,
    // while the adaptive-only progression state is dropped: without the
    // controller no later attempt summary can advance, reschedule or restore
    // the session, so no stale timers or scheduled transitions survive.
    let adaptive_controller_for_toggle = adaptive_controller.clone();
    let drain_for_toggle = drain_slot.clone();
    let pending_launch_for_toggle = pending_launch.clone();
    let trial_session_for_toggle = trial_session.clone();
    let timing_trend_for_toggle = timing_trend.clone();
    let toggle_adaptive: Rc<dyn Fn()> = Rc::new(move || {
        let enable = !adaptive_mode.get_untracked();
        adaptive_mode.set(enable);
        // Coach cues are mode-scoped: switching either way starts clean, and
        // the overlay is absent entirely while Coach is off.
        timing_trend_for_toggle.reset_cue();
        if enable {
            // #362: only one controller may own execution or tolerance for a
            // session. Starting an adaptive session cancels the focused trial
            // and restores its original selection, loops and tolerance.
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
            return;
        }
        adaptive_session_active.set(false);
        adaptive_bars.set(None);
        adaptive_status.set(None);
        adaptive_controller_for_toggle.borrow_mut().take();
        drain_for_toggle.borrow_mut().take();
        pending_launch_for_toggle.borrow_mut().take();
    });

    let scoring_for_reset = scoring_engine.clone();
    let drain_for_reset = drain_slot.clone();
    let pending_launch_for_reset = pending_launch.clone();
    let presenter_for_reset = presenter.clone();
    let timing_trend_for_reset = timing_trend.clone();
    let reset_run: Rc<dyn Fn()> = Rc::new(move || {
        timing_trend_for_reset.reset_for(TimingTrendBoundary::AttemptStart);
        set_practice_active(false);
        selection_changed.set(false);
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
    let stop_for_navigation: Rc<dyn Fn()> = Rc::new(move || {
        if matches!(
            phase.get_untracked().as_str(),
            "running" | "count_in" | "starting" | "paused"
        ) {
            selection_changed.set(false);
            set_practice_active(false);
            stop_audio();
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
            adaptive_session_active.set(false);
            adaptive_bars.set(None);
            adaptive_status.set(None);

            bpm.set(adaptive_original_bpm.get_untracked());
            loops.set(adaptive_original_loops.get_untracked());
        }
    });
    let toggle_bar: Rc<dyn Fn(usize)> = {
        let pause = pause_run.clone();
        let save = save_current_settings.clone();
        let timing_trend_for_selection = timing_trend.clone();
        Rc::new(move |bar| {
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
    let change_tempo: Rc<dyn Fn(f64)> = Rc::new(move |value| {
        if adaptive_session_active.get_untracked() {
            return;
        }
        // Absolute edits, slider drags and the relative +/- steps all arrive
        // here, so one typed clamp governs every tempo mechanism.
        let value = Tempo::clamped(value);
        if adaptive_mode.get_untracked() {
            adaptive_original_bpm.set(value.bpm());
        }
        if (bpm.get_untracked() - value.bpm()).abs() > f64::EPSILON {
            timing_trend_for_tempo.reset_for(TimingTrendBoundary::TempoChange);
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
    let start_new_run: StartRun = {
        let launch = launch_run.clone();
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
        Rc::new(move |execution: ExecutionStart| {
            // Every launch - manual, adaptive, trial, restart and selection
            // change - is a new measured segment.
            timing_trend_for_start.reset_for(TimingTrendBoundary::AttemptStart);
            if !execution.count_in().is_off() {
                timing_trend_for_start.reset_for(TimingTrendBoundary::CountIn);
            }
            // A new run starts with a fresh dismissal scope; the previous run's
            // suppressed section must not silence this one.
            diagnosis_run_dismissed.set(None);
            // Any start path, including a drum hit, supersedes an entry offer
            // and an unfinished warm-up preparation.
            warm_up_request.update(|request| *request += 1);
            warm_up_loading.set(false);
            warm_up_offer.set(false);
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
            if adaptive_mode.get_untracked() {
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
                    || current_phase == Some(AdaptivePhase::Inactive)
                {
                    let current_exercise = exercise.get_untracked();
                    let sequence = bar_sequence.get_untracked();
                    let target_bpm = bpm.get_untracked();
                    let bars = sequence.bars().to_vec();
                    let total_bars = sequence.total_bars();
                    let counts = expected_notes_per_bar(&current_exercise);
                    let mut controller = AdaptiveSession::new(
                        adaptive_settings.get_untracked(),
                        target_bpm,
                        bars.clone(),
                        total_bars,
                        counts,
                        sequence.bar_beats(),
                    );
                    controller.identify(
                        &current_exercise.id,
                        &current_exercise.content_hash,
                        current_exercise.selected_track,
                    );
                    let decision = controller.start();
                    adaptive_original_bpm.set(target_bpm);
                    adaptive_original_loops.set(loops.get_untracked());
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
    // #362: boundary consumer for the focused trial. A handoff whose results
    // are complete calls it before the boundary; a retained ledger calls it
    // from the successor's drain. It records exactly the observation the
    // ordinary done path would, then starts the next focused pass or, on
    // competence, hands the restored full context to the reassessment.
    let trial_advance: AdaptiveAdvance = {
        let trial_session = trial_session.clone();
        let observe = trial_observe_boundary.clone();
        let diagnosis_attempt = diagnosis_attempt.clone();
        let diagnosis_state = diagnosis_state.clone();
        let placeholder_stage = trial_placeholder_stage.clone();
        let pending = trial_pending.clone();
        let start = start_new_run.clone();
        let run_metronome = run_metronome.clone();
        let drained_metronome = drained_metronome.clone();
        Rc::new(move |summary, placeholder_running| {
            // Consume any retained-attempt conditions first so an early return
            // can never leave them to be attributed to a later attempt.
            let drained_metronome = drained_metronome.take();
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
    };
    *trial_advance_holder.borrow_mut() = Some(trial_advance);
    // Local handle for the trial's start button: the view closure must stay
    // Send, so it cannot capture the Rc directly.
    // #444: the one implementation of "accept a diagnosis". Both an idle
    // prompt and a boundary-deferred prompt during looping use it, so the
    // focused cycle always enters through the existing execution start.
    let begin_focused_trial: TrialBegin = {
        let start_run = start_new_run.clone();
        let save = save_current_settings.clone();
        let diagnosis_state = diagnosis_state.clone();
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
    };
    *trial_begin_holder.borrow_mut() = Some(begin_focused_trial.clone());

    // Restart (issue 248): Reset preserves the tempo the user is practising
    // at, whether it was set manually or reached through adaptive training.
    // The metronome display and the relaunched count-in both read the same
    // `bpm` signal, so they stay consistent with the preserved value.
    // Selecting a different exercise still applies that exercise's own tempo.
    let reset_for_restart = reset_run.clone();
    let start_for_restart = start_new_run.clone();
    let restart_run: Rc<dyn Fn()> = Rc::new(move || {
        reset_for_restart();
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

    // Issue 393: Reset keeps its single-press restart behaviour, while a rapid
    // second activation opens a confirmation to restore the loaded exercise's
    // own configuration. From idle, the first activation waits for the
    // double-activation window so the gesture never starts playback (or a
    // count-in) in between. While a run is already in flight, Reset stays
    // immediate as established: the window only decides whether a second
    // activation upgrades to the confirmation.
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
    let close_exercise_reset: Rc<dyn Fn()> = Rc::new(move || {
        pending_exercise_reset.set(false);
        restore_restart_focus();
    });
    let request_exercise_reset: Rc<dyn Fn()> = {
        let cancel = cancel_restart_timer.clone();
        Rc::new(move || {
            cancel();
            pending_exercise_reset.set(true);
            focus_reset_exercise_cancel();
        })
    };
    let confirm_exercise_reset: Rc<dyn Fn()> = {
        let reset_transport = reset_run.clone();
        let cancel_path = cancel_path_advance.clone();
        let controller = adaptive_controller.clone();
        let filler = filler_sequence_slot.clone();
        let placeholder = placeholder_is_filler.clone();
        let save = save_current_settings.clone();
        let close = close_exercise_reset.clone();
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
            controller.borrow_mut().take();
            filler.borrow_mut().take();
            placeholder.set(false);
            adaptive_original_bpm.set(default_bpm.get_untracked());
            adaptive_original_loops.set(1);
            // The loaded exercise's own metadata is the only tempo source, so
            // built-in and imported MIDI both resolve their original value.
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
            close();
        })
    };
    let restart_activation: Rc<dyn Fn()> = {
        let pending = pending_restart_timer.clone();
        let restart = restart_run.clone();
        let request = request_exercise_reset.clone();
        Rc::new(move || {
            if pending_exercise_reset.get_untracked() {
                return;
            }
            let Some(window) = web_sys::window() else {
                restart();
                return;
            };
            if let Some(handle) = pending.take() {
                window.clear_timeout_with_handle(handle);
                request();
                return;
            }
            // Only the idle first activation is deferred: it is the one that
            // would otherwise start a count-in before a double gesture opens
            // the confirmation. An active run keeps the immediate restart.
            let idle = phase.get_untracked() == "idle";
            let pending_for_timeout = pending.clone();
            let restart_for_timeout = restart.clone();
            let callback = Closure::once_into_js(move || {
                let scheduled = pending_for_timeout.get().is_some();
                pending_for_timeout.set(None);
                // A newer activation or a run started inside the window
                // supersedes this deferred restart: relaunching here would
                // reset it and start a second count-in over the user's start.
                if scheduled
                    && idle
                    && !pending_exercise_reset.get_untracked()
                    && phase.get_untracked() == "idle"
                {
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
    // Issue 393: the visible "Double-tap for defaults" hint appears only while
    // the exercise differs from its defaults, and the accessible name must
    // include that visible text while it is shown (WCAG 2.5.3).
    let restart_shows_defaults_hint = move || {
        (bpm.get() - default_bpm.get()).abs() > f64::EPSILON
            || !selected_bars.get().is_empty()
            || loops.get() != 1
            || repeat_bar_until_good.get()
            || repeat_tolerance.get() != RepeatTolerance::Standard
    };
    let request_exercise_reset_for_keys = request_exercise_reset.clone();
    // The view closure is Send, so it can only capture Send handles: keep the
    // Rc callbacks in StoredValues (the established pattern for the
    // calibration actions) and resolve them inside the event handlers.
    let close_exercise_reset_view = StoredValue::new_local(close_exercise_reset.clone());
    let confirm_exercise_reset_view = StoredValue::new_local(confirm_exercise_reset.clone());

    let adaptive_advance = {
        let start = start_new_run.clone();
        let controller = adaptive_controller.clone();
        let bpm_signal = bpm;
        let adaptive_bars_signal = adaptive_bars;
        let adaptive_status_signal = adaptive_status;
        let adaptive_splash_signal = adaptive_splash;
        let pending_launch_for_advance = pending_launch.clone();
        let filler_active_for_advance = placeholder_is_filler.clone();
        let metronome_for_advance = metronome;
        let subdivision_for_advance = subdivision;
        let run_metronome_for_advance = run_metronome.clone();
        let drained_metronome_for_advance = drained_metronome.clone();
        let precision_for_advance = precision_tolerance;
        let excellent_for_advance = excellent_ms;
        let on_time_for_advance = on_time_ms;
        let exercise_for_advance = exercise;
        Rc::new(move |summary: SessionSummary, placeholder_running: bool| {
            // Consume any retained-attempt conditions first so an early return
            // can never leave them to be attributed to a later attempt.
            let drained_metronome = drained_metronome_for_advance.take();
            let mut controller_ref = controller.borrow_mut();
            let Some(controller) = controller_ref.as_mut() else {
                // No active session: nothing will launch a successor, so the
                // continuous adaptive transport must be stopped here.
                stop_audio();
                return;
            };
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
            };
            // The controller phase before `observe` is the phase the completed
            // attempt was performed in; it distinguishes a full-sheet attempt
            // ending in remediation entry (issue 193) from a repeat inside
            // remediation.
            let previous_phase = controller.phase();
            let step = controller.observe(
                &AdaptiveAttempt {
                    summary: summary.clone(),
                    performed_bars: performed,
                    current_bpm,
                },
                conditions,
            );
            let decision = step.decision;
            let metronome_request = step.metronome;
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
            spawn_local(async move {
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
        })
    };
    *adaptive_advance_holder.borrow_mut() = Some(adaptive_advance);

    let start_for_hit = start_new_run.clone();
    let resume_for_hit = resume_run.clone();
    let scoring_for_hit = scoring_engine.clone();
    let drain_for_hit = drain_slot.clone();
    let pending_launch_for_hit = pending_launch.clone();
    let presenter_hit = presenter.clone();
    let timing_trend_for_hit = timing_trend.clone();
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
            if pending_exercise_reset.get_untracked() {
                close_exercise_reset_view.get_value()();
                return;
            }
            if library_open.get_untracked() {
                library_open.set(false);
                restore_library_focus();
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
            let drain_routed = {
                let mut drain = drain_for_hit.borrow_mut();
                match drain.as_mut() {
                    Some(ledger)
                        if ledger.scorer.can_attribute(calibrated_ms, event.instrument) =>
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
                        Some((result, Some(origin_ms)))
                    }
                    _ => None,
                }
            };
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
                (Ok(feedback), drain_origin_ms) => {
                    observed.update(|items| items.push(event));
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
                (Err(error), _) => {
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
    // Issue 167: the file callback consumes the pending path tag set by the
    // learning-paths load action, so exactly the load it initiated carries the
    // originating path and any other load (library, import, restore) clears it.
    let path_origin_for_file = learning_path_origin;
    // Issue 181: any exercise load supersedes a pending automatic pathway
    // advancement, so a countdown can never fire into a replaced exercise.
    let cancel_for_file = cancel_path_advance.clone();
    // Issue 284: an advancement's own load is the one transition where the
    // success announcement must survive the load callback's cancellation, so
    // the callback re-states it from the exercise that actually loaded.
    let show_for_file = show_path_announcement.clone();
    let clear_announcement_after_for_file = clear_path_announcement_after.clone();
    let path_advance_load_flag_for_file = path_advance_load_flag.clone();
    let file_callback: Rc<MidiFileCallback> = Rc::new(Closure::wrap(Box::new(
        move |bytes: Uint8Array,
              name: String,
              error: String,
              save_to_library: JsValue,
              builtin_id: String| {
            warm_up_request.update(|request| *request += 1);
            let is_warm_up = pending_warm_up_load.get_untracked();
            pending_warm_up_load.set(false);
            warm_up_active.set(false);
            let initiated_path = pending_path_load.get_untracked();
            pending_path_load.set(None);
            path_origin_for_file.set(initiated_path.clone());
            // Issue 284: an advancement's own load re-states the announcement
            // below; every other load clears it like the cancellation it is.
            let advancing_load = path_advance_load_flag_for_file.take();
            cancel_for_file();
            if library_open.get_untracked() {
                pending_import_delete.set(None);
                library_open.set(false);
                restore_library_focus();
            }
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
                }
            }
            if !error.is_empty() {
                import_error.set(Some(error));
                return;
            }
            let save_to_library = save_to_library.as_bool().unwrap_or(true);
            let data = bytes.to_vec();
            match parse_midi(&data, &name, None) {
                Ok(parsed) => {
                    let parsed = canonical_library_exercise(parsed, &builtin_id);
                    warm_up_active.set(is_warm_up);
                    if is_warm_up {
                        app_mode.set(AppMode::Performance);
                    } else {
                        warm_up_plan.set(None);
                    }
                    if !restoring_import.get_untracked() {
                        bpm.set(Tempo::clamped(parsed.tempo_bpm).bpm().round());
                    }
                    import_error.set(None);
                    imported_bytes.set(data.clone());
                    imported_name.set(name.clone());
                    let metadata = serde_wasm_bindgen::to_value(&parsed).unwrap_or(JsValue::NULL);
                    let bytes_copy = Uint8Array::from(data.as_slice());
                    let hash = parsed.content_hash.clone();
                    if restoring_import.get_untracked() {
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
                Err(err) => import_error.set(Some(err.to_string())),
            }
        },
    )
        as Box<dyn FnMut(Uint8Array, String, String, JsValue, String)>));

    let start_warm_up: Rc<dyn Fn()> = {
        let callback = file_callback.clone();
        Rc::new(move || {
            if warm_up_loading.get_untracked()
                || !warm_up_history_ready.get_untracked()
                || !warm_up_favourites_ready.get_untracked()
            {
                return;
            }
            warm_up_error.set(None);
            warm_up_loading.set(true);
            let request = warm_up_request.get_untracked() + 1;
            warm_up_request.set(request);
            let plan = warm_up::plan(&history.get_untracked(), &favourites.get_untracked());
            warm_up_plan.set(Some(plan.clone()));
            let callback = callback.clone();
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
                        warm_up_offer.set(false);
                        onboarding_open.set(false);
                    }
                    Err(problem) => {
                        let message = format!("Warm-up could not load: {problem}");
                        warm_up_error.set(Some(message.clone()));
                        import_error.set(Some(message));
                    }
                }
            });
        })
    };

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
    let midi_callback: Rc<Closure<dyn FnMut(JsValue)>> = Rc::new(Closure::wrap(Box::new(
        move |value: JsValue| {
            let Ok(event) = serde_wasm_bindgen::from_value::<MidiEnvelope>(value) else {
                return;
            };
            if event.kind == "state" {
                midi_ports.set(event.ports.clone());
                selected_midi.set(event.selected_id.clone());
                midi_wrapper_version.set(event.wrapper_version.clone());
                let selected_changed = {
                    let mut last = callback_last_selected.borrow_mut();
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
                if target == Instrument::Snare {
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
        Effect::new(move |_| {
            if let Ok(value) = serde_wasm_bindgen::to_value(&exercise.get()) {
                render_score(value);
            }
            let callback = file_callback.as_ref().as_ref().unchecked_ref::<Function>();
            bind_drop(callback, MAX_MIDI_FILE_BYTES);
        });
    }
    Effect::new(move |_| {
        let _ = exercise.get();
        if let Ok(value) = json_compatible(&selected_bars.get()) {
            set_selected_bars(value);
        }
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
            match JsFuture::from(load_import(&hash)).await {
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
    ));
    // Warm-up history is independent of ordinary exercise history: it powers
    // only the warm-up completion chart and never feeds high scores or paths.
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
    });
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
                if !recovered.rejected.is_empty() {
                    settings_error.set(Some(format!(
                        "Ignored malformed saved settings: {}",
                        recovered.rejected.join(", ")
                    )));
                }
                if let Some(v) = saved.mode {
                    app_mode.set(v);
                }
                if let Some(v) = saved.bpm.filter(|v| v.is_finite()) {
                    bpm.set(Tempo::clamped(v).bpm().round());
                }
                if let Some(v) = saved.count_in_bars {
                    count_in.set(CountIn::from_stored(v).stored());
                }
                if let Some(v) = saved.subdivision {
                    subdivision.set(Subdivision::from_stored(v).steps());
                }
                if let Some(v) = saved.timbre {
                    timbre.set(v);
                }
                if let Some(v) = saved.metronome {
                    metronome.set(v);
                }
                if let Some(v) = saved.auto_show_statistics {
                    auto_show_statistics.set(v);
                }
                if let Some(v) = saved.click_volume {
                    click_volume.set(v);
                }
                if let Some(v) = saved.snare_volume {
                    snare_volume.set(v);
                }
                if let Some(v) = saved.snare_muted {
                    snare_muted.set(v);
                }
                if matches!(
                    saved.snare_reference_mode.as_deref(),
                    Some("hits" | "notes")
                ) {
                    snare_reference_mode.set(saved.snare_reference_mode.unwrap());
                }
                if let Some(v) = saved.loops {
                    loops.set(v);
                }
                if let Some(v) = saved.repeat_bar_until_good {
                    repeat_bar_until_good.set(v);
                }
                if let Some(v) = saved.repeat_tolerance {
                    repeat_tolerance.set(v);
                }
                // A legacy saved "adaptiveEnabled" toggle is intentionally
                // ignored: session mode is chosen at start, not restored.
                if let Some(v) = saved.adaptive {
                    adaptive_settings.set(v);
                }
                if let Some(v) = saved
                    .learning_path
                    .filter(|v| learning_paths::path(v).is_some())
                {
                    selected_learning_path.set(v);
                }
                // Issue 180: the active pathway resumes with the retained
                // settings; retired IDs fall back to no active pathway.
                if let Some(v) = saved
                    .active_pathway
                    .filter(|v| learning_paths::path(v).is_some())
                {
                    active_pathway.set(Some(v));
                }
                if let Some(mut bars) = saved.selected_bars {
                    bars.sort_unstable();
                    bars.dedup();
                    selected_bars.set(bars);
                } else if let (Some(start), Some(end)) =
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
                if let Some(v) = saved.latency_ms {
                    latency_ms.set(v);
                }
                if let Some(v) = saved.on_time_ms {
                    on_time_ms.set(v);
                }
                if let Some(v) = saved.excellent_ms {
                    excellent_ms.set(v);
                }
                // Adaptive precision (issue 209): restore the persisted
                // capability state; absent, invalid or legacy data falls
                // back to the cold-start default inside `from_state`.
                if let Some(state) = saved.precision {
                    let mut tracker = precision_tracker.borrow_mut();
                    *tracker = PrecisionTracker::from_state(state);
                    precision_tolerance.set(tracker.tolerance_ms());
                }
                // #361: restore the learner's observation opt-out and the last
                // dismissed evidence identity so unchanged evidence stays quiet.
                if let Some(enabled) = saved.diagnosis_enabled {
                    let mut policy = diagnosis_policy.borrow_mut();
                    if enabled {
                        policy.enable();
                    } else {
                        policy.disable();
                    }
                }
                if let Some(key) = saved.diagnosis_dismissed {
                    diagnosis_dismissed_key.set(Some(key));
                }
                if let Some(v) = saved.snare_note {
                    snare_note.set(v);
                }
                if let Some(v) = saved.snare_channel {
                    snare_channel.set(v);
                }
                if let Some(bindings) = saved.midi_bindings.filter(|items| !items.is_empty()) {
                    midi_bindings.set(bindings);
                } else if saved.snare_note.is_some() || saved.snare_channel.is_some() {
                    let mut bindings = default_midi_bindings();
                    if let Some(snare) = bindings
                        .iter_mut()
                        .find(|binding| binding.instrument == Instrument::Snare)
                    {
                        snare.note = snare_note.get_untracked();
                        snare.channel = snare_channel.get_untracked();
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
                    dismiss_import_delete(pending_import_delete, hash);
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
                restore_library_focus();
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
                    // Issue 393: an explicit keyboard route to the full reset,
                    // so the double gesture is never the only way to reach it.
                    request_exercise_reset_for_keys();
                } else {
                    key_reset_run();
                }
            }
            // Every other key with a kit binding is a demo drum strike; keys
            // without one are left to the browser and any focused control.
            key if let Some((instrument, articulation)) = keyboard_drum_binding(key) => {
                event.prevent_default();
                key_hit(
                    web_sys::window().unwrap().performance().unwrap().now(),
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
    let save_snare_mute = save_current_settings.clone();
    let save_snare_reference_mode = save_current_settings.clone();
    let save_snare_volume = save_current_settings.clone();
    let save_loops = StoredValue::new_local(save_current_settings.clone());
    let save_repeat_bar = save_current_settings.clone();
    let save_repeat_tolerance = save_current_settings.clone();
    let save_diagnosis_view = StoredValue::new_local(save_current_settings.clone());
    let trial_begin_view = StoredValue::new_local(trial_begin_holder.clone());
    let pending_trial_view = StoredValue::new_local(pending_trial_recommendation.clone());
    let save_selection_all = save_current_settings.clone();
    let save_cal_reset = save_current_settings.clone();
    let save_cal_manual = save_current_settings.clone();
    let save_cal_apply = save_current_settings.clone();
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
    let cal_apply_view = StoredValue::new_local(cal_apply);
    let cal_retry_view = StoredValue::new_local(cal_retry);
    let cal_cancel_view = StoredValue::new_local(cal_cancel);
    let cal_reset_view = StoredValue::new_local(cal_reset);
    let save_cal_manual_view = StoredValue::new_local(save_cal_manual);
    let save_on_time = save_current_settings.clone();
    let save_excellent = save_current_settings.clone();
    let save_auto_statistics = save_current_settings.clone();
    // Entering the practice workspace closes onboarding for this session. The
    // opt-out is persisted only when "Don't show me this again" is checked.
    let enter_practice: Rc<dyn Fn()> = Rc::new(move || {
        let from_settings = onboarding_from_settings.get_untracked();
        warm_up_request.update(|request| *request += 1);
        warm_up_loading.set(false);
        warm_up_offer.set(false);
        if onboarding_skip.get_untracked() {
            save_onboarding_skip(true);
        }
        // With the picker pending this only dismisses the shared MIDI setup
        // for this launch; the player's own onboarding runs after selection.
        startup_setup_dismissed.set(true);
        onboarding_open.set(false);
        // Setup opened from Settings is a round trip: return keyboard focus to
        // the control that opened it instead of leaving it on the document.
        if from_settings {
            restore_settings_focus_deferred();
        }
    });
    let enter_practice_action = enter_practice.clone();
    let start_warm_up_onboarding = StoredValue::new_local(start_warm_up.clone());
    let start_warm_up_workspace = StoredValue::new_local(start_warm_up);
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
    view! {
      <section id="onboarding" class=move || if onboarding_open.get(){"onboarding"}else{"onboarding hidden"} aria-labelledby="onboarding-title">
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
            <button id="onboarding-warm-up" type="button" disabled=move || !warm_up_history_ready.get() || !warm_up_favourites_ready.get() || warm_up_loading.get() on:click=move |_|start_warm_up_onboarding.get_value()()>{move || if warm_up_loading.get(){"Preparing warm-up…"}else{"Start personalised warm-up"}}</button>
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
      <section id="profile-picker" class=move || if profile_picker_open.get() && !onboarding_open.get() {"player-picker"}else{"player-picker hidden"} role="dialog" aria-modal="true" aria-labelledby="profile-picker-title">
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
      <main class="app" inert=move || onboarding_open.get() || profile_picker_open.get()>
        <p class="exercise-heading sr-only" role="status"><span class="eyebrow">"CURRENT EXERCISE"</span><strong>{move || exercise.get().title}</strong></p>

          <section class=move || if highway.get() && !diagnostic_highway_disabled.get(){"workspace highway-workspace"}else{"workspace"}>
            <section id="score-card" class=move || if highway.get() && !diagnostic_highway_disabled.get(){"score-card highway-active"}else if notation_dark.get(){"score-card notation-dark"}else{"score-card"}>
              <Show when=move || warm_up_offer.get() && !onboarding_open.get()>
                <aside class="warm-up-offer" aria-label="Optional warm-up">
                  <span>"Start with a short session built from familiar exercises."</span>
                  <button id="workspace-warm-up" type="button" disabled=move || !warm_up_history_ready.get() || !warm_up_favourites_ready.get() || warm_up_loading.get() on:click=move |_|start_warm_up_workspace.get_value()()>{move || if warm_up_loading.get(){"Preparing…"}else{"Warm up"}}</button>
                  <button id="workspace-skip-warm-up" type="button" on:click=move |_|{warm_up_request.update(|request|*request+=1);warm_up_loading.set(false);warm_up_offer.set(false);}>"Skip"</button>
                </aside>
              </Show>
              <div class="score-meta">
                <div class="score-actions" role="group" aria-label="Workspace actions">
                  <button id="view-toggle" class="stats-trigger view-toggle" type="button" aria-label=move || if highway.get(){"Switch to Notation"}else{"Switch to Highway"} title=move || if highway.get(){"Switch to Notation"}else{"Switch to Highway"} on:click=move |_|{let next=!highway.get_untracked();highway.set(next);save_highway_mode(next);}>{move || if highway.get(){view!{<ListMusic size=19/>}.into_any()}else{view!{<ChartGantt size=19/>}.into_any()}}</button>
                  <button id="learning-paths-trigger" class=move || if active_pathway.get().is_some(){"stats-trigger pathway-active"}else{"stats-trigger"} type="button" aria-label=move || active_pathway.get().as_deref().and_then(learning_paths::path).map(|definition|format!("Learning paths · following {}",definition.title)).unwrap_or_else(||"Learning Paths".to_string()) title=move || active_pathway.get().as_deref().and_then(learning_paths::path).map(|definition|format!("Learning paths · following {}",definition.title)).unwrap_or_else(||"Learning paths".to_string()) aria-haspopup="dialog" aria-expanded=move || learning_paths_open.get().to_string() aria-pressed=move || active_pathway.get().is_some().to_string() on:click=move |_|{
                    // Issue 180: while a pathway is active, the highlighted
                    // trigger reopens that pathway's roadmap directly; without
                    // one it opens the overview as before.
                    if let Some(path_id)=active_pathway.get_untracked(){
                      selected_learning_path.set(path_id);
                      learning_paths_detail.set(true);
                    }
                    learning_paths_open.set(true);
                    focus_learning_paths_close();
                  }><Route size=19/></button>
                  <button id="midi-library-trigger" class="stats-trigger library-topbar-trigger" aria-label=move || format!("MIDI library · {} exercises",saved_imports.get().len()+builtin_catalogue().len()) title=move || format!("MIDI library · {} exercises",saved_imports.get().len()+builtin_catalogue().len()) aria-haspopup="dialog" aria-expanded=move || library_open.get().to_string() on:click=move |_|{
                    pending_import_delete.set(None);
                    library_open.set(true);
                    focus_library_close();
                  }><FolderOpen size=19/><span class="library-count" aria-hidden="true">{move || saved_imports.get().len()+builtin_catalogue().len()}</span></button>
                  <button id="stats-trigger" class="stats-trigger" aria-label="Stats" title="Performance history" aria-haspopup="dialog" aria-expanded=move || stats_open.get().to_string() on:click=move |_|{stats_open.set(true);focus_stats_close();practice_time_ms.set(None);let promise=load_practice_time();spawn_local(async move{match JsFuture::from(promise).await{Ok(value)=>practice_time_ms.set(value.as_f64()),Err(error)=>import_error.set(Some(format!("Practice time could not load: {error:?}")))}});}><ChartNoAxesCombined size=19/></button>
                  <button id="settings-trigger" class="stats-trigger settings-trigger" aria-label="Open settings" title="Rudiment settings" aria-haspopup="dialog" aria-expanded=move || settings_open.get().to_string() on:click=move |_|{diagnostics_open.set(false);settings_open.set(true);focus_settings_close();}><SettingsIcon size=19/></button>
                </div>
                <div class="metronome-context">
                  <div class="metronome-anchor">
                    <button id="visual-metronome" class="visual-metronome" type="button" aria-label=move || format!("Metronome settings, {:.0} BPM", bpm.get()) aria-haspopup="dialog" aria-controls="metronome-popover" aria-expanded=move || (context_popup.get()==Some(ContextPopup::Metronome)).to_string() on:click=move |_|context_popup.update(|popup|*popup=if *popup==Some(ContextPopup::Metronome){None}else{Some(ContextPopup::Metronome)})>
                      <span class=move || if subdivision.get()!=1 {"visual-metronome-beats subdivided"} else {"visual-metronome-beats"} aria-hidden="true">{move || {
                        let beats=beats_per_bar(&exercise.get()).round().max(1.0) as usize;
                        metronome_indicator_groups(beats,subdivision.get()).into_iter().map(|steps| view!{
                          <span class="visual-metronome-beat-group">{(0..steps).map(|step| view!{
                            <i class={if step==0 {"visual-metronome-beat"} else {"visual-metronome-subdivision"}}>
                              <span class="visual-metronome-glow"></span>
                              <span class="visual-metronome-highlight"></span>
                            </i>
                          }).collect_view()}</span>
                        }).collect_view()
                      }}</span>
                      <small class="visual-metronome-label" aria-hidden="true">{move || format!("{:.0} BPM", bpm.get())}</small>
                    </button>
                    <div id="metronome-popover" class=move || if context_popup.get()==Some(ContextPopup::Metronome){"bar-selection-popover metronome-popover"}else{"bar-selection-popover metronome-popover hidden"} role="dialog" aria-label="Metronome">
                      <div class="bar-selection-popover-head"><strong>"Metronome"</strong><button class="bar-selection-close" type="button" aria-label="Close metronome settings" on:click=move |_|{context_popup.set(None);focus_popup_trigger(ContextPopup::Metronome);}><X size=15/></button></div>
                      <MetronomeSettings bpm=bpm count_in=count_in subdivision=subdivision timbre=timbre metronome=metronome click_volume=click_volume snare_volume=snare_volume snare_muted=snare_muted error=metronome_preview_error change_tempo=change_tempo.clone() save=save_current_settings.clone() default_bpm=default_bpm popup=true/>
                    </div>
                  </div>
                </div>
              </div>
              <div id="notation" class="notation" role="region" aria-label="Musical notation" aria-live="off" tabindex="0"></div>
              // Coach drift cue (issue 533): the visual is pre-rendered while
              // Coach is on and only its data-cue attribute changes on a
              // transition, so CSS animates opacity/transform alone. It never
              // takes pointer events and the polite live region carries the
              // plain-language equivalent without announcing per hit.
              {move || adaptive_mode.get().then(|| view!{
                <div class="coach-cue" data-cue=move || coach_cue.get().as_str() aria-hidden="true">
                  <span class="coach-cue-icon coach-cue-rushing"><Rewind size=96/></span>
                  <span class="coach-cue-icon coach-cue-dragging"><FastForward size=96/></span>
                  <span class="coach-cue-label coach-cue-rushing">"Rushing"</span>
                  <span class="coach-cue-label coach-cue-dragging">"Dragging"</span>
                </div>
              })}
              <p class="coach-cue-live sr-only" aria-live="polite" aria-atomic="true">{move || if adaptive_mode.get() { coach_cue.get().announcement() } else { "" }}</p>
              <div id="highway" class=move || if highway.get() && !diagnostic_highway_disabled.get(){"highway-view"}else{"highway-view hidden"} role="region" aria-label="Drum highway">
                <div id="highway-timeline" class="highway-timeline"></div>
                <p id="highway-error" class="highway-error hidden" role="status"></p>
              </div>
              // The brief centrally positioned phase announcement (issue 208):
              // shown only during the count-in before the upcoming attempt,
              // non-interactive and cleared when the transport runs. It never
              // blocks input or playback; the existing status line keeps the
              // current phase visible throughout.
              {move || adaptive_splash.get().or_else(|| coach_preview_splash.clone()).map(|splash| view!{
                <aside class="adaptive-splash" role="status">
                  <strong class="adaptive-splash-heading">{splash.heading}</strong>
                  <span class="adaptive-splash-detail">{splash.detail}</span>
                </aside>
              })}
              // Issue 284: the pathway success announcement outlives the
              // results modal during the automatic transition and stays
              // visible while the next exercise loads, in the same
              // unobtrusive overlay presentation as the adaptive transitions.
              // While the modal is open the announcement lives inside the
              // modal instead, so the two never duplicate at once.
              {move || {
                if result_modal_open.get() {
                  return ().into_any();
                }
                path_announcement.get().map(|splash| view!{
                  <aside class="adaptive-splash learning-path-splash" role="status">
                    <strong class="adaptive-splash-heading">{splash.heading}</strong>
                    <span class="adaptive-splash-detail">{splash.detail}</span>
                  </aside>
                }).into_any()
              }}
              // #361: a lightweight, dismissible diagnosis at the settled
              // attempt boundary. It never changes tempo, metronome or
              // precision, never offers an automated cycle (that is part 2),
              // and routes practice through the existing manual bar selection.
              {move || diagnosis_prompt.get().map(|recommendation| {
                let range = recommendation.range;
                let explanation = recommendation.explanation.clone();
                let start_trial = {
                  let recommendation = recommendation.clone();
                  let begin_view = trial_begin_view;
                  let pending_view = pending_trial_view;
                  move |_| {
                    let begin = begin_view.get_value().borrow().as_ref().cloned();
                    let Some(begin) = begin else { return; };
                    if matches!(
                      phase.get_untracked().as_str(),
                      "running" | "count_in" | "starting"
                    ) {
                      // Never mutate the live attempt: the next musical
                      // boundary starts the focused cycle.
                      *pending_view.get_value().borrow_mut() =
                        Some(recommendation.clone());
                    } else {
                      begin(recommendation.clone());
                    }
                  }
                };
                let dismiss = {
                  let recommendation = recommendation.clone();
                  let policy = diagnosis_policy_view.get_value();
                  let save = save_diagnosis_view.get_value();
                  let pending_view = pending_trial_view;
                  move |_| {
                    pending_view.get_value().borrow_mut().take();
                    policy.borrow_mut().choose(DiagnosisChoice::Dismiss, &recommendation);
                    diagnosis_dismissed_key.set(Some(diagnosis_prompt_key(&recommendation)));
                    diagnosis_run_dismissed
                        .set(Some(diagnosis_recommendation_identity(&recommendation)));
                    diagnosis_prompt.set(None);
                    save();
                  }
                };
                let disable = {
                  let policy = diagnosis_policy_view.get_value();
                  let save = save_diagnosis_view.get_value();
                  let pending_view = pending_trial_view;
                  move |_| {
                    pending_view.get_value().borrow_mut().take();
                    policy.borrow_mut().disable();
                    diagnosis_prompt.set(None);
                    save();
                  }
                };
                view!{
                  <aside class="diagnosis-prompt" role="region" aria-label="Practice suggestion">
                    <strong class="diagnosis-heading">"A section keeps tripping you up"</strong>
                    <span class="diagnosis-explanation">{explanation}</span>
                    <div class="diagnosis-actions">
                      <button class="primary" on:click=start_trial>{format!("Start focused practice: bars {}-{}", range.start + 1, range.end + 1)}</button>
                      <button on:click=dismiss>"Dismiss"</button>
                      <button on:click=disable>"Don't show again"</button>
                    </div>
                  </aside>
                }
              })}
              // #362: the focused trial. It reports familiarisation, the
              // comparable clean streak, competence, and the honest
              // reassessment verdict; the learner always decides whether to
              // retry or exit, so the cycle never loops automatically.
              {move || trial_prompt.get().map(|prompt| {
                let range = prompt.range();
                let (heading, note) = match &prompt {
                  TrialPrompt::Practising { note, .. } => ("Focused practice", note.clone()),
                  TrialPrompt::NotComparable { note, .. } => ("Conditions changed", note.clone()),
                  TrialPrompt::Competent { note, .. } => ("Section competent", note.clone()),
                  TrialPrompt::Reassessed { verdict, note, .. } => (
                    match verdict {
                      ReassessmentVerdict::Improved => "Reassessment: improved",
                      ReassessmentVerdict::Comparable => "Reassessment: similar",
                      ReassessmentVerdict::StillDifficult => "Reassessment: still difficult",
                    },
                    note.clone(),
                  ),
                };
                let reassess = {
                  let save = save_diagnosis_view.get_value();
                  move |_| { trial_prompt.set(None); save(); }
                };
                let retry = {
                  let session = trial_session_view.get_value();
                  let save = save_diagnosis_view.get_value();
                  move |_| {
                    if let Some(session) = session.borrow_mut().as_mut() {
                      let range = session.retry_focus();
                      let held = session.hold().requested_ms();
                      let required = session.acceptance().required_clean_attempts;
                      let current_exercise = exercise.get_untracked();
                      let cap = context_cap_ms(
                        &current_exercise.hits,
                        bpm.get_untracked(),
                        &current_exercise.tempo_map,
                      );
                      selected_bars.set(range.bars().collect());
                      // A retry is another single-pass focused run; the
                      // original loop/repeat settings stay in the session for
                      // restoration when the trial really ends.
                      loops.set(session.single_pass_loops());
                      repeat_bar_until_good.set(false);
                      trial_precision_hold.set(Some(held));
                      precision_tolerance.set(
                        resolve_practice_tolerance(Some(held), None, cap).unwrap_or(held),
                      );
                      if phase.get_untracked() == "paused" {
                        selection_changed.set(true);
                      }
                      trial_prompt.set(Some(TrialPrompt::Practising {
                        range,
                        clean_streak: 0,
                        required,
                        note: "Another focused round; metronome and tolerance support may change one step at a time on sustained evidence, with the reason shown, and tempo rises only on sustained success.".into(),
                      }));
                      save();
                    }
                  }
                };
                let exit = {
                  let session = trial_session_view.get_value();
                  let save = save_diagnosis_view.get_value();
                  move |_| {
                    if let Some(mut session) = session.borrow_mut().take() {
                      let restored = session.cancel();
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
                      if phase.get_untracked() == "paused" {
                        selection_changed.set(true);
                      }
                    }
                    trial_precision_hold.set(None);
                    trial_prompt.set(None);
                    save();
                  }
                };
                view!{
                  <aside class="diagnosis-prompt" role="region" aria-label="Focused practice trial">
                    <strong class="diagnosis-heading">{heading}</strong>
                    <span class="diagnosis-explanation">{note}</span>
                    <div class="diagnosis-actions">
                      <button class="primary" on:click=retry>{format!("Practise bars {}-{} again", range.start + 1, range.end + 1)}</button>
                      <button on:click=reassess>"Reassess full exercise"</button>
                      <button on:click=exit>"Exit trial"</button>
                    </div>
                  </aside>
                }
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
                {move || {
                  // Issue 167: unobtrusive learning-path context for a fresh,
                  // path-initiated performance. It never replaces the result
                  // cards and never forces a new exercise; historical results
                  // opened from the statistics dialog keep their own view.
                  let Some(session)=displayed_result.get() else {return ().into_any()};
                  if historical_result.get().is_some(){return ().into_any()};
                  let Some(path_id)=learning_path_origin.get() else {return ().into_any()};
                  let Some(definition)=learning_paths::path(&path_id) else {return ().into_any()};
                  let history_value=history.get();
                  let stars=learning_paths::best_gold_stars(&session.exercise_id,&history_value);
                  let progress=learning_paths::path_progress(&path_id,&history_value);
                  let next=learning_paths::next_recommended_step(&path_id,&history_value);
                  let status=match progress{
                    Some(progress)=>format!("Best result {stars} of 3 gold stars \u{b7} {} of {} steps complete",progress.completed_steps,progress.total_steps),
                    None=>format!("Best result {stars} of 3 gold stars"),
                  };
                  // Issue 181: the progression action — and the visible
                  // automatic-advancement countdown beside it — belongs to a
                  // three-star result only. Anything below three stars keeps
                  // the unobtrusive context and the established retry controls
                  // without any next-exercise action or automatic advancement.
                  if session.stars()==3 && let Some(next_step)=next{
                    let next_title=learning_paths::catalogue_entry(next_step.exercise_id).map(|entry|entry.title.clone()).unwrap_or_else(||next_step.exercise_id.to_string());
                    let fire=fire_for_view.get_value();
                    let cancel=cancel_for_view.get_value();
                    view!{
                      <aside class="learning-path-result" aria-label="Learning path progress">
                        {move || path_announcement.get().map(|splash|view!{
                          <p class="learning-path-announcement" role="status">
                            <strong class="learning-path-announcement-heading">{splash.heading}</strong>
                            <span class="learning-path-announcement-detail">{splash.detail}</span>
                          </p>
                        })}
                        <span class="learning-path-result-path">{definition.title}</span>
                        <p role="status">{status}</p>
                        // The prominent manual action: immediately available,
                        // never waiting for the countdown, and sharing the
                        // single advancement entry point with it.
                        <button class="learning-path-next" on:click=move |_|fire()>{format!("Next exercise \u{b7} {next_title}")}</button>
                        <div class="learning-path-advance">
                          {move || path_advance_remaining.get().map(|remaining|view!{
                            <span class="learning-path-advance-countdown" role="timer">{format!("Advancing automatically in {} s",remaining.ceil() as u64)}</span>
                          })}
                          {move || {let pause=pause_for_view.get_value();let resume=resume_for_view.get_value();if path_advance_paused.get(){view!{
                            <button class="learning-path-advance-control" aria-label="Resume automatic advancement" on:click=move |_|resume()>"Resume"</button>
                          }.into_any()}else{view!{
                            <button class="learning-path-advance-control" aria-label="Pause automatic advancement" on:click=move |_|pause()>"Pause"</button>
                          }.into_any()}}}
                          <button class="learning-path-advance-control" aria-label="Cancel automatic advancement" on:click=move |_|cancel()>"Cancel"</button>
                        </div>
                      </aside>
                    }.into_any()
                  }else if next.is_some(){
                    // Below three stars: context only, no progression action.
                    view!{
                      <aside class="learning-path-result" aria-label="Learning path progress">
                        <span class="learning-path-result-path">{definition.title}</span>
                        <p role="status">{status}</p>
                      </aside>
                    }.into_any()
                  }else{
                    view!{
                      <aside class="learning-path-result" aria-label="Learning path progress">
                        {move || path_announcement.get().map(|splash|view!{
                          <p class="learning-path-announcement" role="status">
                            <strong class="learning-path-announcement-heading">{splash.heading}</strong>
                            <span class="learning-path-announcement-detail">{splash.detail}</span>
                          </p>
                        })}
                        <span class="learning-path-result-path">{definition.title}</span>
                        <p role="status">{format!("{status} \u{b7} path complete")}</p>
                        <button on:click=move |_|{result_modal_open.set(false);result_dismiss_after_ms.set(f64::INFINITY);learning_paths_detail.set(true);learning_paths_open.set(true);focus_learning_paths_close();}>"Open learning paths"</button>
                      </aside>
                    }.into_any()
                  }
                }}
                </div>
                <footer class="summary-footer"><p>{move || displayed_result.get().map(|session|format!("{} extra · {} wrong drum{}",session.summary.extras,session.summary.wrong_instrument,if session.summary.wrong_instrument==1{""}else{"s"})).unwrap_or_default()}</p><div class="result-actions"><button on:click={let cancel=cancel_for_footer.clone();move |_|dismiss_result(result_modal_open,result_dismiss_after_ms,historical_result,stats_open,&cancel)}>{move || if historical_result.get().is_some(){"Back to history"}else{"Back to score"}}</button><button class=move || if historical_result.get().is_some(){"primary hidden"}else{"primary"} on:click={let start=start_new_run.clone();let presenter=presenter_view.clone();let cancel=cancel_for_footer.clone();move |_|{cancel();result_modal_open.set(false);result_dismiss_after_ms.set(f64::INFINITY);observed.set(vec![]);presenter.replace(vec![]);result.set(None);progress.set(-1.0);timeline_beat.set(-1.0);start(ExecutionStart::resolve(CountIn::from_stored(count_in.get_untracked()),false));}}>"Perform again"</button></div></footer>
                </section>
              </div>
            </section>
            <section class="practice-controls">
              <div class="transport">
                <button id="restart-button" class=move || { if restart_shows_defaults_hint() {"restart-button exercise-modified"} else {"restart-button"} } type="button" aria-label=move || if restart_shows_defaults_hint() {"Restart practice. Double-tap for defaults"} else {"Restart practice"} aria-describedby="restart-defaults-hint" title="Restart practice. Double-tap, or press Shift+R, to restore exercise defaults" on:click={let restart=restart_activation.clone();move |_|{restart();}}><span class="transport-icon" aria-hidden="true"><RotateCcw size=24/></span><small class="restart-defaults-visible" aria-hidden="true">"Double-tap for defaults"</small><span id="restart-defaults-hint" class="sr-only">"Double-tap to restore exercise defaults, or press Shift+R."</span></button>
                <button class="primary start-button" aria-label=move || match phase.get().as_str(){"running"|"count_in"|"starting"=>String::from("Pause"),"paused" if selection_changed.get()=>String::from("Start selected bars"),"paused"=>String::from("Resume"),_=>{if adaptive_mode.get(){String::from("Start practice Hit your drum to start Start performance")}else{let sequence=bar_sequence.get();if sequence.bars().len()==sequence.total_bars()&&loops.get()==1{String::from("Start performance Hit your drum to start Start practice")}else{String::from("Start practice Hit your drum to start Start performance")}}}} on:click={let start=start_new_run.clone();let pause=button_pause.clone();let resume=button_resume.clone();let presenter=presenter_view.clone();move |_|match phase.get_untracked().as_str(){"running"|"count_in"|"starting"=>pause(),"paused"=>resume(),_=>{observed.set(vec![]);presenter.replace(vec![]);result.set(None);input_mode.set(if selected_midi.get_untracked().is_some(){InputSource::Midi}else{InputSource::Demo});start(ExecutionStart::resolve(CountIn::from_stored(count_in.get_untracked()),false));}}}><span class="transport-action-label"><span class="transport-icon" aria-hidden="true">{move || if matches!(phase.get().as_str(),"running"|"count_in"|"starting"){view!{<Pause size=21/>}.into_any()}else{view!{<Play size=21 fill="currentColor"/>}.into_any()}}</span><span>{move || match phase.get().as_str(){"running"|"count_in"|"starting"=>"Pause","paused" if selection_changed.get()=>"Start selected bars","paused"=>"Resume",_=>{if adaptive_mode.get(){"Start practice "}else{let sequence=bar_sequence.get();if sequence.bars().len()==sequence.total_bars()&&loops.get()==1{"Start performance "}else{"Start practice "}}}}}</span></span><small class=move || if phase.get()=="idle"{"start-instruction"}else{"start-instruction hidden"}>"Hit your drum to start"</small></button>
                <button class="adaptive-button" type="button" aria-pressed=move || adaptive_mode.get().to_string() aria-label="Coach" title="Coach" on:click={let toggle=toggle_adaptive.clone();move |_|{toggle();}}><span class="transport-action-label"><span class="transport-icon" aria-hidden="true"><TrendingUp size=21/></span><span>"Coach"</span></span></button>
              // The adaptive status replaces the timing key while an adaptive
              // session owns the run, and the key returns when the session
              // ends. Both occupy the fourth transport column beside the
              // compact Adaptive toggle, which now sits immediately to the
              // right of the Start button (issue 168).
              {move || if adaptive_session_active.get() || coach_preview_active {adaptive_status.get().map(|status|view!{<p class="adaptive-status" role="status">{status.reason()}</p>}.into_any()).unwrap_or_else(||().into_any())}else{().into_any()}}
              {coach_preview_active.then(|| view!{<span class="sr-only" data-coach-preview-codes=coach_preview_codes.clone()>{coach_preview_codes.clone()}</span>})}
              {move || if adaptive_session_active.get(){().into_any()}else{view!{
                <aside class="timing-key" aria-label="Timing feedback key">
                  <span class="perfect"><i aria-hidden="true"></i>"Perfect"</span>
                  <span class="good"><i aria-hidden="true"></i>"Good"</span>
                  <span class="early"><i aria-hidden="true"></i>"Early"</span>
                  <span class="late"><i aria-hidden="true"></i>"Late"</span>
                  <span class="unmatched"><i aria-hidden="true"></i>"Unmatched"</span>
                </aside>
              }.into_any()}}
              </div>
            </section>
          </section>

            <Show when=move || pending_exercise_reset.get()>
              <div class="delete-confirm-backdrop" on:click=move |_|{let cancel=close_exercise_reset_view.get_value();cancel();}>
                <section id="reset-exercise-dialog" class="delete-confirm-dialog" role="alertdialog" aria-modal="true" aria-labelledby="reset-exercise-title" aria-describedby="reset-exercise-description" on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
                  match event.key().as_str(){
                    "Escape"=>{event.prevent_default();event.stop_propagation();let cancel=close_exercise_reset_view.get_value();cancel();},
                    "Tab"=>{trap_dialog_tab(&event,"#reset-exercise-dialog");},
                    _=>{event.stop_propagation();},
                  }
                }>
                  <span class="eyebrow">"EXERCISE RESET"</span>
                  <h2 id="reset-exercise-title">"Reset exercise to defaults?"</h2>
                  <p id="reset-exercise-description">"Restore the original tempo, select all bars and reset looping. Your saved scores and learning progress will be kept."</p>
                  <div class="delete-confirm-actions">
                    <button id="reset-exercise-cancel" on:click=move |_|{let cancel=close_exercise_reset_view.get_value();cancel();}>"Cancel"</button>
                    <button id="reset-exercise-confirm" class="delete-confirm-danger" on:click=move |_|{let confirm=confirm_exercise_reset_view.get_value();confirm();}>"Reset exercise"</button>
                  </div>
                </section>
              </div>
            </Show>

            <div class=move || if library_open.get(){"stats-backdrop library-backdrop"}else{"stats-backdrop library-backdrop hidden"} on:click=move |_|{pending_import_delete.set(None);library_open.set(false);restore_library_focus();}>
              <section id="midi-library-dialog" class="stats-modal library-modal" role="dialog" aria-modal="true" aria-labelledby="midi-library-title" inert=move || pending_import_delete.get().is_some() on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
                match event.key().as_str(){
                  "Escape"=>{event.prevent_default();event.stop_propagation();pending_import_delete.set(None);library_open.set(false);restore_library_focus();},
                  "Tab"=>trap_dialog_tab(&event,"#midi-library-dialog"),
                  "j"|"J"|"r"|"R" if !keyboard_targets_form_field(&event)=>{event.prevent_default();event.stop_propagation();},
                  " " if !keyboard_targets_control(&event)&&!keyboard_targets_form_field(&event)=>{event.prevent_default();event.stop_propagation();},
                  _=>{},
                }
              }>
                <div class="stats-modal-header library-modal-header">
                  <div><span class="eyebrow">"EXERCISES"</span><h2 id="midi-library-title">"MIDI library"</h2><p>{move || format!("{} built-in · {} personal",builtin_catalogue().len(),saved_imports.get().len())}</p></div>
                  <div class="library-header-actions">
                    <button class="library-import" on:click={let callback=choose_cb.clone();let stop=stop_for_import.clone();move |_|{
                      stop();
                      choose_midi(callback.as_ref().as_ref().unchecked_ref(), MAX_MIDI_FILE_BYTES);
                    }}>"Import MIDI"</button>
                    <button id="midi-library-close" aria-label="Close MIDI library" on:click=move |_|{pending_import_delete.set(None);library_open.set(false);restore_library_focus();}><X size=20/></button>
                  </div>
                </div>
                <section class="library-current-file" aria-label="Current file information">
                  <div class="library-current-file-heading">
                    <div><span class="eyebrow">"CURRENT FILE"</span><strong>{move || if imported_name.get().is_empty(){exercise.get().title}else{imported_name.get()}}</strong></div>
                    <span>{move || format!("{} playable drum track{}",exercise.get().playable_tracks.len(),if exercise.get().playable_tracks.len()==1{""}else{"s"})}</span>
                  </div>
                  <label class={move || if exercise.get().playable_tracks.len()>1{"track-picker"}else{"track-picker hidden"}}>"Drum track"<select aria-label="Drum track" prop:value=move || exercise.get().selected_track.to_string() on:change=move |event|{let index=event_target_value(&event).parse::<usize>().unwrap_or(0);if let Ok(parsed)=parse_midi(&imported_bytes.get_untracked(),&imported_name.get_untracked(),Some(index)){exercise.set(parsed);}}>{move || exercise.get().playable_tracks.into_iter().map(|track|view!{<option value=track.index.to_string()>{track.name}</option>}).collect_view()}</select></label>
                  <ul class={move || if exercise.get().warnings.is_empty(){"file-warnings hidden"}else{"file-warnings"}}>{move || exercise.get().warnings.into_iter().map(|warning|view!{<li>{warning}</li>}).collect_view()}</ul>
                </section>
                <div class="library-filter-bar">
                  <input class="library-search" type="search" placeholder="Search exercises" aria-label="Search exercises" prop:value=move || library_search.get() on:input=move |event|library_search.set(event_target_value(&event)) on:keydown=move |event:web_sys::KeyboardEvent|{
                    // Enter (or the mobile keyboard's Search/Go action)
                    // releases input focus so the on-screen keyboard closes,
                    // while the query and filtered results stay untouched.
                    if event.key()=="Enter"{
                      event.prevent_default();
                      if let Some(field)=event.target().and_then(|target|target.dyn_into::<web_sys::HtmlInputElement>().ok()){
                        let _=field.blur();
                      }
                    }
                  }/>
                  <button id="library-filters-toggle" class="library-filters-toggle" type="button" aria-controls="library-filter-panel" aria-expanded=move || library_filters_expanded.get().to_string() on:click=move |_|library_filters_expanded.update(|open|*open = !*open)>{move || {let count=library_active_filters.get();if count>0{format!("Filters ({count})")}else{"Filters".to_string()}}}</button>
                </div>
                <div id="library-filter-panel" class=move || if library_filters_expanded.get(){"library-filter-panel"}else{"library-filter-panel hidden"} role="group" aria-label="Exercise filters">
                  <select aria-label="Exercise source" prop:value=move || library_source.get() on:change=move |event|library_source.set(event_target_value(&event))><option value="All">"All sources"</option><option value="Built-in">"Built-in"</option><option value="Your imports">"Your imports"</option></select>
                  <select aria-label="Exercise difficulty" disabled=move || library_source.get()=="Your imports" prop:value=move || library_difficulty.get().map(Difficulty::label).unwrap_or("All") on:change=move |event|{let value=event_target_value(&event);library_difficulty.set(parse_difficulty_label(value.as_str()));}><option value="All">"All levels"</option><option value="Beginner">"Beginner"</option><option value="Intermediate">"Intermediate"</option><option value="Advanced">"Advanced"</option></select>
                  <select aria-label="Exercise type" disabled=move || library_source.get()=="Your imports" prop:value=move || library_type.get() on:change=move |event|library_type.set(event_target_value(&event))><option value="All">"All types"</option><option value="Rudiment">"Rudiment"</option><option value="Technical Exercise">"Technical Exercise"</option><option value="Pyramid">"Pyramid"</option><option value="Groove">"Groove"</option><option value="Warm-up">"Warm-up"</option></select>
                  <select aria-label="Exercise technique" disabled=move || library_source.get()=="Your imports" prop:value=move || library_technique.get() on:change=move |event|library_technique.set(event_target_value(&event))><option value="All">"All techniques"</option><option value="Accents">"Accents"</option><option value="Coordination">"Coordination"</option><option value="Doubles">"Doubles"</option><option value="Drags">"Drags"</option><option value="Flams">"Flams"</option><option value="Ghost notes">"Ghost notes"</option><option value="Grooves">"Grooves"</option><option value="Paradiddles">"Paradiddles"</option><option value="Rolls">"Rolls"</option><option value="Singles">"Singles"</option><option value="Subdivisions">"Subdivisions"</option></select>
                  <select aria-label="Exercise instruments" disabled=move || library_source.get()=="Your imports" prop:value=move || library_instruments.get() on:change=move |event|library_instruments.set(event_target_value(&event))><option value="All">"All instruments"</option><option value="Snare">"Snare"</option><option value="Snare, Kick">"Snare, Kick"</option><option value="Snare, Hi-hat, Kick">"Snare, Hi-hat, Kick"</option><option value="Snare, Hi-hat, Kick, Toms">"Snare, Hi-hat, Kick, Toms"</option></select>
                  <label class="library-favourites-filter"><input type="checkbox" aria-label="Favourites only" prop:checked=move || library_favourites_only.get() on:change=move |event|library_favourites_only.set(event_target_checked(&event))/><span>"★ Only"</span></label>
                  <button class="library-reset" aria-label="Clear all library filters" on:click=move |_|{library_source.set("All".into());library_search.set(String::new());library_difficulty.set(None);library_type.set("All".into());library_technique.set("All".into());library_instruments.set("All".into());library_favourites_only.set(false);}>"Clear all"</button>
                </div>
                <p class="library-result-count" role="status">{move || {
                  let source=library_source.get();
                  let (matching,total)=(library_builtin_results.get().len()+library_import_results.get().len(),match source.as_str(){
                    "Built-in"=>builtin_catalogue().len(),
                    "Your imports"=>saved_imports.get().len(),
                    _=>builtin_catalogue().len()+saved_imports.get().len(),
                  });
                  format!("{} of {} exercises",matching,total)
                }}</p>
                <div class="library-page" role="list">
                  {move || {
                    let builtin_items: Vec<&'static BuiltinRudiment>=library_builtin_results.get();
                    let import_items: Vec<SavedMidiImport>=library_import_results.get();
                    if builtin_items.is_empty()&&import_items.is_empty(){
                      let source=library_source.get_untracked();
                      let (title,hint)=if source=="Your imports"&&saved_imports.get_untracked().is_empty(){
                        ("No personal imports yet","Import a MIDI file to add it to your library on this device.")
                      }else if library_favourites_only.get_untracked()&&favourites.get_untracked().builtin.len()+favourites.get_untracked().personal.len()>0{
                        ("No matching favourites","Adjust the search or filters, or reset them to see your starred exercises.")
                      }else if library_favourites_only.get_untracked(){
                        ("No favourites yet","Use the star on any exercise to keep it handy across every visit.")
                      }else{
                        ("No matching exercises","Adjust the search or filters, or reset them to see every exercise.")
                      };
                      view!{<div class="library-empty-state"><strong>{title}</strong><span>{hint}</span></div>}.into_any()
                    }else{
                      builtin_items.into_iter().map(|item|{
                        let midi_url=format!("public/exercises/rudiments/{}.mid",item.id);
                        let load_name=format!("{}.mid",item.title);
                        let load_id=item.id.clone();
                                                view!{
                          <article class="library-card bundled-entry" role="listitem">
                            <button class="library-load" on:click=move |_|{
                              library_open.set(false);
                              restore_library_focus();
                              load_bundled_from_library(&midi_url,&load_name,&load_id);
                            }><strong>{item.title.clone()}</strong><small>{format!("{} · {} · {}",item.difficulty.label(),builtin_type(item),builtin_instruments(item))}</small><small>{item.description.clone()}</small></button>
                            <button class=move || if favourites.get().builtin.contains(&item.id){"library-favourite active"}else{"library-favourite"} aria-pressed=move || favourites.get().builtin.contains(&item.id).to_string() aria-label=move || if favourites.get().builtin.contains(&item.id){format!("Remove {} from favourites",item.title)}else{format!("Add {} to favourites",item.title)} on:click=move |event:web_sys::MouseEvent|{
                              event.stop_propagation();
                              favourites.update(|value|value.toggle_builtin(&item.id));
                              persist_favourites(favourites.get_untracked(),import_error);
                            }><span aria-hidden="true"><Star size=14/></span></button>
                          </article>
                        }.into_any()
                      }).chain(import_items.into_iter().map(|item|{
                        let hash=item.hash.clone();
                        let name=item.name.clone();
                        let duplicate_name=saved_imports.get_untracked().iter().filter(|saved|saved.name==name).count()>1;
                        let display_name=if duplicate_name{format!("{} · {}",name,&hash[..6])}else{name.clone()};
                        let class_hash=hash.clone();
                        let load_hash=hash.clone();
                        let delete_hash=hash.clone();
                        let delete_name=name.clone();
                        let fav_hash=hash.clone();
                        let fav_hash_class=fav_hash.clone();
                        let fav_hash_pressed=fav_hash.clone();
                        let fav_hash_label=fav_hash.clone();
                        view!{
                          <article class="library-card personal-library-card" role="listitem">
                            <button class=move || if selected_import.get().as_deref()==Some(class_hash.as_str()){"library-load selected"}else{"library-load"} aria-current=move || if selected_import.get().as_deref()==Some(hash.as_str()){"true"}else{"false"} on:click=move |_|{
                              library_open.set(false);
                              restore_library_focus();
                              let hash=load_hash.clone();
                              spawn_local(async move{
                                if let Err(error)=JsFuture::from(load_saved_import(&hash)).await{
                                  import_error.set(Some(format!("Saved MIDI file could not be loaded: {}",error.as_string().unwrap_or_else(||format!("{error:?}")))));
                                }
                              });
                            }><strong>{display_name}</strong><small>"Saved on this device"</small></button>
                            <button class=move || if favourites.get().personal.contains(&fav_hash_class){"library-favourite active"}else{"library-favourite"} aria-pressed=move || favourites.get().personal.contains(&fav_hash_pressed).to_string() aria-label=move || if favourites.get().personal.contains(&fav_hash_label){format!("Remove {name} from favourites")}else{format!("Add {name} to favourites")} on:click=move |event:web_sys::MouseEvent|{
                              event.stop_propagation();
                              favourites.update(|value|value.toggle_personal(fav_hash.as_str()));
                              persist_favourites(favourites.get_untracked(),import_error);
                            }><span aria-hidden="true"><Star size=14/></span></button>
                            <button id=format!("delete-import-{delete_hash}") class="library-delete" aria-label=format!("Delete {delete_name}") on:click=move |event:web_sys::MouseEvent|{
                              event.stop_propagation();
                              pending_import_delete.set(Some((delete_hash.clone(),delete_name.clone())));
                              focus_import_delete_cancel();
                            }>"Delete"</button>
                          </article>
                        }.into_any()
                      })).collect_view().into_any()
                    }
                  }}
                </div>
              </section>
              {move || pending_import_delete.get().map(|(hash,name)|{
                let backdrop_hash=hash.clone();
                let cancel_hash=hash.clone();
                let confirm_hash=hash.clone();
                view!{
                  <div class="delete-confirm-backdrop" on:click=move |event:web_sys::MouseEvent|{event.stop_propagation();dismiss_import_delete(pending_import_delete,backdrop_hash.clone());}>
                    <section id="import-delete-dialog" class="delete-confirm-dialog" role="alertdialog" aria-modal="true" aria-labelledby="import-delete-title" aria-describedby="import-delete-description" on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
                      if event.key()=="Tab"{
                        trap_dialog_tab(&event,"#import-delete-dialog");
                        event.stop_propagation();
                      }
                    }>
                      <span class="eyebrow">"REMOVE IMPORT"</span>
                      <h2 id="import-delete-title">"Delete MIDI file?"</h2>
                      <p id="import-delete-description">{format!("“{name}” will be permanently removed from the MIDI library on this browser.")}</p>
                      <div class="delete-confirm-actions">
                        <button id="import-delete-cancel" on:click=move |event:web_sys::MouseEvent|{event.stop_propagation();dismiss_import_delete(pending_import_delete,cancel_hash.clone());}>"Cancel"</button>
                        <button class="delete-confirm-danger" on:click=move |event:web_sys::MouseEvent|{
                          event.stop_propagation();
                          pending_import_delete.set(None);
                          focus_library_close();
                          let hash=confirm_hash.clone();
                          spawn_local(async move{
                            match JsFuture::from(delete_import(&hash)).await{
                              Ok(_)=>{
                                saved_imports.update(|items|items.retain(|item|item.hash!=hash));
                                // A deleted import leaves no dangling favourite.
                                favourites.update(|value|value.personal.retain(|id|id!=&hash));
                                persist_favourites(favourites.get_untracked(),import_error);
                                if selected_import.get_untracked().as_deref()==Some(hash.as_str()){
                                  selected_import.set(None);
                                  if let Err(error)=JsFuture::from(save_last_import(JsValue::NULL)).await{
                                    import_error.set(Some(format!("File deleted, but the last-selection setting could not be updated: {}",error.as_string().unwrap_or_else(||format!("{error:?}")))));
                                  }
                                }
                              }
                              Err(error)=>import_error.set(Some(format!("Could not delete saved MIDI file: {}",error.as_string().unwrap_or_else(||format!("{error:?}"))))),
                            }
                          });
                        }>"Delete file"</button>
                      </div>
                    </section>
                  </div>
                }
              })}
            </div>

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

        {move || if learning_paths_open.get(){
          view!{
            <div class="stats-backdrop" on:click=move |_|{learning_paths_open.set(false);restore_learning_paths_focus();}>
              <section id="learning-paths-dialog" class="stats-modal learning-paths-modal" role="dialog" aria-modal="true" aria-labelledby="learning-paths-title" on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
                match event.key().as_str(){
                  "Escape"=>{event.prevent_default();learning_paths_open.set(false);restore_learning_paths_focus();},
                  "Tab"=>trap_dialog_tab(&event,"#learning-paths-dialog"),
                  _=>{},
                }
              }>
                <div class="stats-modal-header">
                  <div><span class="eyebrow">"LEARNING PATHS"</span><h2 id="learning-paths-title">"Learning paths"</h2></div>
                  <button id="learning-paths-close" autofocus=true aria-label="Close learning paths" on:click=move |_|{learning_paths_open.set(false);restore_learning_paths_focus();}><X size=20/></button>
                </div>
                {move || if learning_paths_detail.get(){
                  let path_id=selected_learning_path.get();
                  let Some(definition)=learning_paths::path(&path_id) else {return ().into_any()};
                  let history_value=history.get();
                  // Issue 180: the exercise currently loaded in the workspace is
                  // marked in the roadmap when it belongs to this pathway.
                  let current_exercise_id=exercise.get().id;
                  let steps=learning_paths::path_steps(&path_id).unwrap_or_default();
                  let next=learning_paths::next_recommended_step(&path_id,&history_value);
                  let complete=learning_paths::path_complete(&path_id,&history_value);
                  let progress=learning_paths::path_progress(&path_id,&history_value);
                  view!{
                    <div class="learning-path-detail">
                      <div class="learning-path-detail-head">
                        <button class="learning-path-back" aria-label="Back to all learning paths" on:click=move |_|learning_paths_detail.set(false)>"\u{2190} All paths"</button>
                        {if active_pathway.get().as_deref()==Some(path_id.as_str()){
                          // Issue 180: the unambiguous exit action. It clears the
                          // active pathway context (highlight, direct roadmap
                          // reopen and result-dialog context) and returns to
                          // standalone practice; saved pathway progress in the
                          // performance history is never touched.
                          // Issue 561: exiting keeps the Learning Paths modal
                          // open and returns to its overview so another path
                          // can be browsed or chosen immediately. Focus stays
                          // inside the still-open dialog.
                          let exit_title=definition.title;
                          view!{<button class="learning-path-exit" aria-label=format!("Exit Pathway · {exit_title}") on:click=move |_|{
                            active_pathway.set(None);
                            learning_path_origin.set(None);
                            learning_paths_detail.set(false);
                            focus_learning_paths_close();
                          }>"Exit Pathway"</button>}.into_any()
                        }else{().into_any()}}
                      </div>
                      <h3>{definition.title}</h3>
                      <p class="learning-path-progress" role="status">{progress.map(|progress|format!("{} of {} completed \u{b7} {:.0}% complete",progress.completed_steps,progress.total_steps,progress.percent)).unwrap_or_default()}</p>
                      {if complete{view!{<p class="learning-path-complete" role="status">"Every step in this path has earned three gold stars. Replay any step to improve, or start again from the top."</p>}.into_any()}else{().into_any()}}
                      <div id="learning-path-step-list" class="learning-path-steps" aria-label="Path roadmap">
                        {definition.stages.iter().enumerate().map(|(stage_index,stage)|{
                          let stage_title=stage.title;
                          view!{
                            <section class="learning-path-stage">
                              <h4>{stage_title}</h4>
                              {steps.iter().filter(|step|step.stage_index==stage_index).filter_map(|step|{
                                let entry=learning_paths::catalogue_entry(step.exercise_id)?;
                                let status=learning_paths::step_status(step,&history_value);
                                let recommended=next.as_ref().is_some_and(|next|next.position==step.position);
                                let is_current=step.exercise_id==current_exercise_id;
                                let step_id=format!("learning-path-step-{}",step.position);
                                let stars=match status{learning_paths::StepStatus::Attempted{best_stars}=>best_stars,learning_paths::StepStatus::Completed=>3,_=>0};
                                let class=match status{
                                  learning_paths::StepStatus::Completed=>"learning-path-step completed",
                                  learning_paths::StepStatus::Attempted{..}=>"learning-path-step in-progress",
                                  _=>"learning-path-step",
                                };
                                let class=if recommended{format!("{class} recommended")}else{class.to_string()};
                                let class=if is_current{format!("{class} current")}else{class};
                                let status_label=match status{
                                  learning_paths::StepStatus::Completed=>"Completed",
                                  learning_paths::StepStatus::Attempted{..}=>"In progress",
                                  _=>"Not attempted",
                                };
                                let meta=match step.pas_number{Some(number)=>format!("\u{b7} PAS {number}"),None=>String::new()};
                                let label=match status{
                                  learning_paths::StepStatus::Completed=>format!("{}: completed, best result 3 of 3 gold stars",entry.title),
                                  learning_paths::StepStatus::Attempted{best_stars}=>format!("{}: in progress, best result {best_stars} of 3 gold stars",entry.title),
                                  _=>format!("{}: not attempted",entry.title),
                                };
                                let label=if recommended{format!("{label}, up next")}else{label};
                                let label=if is_current{format!("{label}, currently loaded in the workspace")}else{label};
                                let load_exercise=step.exercise_id;
                                let load_path=step.path_id;
                                Some(view!{
                                  <button id=step_id class=class type="button" aria-current=if recommended{"true"}else{"false"} aria-label=label.clone() title=label.clone() on:click=move |_|load_bundled_path_step(load_path,load_exercise,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway)>
                                    <span class="learning-path-step-head"><strong>{entry.title.clone()}</strong>
                                      {if recommended{view!{<span class="learning-path-recommended" aria-hidden="true">"Up next"</span>}.into_any()}else{().into_any()}}
                                      {if is_current{view!{<span class="learning-path-current" aria-hidden="true">"Current"</span>}.into_any()}else{().into_any()}}
                                    </span>
                                    <small>{format!("{}{}",entry.difficulty.label(),if meta.is_empty(){String::new()}else{format!(" {meta}")})}</small>
                                    <span class="learning-path-stars" aria-hidden="true">
                                      {(0..3).map(|index|view!{<Star size=13 fill=if index<stars{"currentColor"}else{"none"}/>}).collect_view()}
                                    </span>
                                    <span class="learning-path-status">{status_label}</span>
                                  </button>
                                })}).collect_view()}
                            </section>
                          }
                        }).collect_view()}
                      </div>
                      <footer class="learning-path-footer">
                        {if let Some(next_step)=next{
                          let load_path=next_step.path_id;
                          let load_exercise=next_step.exercise_id;
                          let title=learning_paths::catalogue_entry(next_step.exercise_id).map(|entry|entry.title.clone()).unwrap_or_else(||next_step.exercise_id.to_string());
                          view!{<button class="primary learning-path-continue" on:click=move |_|load_bundled_path_step(load_path,load_exercise,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway)>{format!("Practise {title}")}</button>}.into_any()
                        }else if let Some(first)=steps.first(){
                          let load_path=first.path_id;
                          let load_exercise=first.exercise_id;
                          view!{<button class="primary learning-path-continue" on:click=move |_|load_bundled_path_step(load_path,load_exercise,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway)>"Replay from the start"</button>}.into_any()
                        }else{().into_any()}}
                      </footer>
                    </div>
                  }.into_any()
                }else{
                  view!{
                    <div class="learning-path-overview">
                      {learning_paths::learning_paths().iter().map(|definition|{
                        let path_id=definition.id;
                        view!{
                          <article class="learning-path-card">
                            <h3>{definition.title}</h3>
                            <p>{definition.description}</p>
                            <div class="learning-path-card-meta">
                              {move || {let progress=learning_paths::path_progress(path_id,&history.get());view!{<span class="learning-path-progress" role="status">{progress.map(|progress|format!("{} of {} completed \u{b7} {:.0}% complete",progress.completed_steps,progress.total_steps,progress.percent)).unwrap_or_default()}</span>}.into_any()}}
                              {move || {let percent=learning_paths::path_progress(path_id,&history.get()).map(|progress|progress.percent).unwrap_or(0.0);view!{<span class="learning-path-bar" aria-hidden="true"><i style=move || format!("width:{:.0}%",percent)></i></span>}.into_any()}}
                            </div>
                            <button class="learning-path-continue" aria-label=format!("Continue {}",definition.title) on:click=move |_|{selected_learning_path.set(path_id.to_string());active_pathway.set(Some(path_id.to_string()));learning_paths_detail.set(true);}>"Continue"</button>
                          </article>
                        }
                      }).collect_view()}
                    </div>
                  }.into_any()
                }}
              </section>
            </div>
          }.into_any()
        }else{().into_any()}}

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
              <p class="help">"Coach assesses the whole exercise uninterrupted. It observes a few familiarisation attempts, then changes one difficulty dimension at a time: it adds metronome support before lowering the tempo, raises the tempo after sustained clean success and isolates the bars that keep failing. Select it with the Coach toggle in the transport controls; while the toggle is on, Start and Restart run Coach sessions, and switching it off returns to normal practice without stopping playback."</p>
              <label>{move || format!("Minimum BPM · {}", adaptive_settings.get().min_bpm)}<input type="range" min="20" max="100" step="1" prop:value=move || adaptive_settings.get().min_bpm on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(30.0); adaptive_settings.update(|s| s.min_bpm=v); save_adaptive_settings();}/></label>
              <label>{move || format!("Maximum BPM · {}", adaptive_settings.get().max_bpm)}<input type="range" min="100" max="250" step="1" prop:value=move || adaptive_settings.get().max_bpm on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(250.0); adaptive_settings.update(|s| s.max_bpm=v); save_adaptive_settings();}/></label>
              <label>{move || format!("Tempo increase after a clean pass · {} BPM", adaptive_settings.get().tempo_increase_bpm)}<input type="range" min="1" max="20" step="1" prop:value=move || adaptive_settings.get().tempo_increase_bpm on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(10.0); adaptive_settings.update(|s| s.tempo_increase_bpm=v); save_adaptive_settings();}/></label>
              <label>{move || format!("Failures before slowing · {}", adaptive_settings.get().failures_before_slowdown)}<input type="range" min="1" max="5" step="1" prop:value=move || adaptive_settings.get().failures_before_slowdown on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(3); adaptive_settings.update(|s| s.failures_before_slowdown=v); save_adaptive_settings();}/></label>
              <label>{move || format!("Slowdown · {} BPM", adaptive_settings.get().slowdown_bpm)}<input type="range" min="1" max="20" step="1" prop:value=move || adaptive_settings.get().slowdown_bpm on:input=move |event|{let v=event_target_value(&event).parse().unwrap_or(5.0); adaptive_settings.update(|s| s.slowdown_bpm=v); save_adaptive_settings();}/></label>
              <button on:click=move |_|{adaptive_settings.set(AdaptiveSettings::default()); save_adaptive_settings();}>"Restore defaults"</button>
            </section>
            <section><h3>"Practice repeats"</h3>
              <label class="toggle-row"><span>"Repeat until successful"<small>"A failed bar is tried again; every failed attempt still reduces the final performance score."</small></span><input aria-label="Repeat bar until Good" type="checkbox" disabled=move || adaptive_mode.get() || adaptive_session_active.get() || trial_prompt.get().is_some() prop:checked=move || repeat_bar_until_good.get() on:change={let save=save_repeat_bar.clone();move |event|{repeat_bar_until_good.set(event_target_checked(&event));save();}}/></label>
              <label>"Required accuracy"<select aria-label="Repeat tolerance" prop:value=move || match repeat_tolerance.get(){RepeatTolerance::Relaxed=>"relaxed",RepeatTolerance::Standard=>"standard",RepeatTolerance::Strict=>"strict"} on:change=move |event|{repeat_tolerance.set(match event_target_value(&event).as_str(){"relaxed"=>RepeatTolerance::Relaxed,"strict"=>RepeatTolerance::Strict,_=>RepeatTolerance::Standard});save_repeat_tolerance();}><option value="relaxed">"Relaxed · no misses"</option><option value="standard">"Standard · Good or Perfect"</option><option value="strict">"Strict · Perfect only"</option></select><small class="help">"Extra hits and wrong drums always fail the current attempt. This setting does not change the timing windows."</small></label>
            </section>
            <section><h3>"Timing feedback"</h3><p class="help">{format!("Perfect hits are green (±{DEFAULT_PERFECT_MS:.0} ms by default), Good hits light green, Early hits orange and Late hits purple. Unplayed notes remain neutral. Matching closes outside ±{DEFAULT_MATCH_MS:.0} ms.")}</p><label>{move || format!("Perfect window · ±{:.0} ms",excellent_ms.get())}<input type="range" min="5" max="40" step="1" prop:value=move || excellent_ms.get() on:input=move |event|{let value=event_target_value(&event).parse::<f64>().unwrap_or(DEFAULT_PERFECT_MS).min(on_time_ms.get_untracked());excellent_ms.set(value);save_excellent();}/></label><label>{move || format!("Good window · ±{:.0} ms",on_time_ms.get())}<input type="range" min="20" max="60" step="1" prop:value=move || on_time_ms.get() on:input=move |event|{let value=event_target_value(&event).parse::<f64>().unwrap_or(DEFAULT_GOOD_MS);on_time_ms.set(value);if excellent_ms.get_untracked()>value{excellent_ms.set(value);}save_on_time();}/></label></section>
            <section><h3>"Local data"</h3><p class="help">{move || format!("{} completed performance(s) stored only in this browser.",history.get().len())}</p><div class="button-row"><button on:click=move |_|{let promise=export_history();spawn_local(async move{let _=JsFuture::from(promise).await;});}>"Export JSON"</button><button id="import-history" on:click=move |_|{
              history_import_status.set(None);
              let promise=import_history();
              spawn_local(async move{
                match JsFuture::from(promise).await{
                  Ok(value) if !value.is_null() && !value.is_undefined() => {
                    match serde_wasm_bindgen::from_value::<HistoryImportSummary>(value){
                      Ok(summary) => {
                        reload_history(history,incomplete_history,warm_up_history_ready).await;
                        history_import_status.set(Some(format!("Imported {} new and {} updated performance(s) from {} ({} unchanged).",summary.added,summary.updated,summary.file_name,summary.unchanged)));
                      }
                      Err(error) => history_import_status.set(Some(format!("History was imported, but the result could not be read: {error}"))),
                    }
                  }
                  Ok(_) => {}
                  Err(error) => history_import_status.set(Some(format!("History could not be imported: {}",js_error_message(&error)))),
                }
              });
            }>"Import JSON"</button><button class="danger" on:click=move |_|{pending_clear_history.set(true);}>"Clear history"</button></div>{move || history_import_status.get().map(|status| view!{<p class="help" role="status">{status}</p>})}<button class="wide-button" on:click=move |_|{pending_reset_settings.set(true);}>"Reset settings & mappings"</button></section>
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
                           let promise=clear_history();
                           spawn_local(async move{match JsFuture::from(promise).await{Ok(_)=>{history.set(vec![]);incomplete_history.set(0);practice_time_ms.set(Some(0.0));},Err(error)=>import_error.set(Some(format!("History could not be cleared: {error:?}")))}});
                         }>"Clear history"</button>
                       </div>
                     </section>
                   </div>
                 })}
                 {move || pending_reset_settings.get().then(|| view!{
                   <div class="delete-confirm-backdrop" on:click=move |_|{pending_reset_settings.set(false);}>
                     <section id="reset-settings-dialog" class="delete-confirm-dialog" role="alertdialog" aria-modal="true" aria-labelledby="reset-settings-title" aria-describedby="reset-settings-description" on:click=|event|event.stop_propagation()>
                       <span class="eyebrow">"RESET SETTINGS"</span>
                       <h2 id="reset-settings-title">"Reset settings & mappings?"</h2>
                       <p id="reset-settings-description">"Practice settings, mappings and local setup will be restored to defaults. Performance history, favourites and imported MIDI files are kept."</p>
                       <div class="delete-confirm-actions">
                         <button id="reset-settings-cancel" on:click=move |_|{pending_reset_settings.set(false);}>"Cancel"</button>
                         <button class="delete-confirm-danger" on:click=move |_|{
                           pending_reset_settings.set(false);
                           let promise=reset_local_setup();
                           app_mode.set(AppMode::Practice);
                           bpm.set(60.0);count_in.set(1);subdivision.set(1);timbre.set("woodblock".into());metronome.set(true);auto_show_statistics.set(true);click_volume.set(0.72);snare_volume.set(0.72);snare_muted.set(false);snare_reference_mode.set("hits".into());loops.set(1);repeat_bar_until_good.set(false);repeat_tolerance.set(RepeatTolerance::Standard);selected_bars.set(vec![]);latency_ms.set(0.0);on_time_ms.set(DEFAULT_GOOD_MS);excellent_ms.set(DEFAULT_PERFECT_MS);snare_note.set(38);snare_channel.set(10);midi_bindings.set(default_midi_bindings());midi_learn.set(None);selected_midi.set(None);midi_status.set("Not connected".into());adaptive_mode.set(false);adaptive_settings.set(AdaptiveSettings::default());PRECISION_RESET.with(|cell|{if let Some(tracker)=cell.borrow().as_ref(){tracker.borrow_mut().reset();}});precision_tolerance.set(DEFAULT_GOOD_MS);diagnosis_prompt.set(None);diagnosis_dismissed_key.set(None);if let Ok(mut policy)=diagnosis_policy_view.get_value().try_borrow_mut(){policy.enable();policy.reset();}diagnosis_state_view.get_value().borrow_mut().reset();trial_prompt.set(None);trial_precision_hold.set(None);trial_session_view.get_value().borrow_mut().take();selected_import.set(None);library_search.set(String::new());library_source.set("All".into());library_difficulty.set(None);library_type.set("All".into());library_technique.set("All".into());library_instruments.set("All".into());library_favourites_only.set(false);
                           spawn_local(async move{if let Err(error)=JsFuture::from(promise).await{settings_error.set(Some(format!("Local setup could not be reset: {}",error.as_string().unwrap_or_else(||format!("{error:?}")))));}});
                         }>"Reset"</button>
                       </div>
                     </section>
                   </div>
                 })}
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
              {if needs_name { view!{<label class="profile-name-field">"Name"<input id="profile-name-input" type="text" maxlength="40" prop:value=move || profile_name.get() on:input=move |event|profile_name.set(event_target_value(&event))/></label>}.into_any() } else { ().into_any() }}
              <div class="delete-confirm-actions">
                {delete_target.map(|profile| {
                  let delete_name=profile.name.clone();
                  view!{
                    <button type="button" class="profile-edit-delete" disabled=move || {profile_registry.get().profiles.len()<=1} title=move || {if profile_registry.get().profiles.len()>1{format!("Delete {delete_name}")}else{"The last player cannot be deleted.".to_string()}} on:click=move |_|{profile_error.set(None);profile_prompt.set(Some(ProfilePrompt::Delete(profile.clone())));}>"Delete"</button>
                  }
                })}
                <button on:click=move |_|{profile_prompt.set(None);}>"Cancel"</button>
                <button class=if danger{"delete-confirm-danger"}else{""} disabled=move || profile_busy.get() on:click=move |_|{
                  let prompt=prompt_for_confirm.clone();
                  let name=profile_name.get_untracked().trim().to_string();
                  if needs_name && name.is_empty() { profile_error.set(Some("Enter a player name.".into())); return; }
                  profile_busy.set(true);
                  let promise=match &prompt {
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
                }>{confirm}</button>
              </div>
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
        assert_eq!(metronome_indicator_groups(4, 1), vec![1, 1, 1, 1]);
        assert_eq!(metronome_indicator_groups(4, 2), vec![2, 2, 2, 2]);
        assert_eq!(metronome_indicator_groups(4, 4), vec![4, 4, 4, 4]);
    }

    #[test]
    fn groups_are_not_hard_coded_to_four_beats() {
        assert_eq!(metronome_indicator_groups(3, 2), vec![2, 2, 2]);
        assert_eq!(metronome_indicator_groups(6, 4), vec![4; 6]);
    }

    #[test]
    fn groups_clamp_degenerate_inputs() {
        assert_eq!(metronome_indicator_groups(0, 0), vec![1]);
        assert_eq!(metronome_indicator_groups(2, 0), vec![1, 1]);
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
    use crate::learning_paths::same_exercise;
    use rudiment_core::adaptive::AdaptiveController;
    use rudiment_core::learning::PrecisionAuthority;
    use rudiment_core::practice::loop_label;
    use rudiment_core::{Hand, PerformanceAward};

    fn adaptive_conditions(bpm: f64, metronome: MetronomeSupport) -> PracticeConditions {
        PracticeConditions::new(bpm, metronome, DEFAULT_GOOD_MS, 200.0)
    }

    #[test]
    fn adaptive_session_applies_learning_decision_at_attempt_boundary() {
        // The Adaptive toggle path uses the composable policy: each completed
        // attempt becomes an observation, and the returned decision changes at
        // most one difficulty dimension, eventually lowering tempo after
        // support has been tried.
        let expected = two_note_bar();
        let failed = score_session_with_tempo_map(
            &expected,
            &[],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        session.identify("exercise", "hash", 0);
        let start = session.start();
        assert_eq!(start.phase, AdaptivePhase::Assessment);
        assert_eq!(start.action, AdaptiveAction::Start);
        assert_eq!(
            session.learning.precision_authority(),
            PrecisionAuthority::PolicyOwned,
            "the adaptive session cuts precision over to the learning policy"
        );

        let mut bpm = 60.0;
        let mut metronome = MetronomeSupport::Off;
        let mut metronome_added = false;
        let mut tempo_reduced = false;
        for _ in 0..12 {
            let previous_bpm = bpm;
            let previous_metronome = metronome;
            let step = session.observe(
                &AdaptiveAttempt {
                    summary: failed.clone(),
                    performed_bars: vec![0],
                    current_bpm: bpm,
                },
                adaptive_conditions(bpm, metronome),
            );
            bpm = step.decision.bpm;
            if let MetronomeRequest::Set(support) = step.metronome {
                metronome = support;
            }
            let changed = [bpm != previous_bpm, metronome != previous_metronome]
                .into_iter()
                .filter(|changed| *changed)
                .count();
            assert!(
                changed <= 1,
                "a boundary changes at most one difficulty dimension, got {changed}"
            );
            metronome_added |= metronome != previous_metronome;
            tempo_reduced |= bpm < previous_bpm;
        }
        assert!(metronome_added, "sustained difficulty first adds support");
        assert!(
            tempo_reduced,
            "sustained difficulty eventually reduces tempo"
        );
    }

    #[test]
    fn adaptive_session_policy_owns_precision_and_holds_across_tempo_changes() {
        // Clean late hits are attributable timing evidence: after support has
        // been added, the policy may widen the practice-only tolerance. The
        // legacy tracker is not advanced at all.
        let expected = two_note_bar();
        let late = score_session_with_tempo_map(
            &expected,
            &[observed_at(80.0), observed_at(1_080.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let tracker = PrecisionTracker::new();
        let tracker_tolerance = tracker.tolerance_ms();
        let mut session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        session.identify("exercise", "hash", 0);
        session.start();
        assert_eq!(
            session.learning.precision_authority(),
            PrecisionAuthority::PolicyOwned
        );

        let mut metronome = MetronomeSupport::Off;
        let mut tolerance = tracker_tolerance;
        let mut precision_widened = false;
        for _ in 0..20 {
            let previous_tolerance = tolerance;
            let previous_bpm = 60.0;
            let step = session.observe(
                &AdaptiveAttempt {
                    summary: late.clone(),
                    performed_bars: vec![0],
                    current_bpm: previous_bpm,
                },
                PracticeConditions::new(60.0, metronome, previous_tolerance, 200.0),
            );
            if let MetronomeRequest::Set(support) = step.metronome {
                metronome = support;
            }
            tolerance = step.precision.tolerance_ms;
            if tolerance > previous_tolerance + f64::EPSILON {
                precision_widened = true;
                assert_eq!(
                    step.decision.bpm, previous_bpm,
                    "precision and tempo never change at the same boundary"
                );
            }
        }
        assert_eq!(metronome, MetronomeSupport::Click);
        assert!(precision_widened, "the policy adapts the tolerance");
        assert_eq!(
            tracker.tolerance_ms(),
            tracker_tolerance,
            "the demoted tracker never mutates the tolerance"
        );

        // A tempo-change boundary holds the tolerance even when the policy
        // asks for a change.
        let held = session.learning.apply_precision(
            &session.precision,
            PrecisionRequest::SetToleranceMs(20.0),
            tolerance,
            true,
            200.0,
            AttemptQuality::new(2, 2, true),
        );
        assert_eq!(held.tolerance_ms, tolerance);
        assert!(held.policy_request_ignored);
    }

    #[test]
    fn adaptive_session_preserves_noncontiguous_selection() {
        let expected = two_note_bar();
        let clean = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut session = AdaptiveSession::new(
            AdaptiveSettings::default(),
            60.0,
            vec![2, 0],
            4,
            vec![2, 0, 2, 0],
            4.0,
        );
        session.identify("exercise", "hash", 0);
        session.start();
        let step = session.observe(
            &AdaptiveAttempt {
                summary: clean,
                performed_bars: vec![0, 2],
                current_bpm: 60.0,
            },
            adaptive_conditions(60.0, MetronomeSupport::Off),
        );
        assert_eq!(
            step.decision.bars,
            vec![0, 2],
            "the active noncontiguous selection stays the practice scope"
        );
    }

    #[test]
    fn adaptive_session_count_in_preserves_entry_and_seamless_repeats() {
        let expected = two_note_bar();
        let empty = score_session_with_tempo_map(
            &expected,
            &[],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut session =
            AdaptiveSession::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 4.0);
        session.identify("exercise", "hash", 0);
        let start = session.start();
        assert_eq!(
            adaptive_count_in_bars(&start, AdaptivePhase::Inactive, 2),
            2,
            "the initial assessment counts in"
        );
        let mut bpm = 60.0;
        let mut metronome = MetronomeSupport::Off;
        let mut entered_bar_practice = None;
        for _ in 0..8 {
            let previous_phase = session.phase();
            let step = session.observe(
                &AdaptiveAttempt {
                    summary: empty.clone(),
                    performed_bars: vec![0],
                    current_bpm: bpm,
                },
                adaptive_conditions(bpm, metronome),
            );
            if let MetronomeRequest::Set(support) = step.metronome {
                metronome = support;
            }
            bpm = step.decision.bpm;
            if step.decision.phase == AdaptivePhase::BarPractice
                && previous_phase != AdaptivePhase::BarPractice
            {
                entered_bar_practice =
                    Some(adaptive_count_in_bars(&step.decision, previous_phase, 2));
            } else if step.decision.phase == AdaptivePhase::BarPractice
                && entered_bar_practice.is_some()
            {
                assert_eq!(
                    adaptive_count_in_bars(&step.decision, previous_phase, 2),
                    0,
                    "unchanged bar repeats continue seamlessly"
                );
                break;
            }
        }
        assert_eq!(
            entered_bar_practice,
            Some(2),
            "entering bar practice counts in once"
        );
    }

    #[test]
    fn adaptive_placeholder_is_replaced_when_the_decision_changes_support() {
        // A running seamless placeholder already is the decided attempt only
        // when every execution dimension matches: its bars, tempo, scope and
        // the metronome support it launched with.
        let unchanged = PlaceholderChanges::default();
        assert!(placeholder_matches_decision(
            0,
            false,
            unchanged,
            60.0,
            60.0,
            &[0],
            &[0]
        ));
        assert!(
            !placeholder_matches_decision(
                0,
                false,
                PlaceholderChanges {
                    metronome: true,
                    ..unchanged
                },
                60.0,
                60.0,
                &[0],
                &[0]
            ),
            "a metronome-only decision must relaunch so the learner hears the support change"
        );
        assert!(
            !placeholder_matches_decision(
                0,
                false,
                PlaceholderChanges {
                    precision: true,
                    ..unchanged
                },
                60.0,
                60.0,
                &[0],
                &[0]
            ),
            "a precision-only decision replaces the placeholder so feedback uses it"
        );
        assert!(
            !placeholder_matches_decision(0, false, unchanged, 54.0, 60.0, &[0], &[0]),
            "a tempo change replaces the placeholder"
        );
        assert!(
            !placeholder_matches_decision(0, false, unchanged, 60.0, 60.0, &[2], &[0]),
            "a scope change replaces the placeholder"
        );
        assert!(
            !placeholder_matches_decision(1, false, unchanged, 60.0, 60.0, &[0], &[0]),
            "a configured count-in replaces the placeholder"
        );
        assert!(
            !placeholder_matches_decision(0, true, unchanged, 60.0, 60.0, &[0], &[0]),
            "an assessment filler is never the decided attempt"
        );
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

    #[test]
    fn adaptive_attempts_count_in_on_full_sheets_and_tempo_changes() {
        // The configured count-in applies to every full-sheet assessment
        // attempt and to a tempo change decided during single-bar practice
        // (issue 194). Unchanged-tempo single-bar repetitions never count in.
        let expected = two_note_bar();
        let clean_attempt = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let empty_attempt = score_session_with_tempo_map(
            &expected,
            &[],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let attempt = |summary: &SessionSummary| AdaptiveAttempt {
            summary: summary.clone(),
            performed_bars: vec![0],
            current_bpm: 60.0,
        };

        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![2], 2.0);

        // The initial full-sheet attempt has a count-in.
        let previous = controller.phase();
        let decision = controller.start();
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.action, AdaptiveAction::Start);
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 2);
        // The half-bar option is a configured, non-off count-in (stored as 3)
        // and is carried through adaptive transitions unchanged.
        assert_eq!(adaptive_count_in_bars(&decision, previous, 3), 3);

        // A completely missed full-sheet attempt slows down and enters
        // single-bar practice: the tempo change and the remediation entry
        // share one count-in at the new tempo instead of two.
        let previous = controller.phase();
        let decision = controller.observe(&attempt(&empty_attempt));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.action, AdaptiveAction::ReduceTempo);
        assert_eq!(decision.bpm, 42.0);
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 2);

        // Failing the bar at an unchanged tempo repeats it without a count-in.
        let previous = controller.phase();
        let decision = controller.observe(&attempt(&empty_attempt));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 0);

        let previous = controller.phase();
        let decision = controller.observe(&attempt(&empty_attempt));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 0);

        // Three consecutive failures reduce the tempo during remediation: the
        // next remedial bar begins with a count-in at the new BPM.
        let previous = controller.phase();
        let decision = controller.observe(&attempt(&empty_attempt));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.action, AdaptiveAction::ReduceTempo);
        assert_eq!(decision.bpm, 37.0);
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 2);

        // Passing the bar returns to whole-piece consolidation with a count-in.
        let previous = controller.phase();
        let decision = controller.observe(&attempt(&clean_attempt));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 2);

        // A clean full-sheet pass raises the tempo; the next attempt at the
        // new BPM still has a count-in.
        let previous = controller.phase();
        let decision = controller.observe(&attempt(&clean_attempt));
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bpm, 47.0);
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 2);

        // Repeating the full sheet at the same tempo (100% with extra hits)
        // keeps the count-in.
        let extras_attempt = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(500.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let previous = controller.phase();
        let decision = controller.observe(&attempt(&extras_attempt));
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, controller.current_bpm());
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 2);

        // With the count-in turned off, no transition counts in, not even a
        // tempo change: the configured count-in bars remain authoritative.
        assert_eq!(adaptive_count_in_bars(&decision, previous, 0), 0);
    }

    #[test]
    fn adaptive_clamped_remediation_entry_still_counts_in() {
        // Issue 193: when a failed full-sheet assessment cannot reduce the
        // tempo because it already sits at the supported floor, the decision
        // reports a plain repeat in bar practice — yet entry into remediation
        // still needs the one count-in before the first remedial bar.
        // Subsequent unchanged-tempo remedial repeats stay continuous.
        let expected = two_note_bar();
        let empty_attempt = score_session_with_tempo_map(
            &expected,
            &[],
            30.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let attempt = |summary: &SessionSummary| AdaptiveAttempt {
            summary: summary.clone(),
            performed_bars: vec![0],
            current_bpm: 30.0,
        };

        // The exercise tempo equals the supported minimum, so the first
        // failed full-sheet attempt cannot reduce the tempo.
        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 30.0, vec![0], 1, vec![2], 2.0);
        let decision = controller.start();
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.bpm, 30.0);

        // The clamped entry into remediation reports `Repeat` at the
        // unchanged tempo but still counts in before the first remedial bar.
        let previous = controller.phase();
        let decision = controller.observe(&attempt(&empty_attempt));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 2);

        // Repeating the same remedial bar at the unchanged tempo continues
        // seamlessly without another count-in.
        let previous = controller.phase();
        let decision = controller.observe(&attempt(&empty_attempt));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(adaptive_count_in_bars(&decision, previous, 2), 0);

        // The captured phase is the discriminator: the very same repeat
        // decision counts in once when it follows a full-sheet attempt but
        // not when it follows another remedial bar. With the count-in turned
        // off, the configured bars remain authoritative and nothing counts in.
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Assessment, 2),
            2
        );
        assert_eq!(adaptive_count_in_bars(&decision, previous, 0), 0);
    }

    #[test]
    fn adaptive_bar_practice_reentry_counts_in_after_leaving() {
        // Issue 230: every genuine entry into bar practice — including the
        // unchanged-tempo floor switch from another full-piece phase after
        // the session already left bar practice — counts in once before the
        // first remedial bar, while unchanged repeats inside bar practice
        // never do. The configured count-in bars stay authoritative when the
        // count-in is turned off.
        let decision = AdaptiveDecision {
            phase: AdaptivePhase::BarPractice,
            action: AdaptiveAction::Repeat,
            bpm: 30.0,
            bars: vec![2],
            explanation: String::new(),
            attempt_accuracy: None,
            attempt_bpm: 30.0,
            improvement_points: None,
            baseline_accuracy: None,
        };
        // Genuine entries from each full-piece phase count in.
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Assessment, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Reassessment, 2),
            2
        );
        // A repeat inside bar practice continues seamlessly.
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::BarPractice, 2),
            0
        );
        // With the count-in turned off, nothing counts in.
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 0),
            0
        );
    }

    #[test]
    fn adaptive_single_bar_section_entry_counts_in() {
        // Entering a one-bar section from a full-sheet attempt is a scope
        // change (mapped to `AdvanceBar`), not a continuation of guided
        // practice: it must count in once before the first remedial bar. The
        // same action inside bar practice stays a seamless bar handoff.
        let decision = AdaptiveDecision {
            phase: AdaptivePhase::BarPractice,
            action: AdaptiveAction::AdvanceBar,
            bpm: 60.0,
            bars: vec![2],
            explanation: String::new(),
            attempt_accuracy: None,
            attempt_bpm: 60.0,
            improvement_points: None,
            baseline_accuracy: None,
        };
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Assessment, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::BarPractice, 2),
            0
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Assessment, 0),
            0
        );
    }

    /// The entry announcement names the upcoming remedial bars in the
    /// displayed 1-based numbering and carries the policy's reason text, not
    /// an internal phase name.
    #[test]
    fn adaptive_bar_practice_entry_announces_displayed_bars_and_reason() {
        let reason = "Difficult attempts: reducing tempo to 72 BPM after exhausting support and precision options.";
        let status = AdaptiveStatus {
            phase: AdaptivePhase::BarPractice,
            bpm: 72.0,
            bars: vec![2],
            explanation: reason.into(),
            attempt_accuracy: Some(65.0),
            attempt_bpm: 80.0,
            improvement_points: Some(4.0),
            baseline_accuracy: None,
        };
        let splash = AdaptiveSplash::bar_practice_entry(&status);
        assert_eq!(splash.heading, format!("Focused bars \u{2014} {reason}"));
        assert_eq!(
            splash.detail,
            "bar 3 \u{00b7} 65% accuracy at 80 BPM (+4 pp)"
        );

        // Several remedial bars read as a displayed 1-based span.
        let status = AdaptiveStatus {
            bars: vec![2, 3, 4],
            ..status
        };
        let splash = AdaptiveSplash::bar_practice_entry(&status);
        assert!(splash.detail.starts_with("bars 3\u{2013}5 \u{00b7} "));

        // Noncontiguous and unsorted selections stay complete and ordered.
        let status = AdaptiveStatus {
            bars: vec![3, 0, 2],
            ..status
        };
        let splash = AdaptiveSplash::bar_practice_entry(&status);
        assert!(splash.detail.starts_with("bars 1, 3\u{2013}4 \u{00b7} "));

        // The ordinary transition announcement uses the same reason text.
        assert_eq!(
            AdaptiveSplash::from_status(&status).heading,
            status.reason()
        );
    }

    /// The transition announcement reports the policy reason, the completed
    /// whole-selection attempt's accuracy at the previous tempo plus the
    /// comparable improvement, and keeps guided bar attempts on their
    /// factual detail so unlike scopes never compare.
    #[test]
    fn adaptive_splash_reports_reason_accuracy_and_improvement() {
        let reason = "Difficult attempts: reducing tempo to 72 BPM after exhausting support and precision options.";
        let status = AdaptiveStatus {
            phase: AdaptivePhase::BarPractice,
            bpm: 72.0,
            bars: vec![0],
            explanation: reason.into(),
            attempt_accuracy: Some(65.0),
            attempt_bpm: 80.0,
            improvement_points: Some(4.0),
            baseline_accuracy: None,
        };
        let splash = AdaptiveSplash::from_status(&status);
        assert_eq!(splash.heading, format!("Focused bars \u{2014} {reason}"));
        assert_eq!(splash.detail, "65% accuracy at 80 BPM (+4 pp)");

        // A guided bar attempt has no comparable full-piece accuracy: the
        // announcement keeps no unrelated detail.
        let status = AdaptiveStatus {
            attempt_accuracy: None,
            attempt_bpm: 72.0,
            improvement_points: None,
            explanation: "Practice conditions changed at this boundary.".into(),
            ..status
        };
        let splash = AdaptiveSplash::from_status(&status);
        assert_eq!(
            splash.heading,
            "Focused bars \u{2014} Practice conditions changed at this boundary. \u{00b7} 72 BPM"
        );
        assert_eq!(splash.detail, "");

        // Fractional tempos keep their decimal when the reason has no tempo.
        let status = AdaptiveStatus {
            bpm: 77.5,
            ..status
        };
        assert_eq!(
            AdaptiveSplash::from_status(&status).heading,
            "Focused bars \u{2014} Practice conditions changed at this boundary. \u{00b7} 77.5 BPM"
        );
    }

    /// Every constructible explanation code has a deterministic preview
    /// produced by the real policy, with a non-empty reason that never names
    /// an internal phase, and the preview names stay unique.
    #[test]
    fn coach_preview_covers_every_explanation_code() {
        let mut names = HashSet::new();
        for code in ExplanationCode::ALL {
            assert!(
                names.insert(code.as_str()),
                "duplicate code name for {code:?}"
            );
            let status = coach_preview_status(*code)
                .unwrap_or_else(|| panic!("no preview decision for {code:?}"));
            assert_eq!(
                coach_preview_decision(*code).map(|decision| decision.explanation.code),
                Some(*code),
                "preview decision drifted for {code:?}"
            );
            let reason = status.reason();
            assert!(!reason.is_empty(), "empty reason for {code:?}");
            for name in [
                "Inactive",
                "Assessment",
                "Bar practice",
                "Consolidation",
                "Acceleration",
                "Deceleration",
                "Reassessment",
                "Progress check",
            ] {
                assert!(
                    !reason.contains(name),
                    "phase name {name:?} leaked into {reason:?}"
                );
            }
        }
        assert_eq!(names.len(), ExplanationCode::ALL.len());
    }

    /// Coach announcements carry the policy reason and never an internal
    /// phase name, for every phase.
    #[test]
    fn coach_announcements_never_use_phase_names() {
        let phases = [
            AdaptivePhase::Inactive,
            AdaptivePhase::Assessment,
            AdaptivePhase::BarPractice,
            AdaptivePhase::Consolidation,
            AdaptivePhase::Acceleration,
            AdaptivePhase::Deceleration,
            AdaptivePhase::Reassessment,
            AdaptivePhase::Diagnostic,
        ];
        for phase in phases {
            let status = AdaptiveStatus {
                phase,
                bpm: 90.0,
                bars: vec![0],
                explanation: "The policy's own reason.".into(),
                attempt_accuracy: None,
                attempt_bpm: 90.0,
                improvement_points: None,
                baseline_accuracy: None,
            };
            let text = format!(
                "{} {} {}",
                status.reason(),
                AdaptiveSplash::from_status(&status).heading,
                AdaptiveSplash::bar_practice_entry(&status).heading
            );
            for name in [
                "Inactive",
                "Assessment",
                "Bar practice",
                "Consolidation",
                "Acceleration",
                "Deceleration",
                "Reassessment",
                "Progress check",
            ] {
                assert!(
                    !text.contains(name),
                    "phase name {name:?} leaked into {text:?}"
                );
            }
        }
    }

    /// Issue 241: the diagnostic transition announces the progress check at
    /// the original target tempo during the configured count-in, and the
    /// status line keeps the phase available throughout.
    #[test]
    fn adaptive_diagnostic_transition_announces_the_progress_check() {
        let status = AdaptiveStatus {
            phase: AdaptivePhase::Diagnostic,
            bpm: 100.0,
            bars: vec![0, 1, 2, 3],
            explanation: "Let's check your progress at the target tempo: 100 BPM.".into(),
            attempt_accuracy: Some(99.0),
            attempt_bpm: 70.0,
            improvement_points: None,
            baseline_accuracy: None,
        };
        let splash = AdaptiveSplash::diagnostic_entry(&status);
        assert_eq!(
            splash.heading,
            "Let's check your progress at the target tempo: 100 BPM."
        );
        assert_eq!(
            splash.detail,
            "Target tempo check \u{00b7} 100 BPM \u{00b7} 99% accuracy at 70 BPM"
        );
        // The plain transition announcement uses the same reason text.
        assert_eq!(
            AdaptiveSplash::from_status(&status).heading,
            status.reason()
        );
    }

    /// Issue 241: the diagnostic result announcement shows the original
    /// BPM, the baseline and latest comparable accuracies and the signed
    /// percentage-point change — accurately, without claiming improvement
    /// for an equal or worse result.
    #[test]
    fn adaptive_diagnostic_comparison_reports_both_scores_and_signed_change() {
        let status = AdaptiveStatus {
            phase: AdaptivePhase::Diagnostic,
            bpm: 70.0,
            bars: vec![0, 1, 2, 3],
            explanation: "30% at 100 BPM against a 12% baseline — resuming training at 70 BPM."
                .into(),
            attempt_accuracy: Some(30.0),
            attempt_bpm: 100.0,
            improvement_points: Some(18.0),
            baseline_accuracy: Some(12.0),
        };
        assert_eq!(
            AdaptiveSplash::from_status(&status).heading,
            "30% at 100 BPM against a 12% baseline \u{2014} resuming training at 70 BPM."
        );
        assert_eq!(
            AdaptiveSplash::from_status(&status).detail,
            "Baseline 12% \u{2192} 30% at 100 BPM (+18 pp)"
        );
        // An unchanged result states no change instead of claiming progress.
        let status = AdaptiveStatus {
            attempt_accuracy: Some(12.0),
            improvement_points: None,
            explanation: "12% at 100 BPM against a 12% baseline — resuming training at 70 BPM."
                .into(),
            ..status
        };
        assert_eq!(
            AdaptiveSplash::from_status(&status).detail,
            "Baseline 12% \u{2192} 12% at 100 BPM"
        );
        // A worse result keeps the factual negative change.
        let status = AdaptiveStatus {
            attempt_accuracy: Some(10.0),
            improvement_points: Some(-2.0),
            explanation: "10% at 100 BPM against a 12% baseline — resuming training at 70 BPM."
                .into(),
            ..status
        };
        assert_eq!(
            AdaptiveSplash::from_status(&status).detail,
            "Baseline 12% \u{2192} 10% at 100 BPM (-2 pp)"
        );
    }

    /// Issue 241: the diagnostic attempt is a full-sheet attempt and always
    /// begins with the configured count-in at the original tempo; the
    /// configured count-in bars remain authoritative when turned off.
    #[test]
    fn adaptive_diagnostic_attempt_counts_in_at_the_original_tempo() {
        let decision = AdaptiveDecision {
            phase: AdaptivePhase::Diagnostic,
            action: AdaptiveAction::BeginDiagnostic,
            bpm: 100.0,
            bars: vec![0, 1, 2, 3],
            explanation: "Let's check your progress at the target tempo: 100 BPM.".into(),
            attempt_accuracy: Some(99.0),
            attempt_bpm: 70.0,
            improvement_points: None,
            baseline_accuracy: None,
        };
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 2),
            2
        );
        assert_eq!(
            adaptive_count_in_bars(&decision, AdaptivePhase::Consolidation, 0),
            0
        );
        // The diagnostic result resumes consolidation at the earned tempo
        // with its own count-in.
        let resumed = AdaptiveDecision {
            phase: AdaptivePhase::Consolidation,
            action: AdaptiveAction::BeginConsolidation,
            bpm: 70.0,
            ..decision
        };
        assert_eq!(
            adaptive_count_in_bars(&resumed, AdaptivePhase::Diagnostic, 2),
            2
        );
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

    /// Issue 380: the compact stored record keeps every history view's values
    /// while dropping the per-hit detail that dominated its size. The numbers
    /// are measured from serialisation (the same encoding IndexedDB writes),
    /// not estimated from field counts.
    #[test]
    fn compact_history_record_materially_shrinks_size_and_preserves_views() {
        let base = session_record("size", "size-hash", SCORING_VERSION, 92.5);
        let mut full = base.clone();
        let template = full.summary.results.clone();
        full.summary.results = (0..200)
            .map(|index| {
                let mut result = template[index % template.len()].clone();
                result.expected_id = Some(format!("note-{index}"));
                result.expected_beat = Some(index as f64 / 2.0);
                result.expected_timestamp_ms = Some(index as f64 * 500.0);
                result.observed_ms = Some(1_000.0 + index as f64 * 10.0);
                result.actual_timestamp_ms = Some(1_010.0 + index as f64 * 10.0);
                result.error_ms = Some(index as f64 % 7.0 - 3.0);
                result.midi_note = Some(38);
                result
            })
            .collect();
        full.observed = (0..200)
            .map(|index| ObservedHit {
                timestamp_ms: 1_000.0 + index as f64 * 10.0,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                source: InputSource::Midi,
                raw_note: Some(38),
                raw_channel: Some(9),
            })
            .collect();
        full.aggregates = None;

        let full_bytes = serde_json::to_vec(&full).unwrap().len();
        let aggregates = SessionAggregates::from_summary(&full.summary);
        let stored = SessionRecord {
            observed: vec![],
            summary: SessionSummary {
                results: vec![],
                ..full.summary.clone()
            },
            aggregates: Some(aggregates),
            ..full.clone()
        };
        let stored_bytes = serde_json::to_vec(&stored).unwrap().len();
        println!(
            "issue 380: full record {full_bytes} B, stored record {stored_bytes} B, 1,000 stored sessions {} B",
            stored_bytes * 1_000
        );
        assert!(
            stored_bytes * 4 < full_bytes,
            "stored record {stored_bytes} B should be far below {full_bytes} B"
        );

        // Every history view reads these; they must be identical to the live
        // record that still carries its detail.
        assert_eq!(stored.timing_counts(), timing_hit_counts(&full.summary));
        assert_eq!(stored.stars(), performance_rating(&full.summary).stars);
        assert_eq!(stored.mastery(), is_white_mastery(&full.summary));

        // A legacy record loaded from IndexedDB keeps the same view values
        // while its inline detail is dropped from memory only.
        let loaded = full.clone().into_compact();
        assert!(loaded.observed.is_empty());
        assert!(loaded.summary.results.is_empty());
        assert_eq!(loaded.timing_counts(), timing_hit_counts(&full.summary));
        assert_eq!(loaded.stars(), performance_rating(&full.summary).stars);
        assert_eq!(loaded.mastery(), is_white_mastery(&full.summary));

        // Startup materialises only compact records: 1,000 stored sessions.
        let thousand = stored_bytes * 1_000;
        assert!(
            thousand < 4 * 1024 * 1024,
            "1,000 compact sessions are {thousand} B, expected under 4 MiB"
        );
        assert!(
            full_bytes * 1_000 > thousand * 8,
            "splitting should reduce a thousand-session load by at least 8x"
        );
    }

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

    #[test]
    fn live_feedback_reports_only_physical_hits_and_never_synthesises_misses() {
        let expected = two_note_bar();
        let feedback = live_feedback(&expected, &[0.0]);
        assert_eq!(feedback.len(), 1);
        assert_eq!(feedback[0].expected_id.as_deref(), Some("bar-note-1"));
        assert_eq!(feedback[0].judgement, Judgement::Perfect);
        assert!(
            feedback
                .iter()
                .all(|hit| hit.judgement != Judgement::Missed)
        );
    }

    #[test]
    fn repeated_bar_feedback_stays_on_the_selected_staff() {
        let expected = vec![ExpectedHit {
            id: "bar-eight-loop2".into(),
            beat: 32.0,
            ..two_note_bar()[0].clone()
        }];
        let mut matched = HashSet::new();
        let mut exercise = paradiddle();
        for bar in 4..8 {
            let mut extra = exercise.hits[0].clone();
            extra.id = format!("p-{bar}-0");
            extra.beat = bar as f64 * 4.0;
            extra.notation_beat = extra.beat;
            exercise.hits.push(extra);
        }
        let sequence = BarSequence::new(&exercise, &[7]);
        assert_eq!(sequence.origin(), 28.0);
        let result = live_judgement_for_hit(
            &expected,
            &mut matched,
            &observed_at(8_000.0),
            &LiveTimingContext {
                session_start_ms: 0.0,
                bpm: 240.0,
                tempo_map: &[],
                sequence: &sequence,
                latency_ms: 0.0,
                config: ScoringConfig::default(),
            },
        );
        assert_eq!(result.expected_beat, Some(28.0));
        assert_eq!(result.actual_beat, Some(28.0));
    }

    #[test]
    fn repeat_tolerance_changes_acceptance_without_changing_classification() {
        let expected = two_note_bar();
        let early = live_feedback(&expected, &[0.0, 1_061.0]);
        assert_eq!(early[1].judgement, Judgement::Late);
        assert!(bar_attempt_is_good(2, 2, &early, RepeatTolerance::Relaxed));
        assert!(!bar_attempt_is_good(
            2,
            2,
            &early,
            RepeatTolerance::Standard
        ));
        let good = live_feedback(&expected, &[0.0, 1_025.0]);
        assert!(bar_attempt_is_good(2, 2, &good, RepeatTolerance::Standard));
        assert!(!bar_attempt_is_good(2, 2, &good, RepeatTolerance::Strict));
    }

    #[test]
    fn selected_bars_keep_score_order_and_contiguous_scoring_time() {
        let mut exercise = paradiddle();
        let mut fifth = exercise.hits[0].clone();
        fifth.id = "fifth-bar".into();
        fifth.beat = 16.0;
        fifth.notation_beat = 16.0;
        exercise.hits.push(fifth);
        let sequence = BarSequence::new(&exercise, &[4, 1, 2]);
        assert_eq!(sequence.bars(), &[1, 2, 4]);
        assert_eq!(sequence.origin(), 4.0);
        for (timeline, score) in [
            (4.0, 4.0),
            (8.0, 8.0),
            (12.0, 16.0),
            (16.0, 4.0),
            (20.0, 8.0),
            (24.0, 16.0),
        ] {
            assert_eq!(sequence.display_beat(timeline), score);
        }
        let hits = expanded_sequence_hits(&exercise, &sequence, 2);
        assert!(hits.iter().all(|hit| (4.0..28.0).contains(&hit.beat)));
        assert_eq!(
            hits.iter().map(|hit| &hit.id).collect::<HashSet<_>>().len(),
            hits.len()
        );
        assert!(
            hits.iter()
                .any(|hit| hit.id == "fifth-bar-loop1" && hit.beat == 12.0)
        );
        assert!(
            hits.iter()
                .any(|hit| hit.id == "fifth-bar-loop2" && hit.beat == 24.0)
        );
        let observed = hits
            .iter()
            .map(|hit| observed_at(1_000.0 + hit.beat * 250.0))
            .collect::<Vec<_>>();
        let summary = score_session_with_tempo_map(
            &hits,
            &observed,
            240.0,
            1_000.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert_eq!(summary.matched, hits.len());
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(BarSequence::new(&exercise, &[]).bars(), &[0, 1, 2, 3, 4]);
    }

    #[test]
    fn presentation_uses_scoring_bar_membership_for_early_grace_notes() {
        let mut exercise = paradiddle();
        let mut grace = exercise.hits[0].clone();
        grace.id = "early-grace".into();
        grace.beat = 7.99;
        grace.notation_beat = 8.0;
        grace.grace = true;
        exercise.hits.push(grace);
        let source = presentation_exercise(&exercise);
        let presented = source
            .hits
            .iter()
            .find(|item| item.hit.id == "early-grace")
            .unwrap();
        assert_eq!(presented.source_bar, 2);
        assert_eq!(presented.hit.beat, 7.99);
        let serialized = serde_json::to_value(&source).unwrap();
        let serialized_grace = serialized["hits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == "early-grace")
            .unwrap();
        assert_eq!(serialized_grace["source_bar"], 2);
        assert_eq!(serialized_grace["beat"], 7.99);
        let sequence = BarSequence::new(&exercise, &[2]);
        let expanded = expanded_sequence_hits(&exercise, &sequence, 1);
        assert!(
            expanded
                .iter()
                .any(|hit| hit.id == "early-grace-loop1" && hit.beat == 7.99)
        );
    }

    #[test]
    fn loop_label_follows_the_bar_indicator_current_total_convention() {
        assert_eq!(loop_label(0, 1), "1/1 LOOPS");
        assert_eq!(loop_label(0, 4), "1/4 LOOPS");
        assert_eq!(loop_label(1, 4), "2/4 LOOPS");
        assert_eq!(loop_label(3, 4), "4/4 LOOPS");
        assert_eq!(loop_label(0, 0), "1/∞ LOOPS");
        assert_eq!(loop_label(2, 0), "3/∞ LOOPS");
    }

    #[test]
    fn notes_immediately_after_a_loop_boundary_keep_distinct_ids_and_match() {
        let exercise = paradiddle();
        let sequence = BarSequence::new(&exercise, &[]);
        let hits = expanded_sequence_hits(&exercise, &sequence, 2);
        let boundary = hits
            .iter()
            .filter(|hit| (hit.beat - 16.0).abs() < 0.001 || (hit.beat - 16.5).abs() < 0.001)
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(
            boundary
                .iter()
                .map(|hit| hit.id.as_str())
                .collect::<Vec<_>>(),
            vec!["p-0-0-loop2", "p-0-1-loop2"]
        );
        let observed = boundary
            .iter()
            .map(|hit| observed_at(hit.beat * 1_000.0))
            .collect::<Vec<_>>();
        let summary = score_session_with_tempo_map(
            &boundary,
            &observed,
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert_eq!(summary.matched, 2);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
    }

    #[test]
    fn selected_bar_jumps_preserve_source_tempos_and_grace_offsets() {
        let mut exercise = paradiddle();
        let mut principal = exercise.hits[0].clone();
        principal.id = "principal".into();
        principal.beat = 16.0;
        principal.notation_beat = 16.0;
        let mut grace = principal.clone();
        grace.id = "grace".into();
        grace.beat = 15.875;
        grace.grace = true;
        exercise.hits.extend([grace, principal]);
        exercise.tempo_map = [(0.0, 60.0), (4.0, 120.0), (8.0, 90.0), (16.0, 180.0)]
            .into_iter()
            .map(|(beat, bpm)| TempoChange {
                tick: (beat * exercise.ticks_per_beat as f64) as u64,
                beat,
                bpm,
            })
            .collect();
        let sequence = BarSequence::new(&exercise, &[1, 2, 4]);
        let tempo = expanded_sequence_tempo_map(&exercise, &sequence, 2);
        assert_eq!(
            tempo
                .iter()
                .map(|change| (change.beat, change.bpm))
                .collect::<Vec<_>>(),
            vec![
                (4.0, 120.0),
                (8.0, 90.0),
                (12.0, 180.0),
                (16.0, 120.0),
                (20.0, 90.0),
                (24.0, 180.0)
            ]
        );
        let hits = expanded_sequence_hits(&exercise, &sequence, 2);
        assert!(
            hits.iter()
                .any(|hit| hit.id == "grace-loop1" && hit.beat == 11.875)
        );
        assert!(
            hits.iter()
                .any(|hit| hit.id == "principal-loop1" && hit.beat == 12.0)
        );
        assert!(
            hits.iter()
                .any(|hit| hit.id == "grace-loop2" && hit.beat == 23.875)
        );
    }

    #[test]
    fn legacy_bar_ranges_migrate_to_individual_selections() {
        let exercise = paradiddle();
        assert_eq!(legacy_selected_bars(&exercise, 1, 2), vec![1, 2]);
        assert_eq!(
            legacy_selected_bars(&exercise, 1, usize::MAX),
            vec![1, 2, 3]
        );
        assert!(legacy_selected_bars(&exercise, 0, usize::MAX).is_empty());
    }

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

    /// A scored record that is never a white mastery performance (issue 279
    /// keeps the gold/mastery distinction independent of the star count): one
    /// expected note lands outside the good window, so the run is judged
    /// early/late instead of clean.
    fn gold_record(id: &str, hash: &str, score: f64) -> SessionRecord {
        let mut record = session_record(id, hash, SCORING_VERSION, score);
        let mut summary = score_session_with_tempo_map(
            &two_note_bar(),
            &[observed_at(0.0), observed_at(1_061.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        summary.score = Some(score);
        record.summary = summary;
        assert!(!is_white_mastery(&record.summary));
        record
    }

    #[test]
    fn best_achievement_keeps_the_historical_star_peak_over_weaker_attempts() {
        // Issue 279: a three-star history followed by a weaker two-star
        // session keeps three best-achievement stars while the personal-best
        // score stays the earlier, higher result.
        let peak = gold_record("peak", "same-file", 96.0);
        let weaker = gold_record("weaker", "same-file", 80.0);
        let best = best_achievement(&weaker, &[peak.clone(), weaker.clone()]);
        assert_eq!(best.stars, 3);
        assert!(!best.mastery);
        assert_eq!(best.score, Some(96.0));
        // The session's own result is untouched by the best selection.
        assert_eq!(performance_rating(&weaker.summary).stars, 2);
        assert_eq!(weaker.summary.score, Some(80.0));
    }

    #[test]
    fn best_achievement_tracks_a_new_eligible_personal_best() {
        let earlier = gold_record("earlier", "same-file", 80.0);
        let stronger = gold_record("stronger", "same-file", 96.0);
        let best = best_achievement(&stronger, &[earlier.clone(), stronger.clone()]);
        assert_eq!(best.stars, 3);
        assert_eq!(best.score, Some(96.0));
        // A better score that stays at the same star level still updates.
        let improved = gold_record("improved", "same-file", 98.0);
        let best = best_achievement(&improved, &[stronger.clone(), improved.clone()]);
        assert_eq!(best.score, Some(98.0));
        assert_eq!(best.stars, 3);
    }

    #[test]
    fn best_achievement_without_history_shows_the_unearned_state() {
        let current = gold_record("current", "same-file", 80.0);
        let best = best_achievement(&current, &[]);
        assert_eq!(
            best,
            BestAchievement {
                stars: 0,
                mastery: false,
                score: None,
            }
        );
        // A single weak session earns exactly what it scored — no fabricated
        // stars — and the just-completed attempt counts without a reload.
        let best = best_achievement(&current, std::slice::from_ref(&current));
        assert_eq!(best.stars, 2);
        assert_eq!(best.score, Some(80.0));
    }

    #[test]
    fn best_achievement_is_isolated_per_exercise_and_ineligible_modes() {
        let peak = gold_record("peak", "same-file", 96.0);
        // Another exercise never leaks into this one, and the legacy
        // paradiddle hash alias keeps counting as the canonical identity.
        let other = gold_record("other", "other-file", 96.0);
        let alias = gold_record("alias", LEGACY_PARADIDDLE_HASH, 97.0);
        let current = gold_record("current", CANONICAL_PARADIDDLE_HASH, 70.0);
        let best = best_achievement(&current, &[peak, other, alias, current.clone()]);
        assert_eq!(best.stars, 3);
        assert_eq!(best.score, Some(97.0));
        // Stale scoring versions and unscored sessions earn no persistent
        // stars, exactly like the authoritative pathway selector.
        let stale = session_record("stale", "same-file", "v2", 99.0);
        let unscored = {
            let mut record = gold_record("unscored", "same-file", 96.0);
            record.summary.score = None;
            record
        };
        let weak = gold_record("weak", "same-file", 80.0);
        let best = best_achievement(&weak, &[stale, unscored, weak.clone()]);
        assert_eq!(best.stars, 2);
        assert_eq!(best.score, Some(80.0));
    }

    #[test]
    fn best_achievement_preserves_the_white_mastery_distinction() {
        // A white mastery session followed by weaker attempts keeps the
        // mastery display; a clean mastery at the best star level shows
        // white stars even when another session matched the level in gold.
        let mastery = session_record("mastery", "same-file", SCORING_VERSION, 100.0);
        assert!(is_white_mastery(&mastery.summary));
        let weaker = gold_record("weaker", "same-file", 80.0);
        let best = best_achievement(&weaker, &[mastery.clone(), weaker.clone()]);
        assert_eq!(best.stars, 3);
        assert!(best.mastery);
        let gold_peak = gold_record("peak", "same-file", 96.0);
        let best = best_achievement(
            &weaker,
            &[gold_peak.clone(), mastery.clone(), weaker.clone()],
        );
        assert!(best.mastery);
        // Gold-only peaks never masquerade as mastery.
        let best = best_achievement(&weaker, &[gold_peak, weaker.clone()]);
        assert!(!best.mastery);
    }

    #[test]
    fn best_achievement_and_high_score_compare_at_the_same_tempo() {
        // Saved runs at another tempo are still retained in history, but they
        // are not comparable achievements for this result view.
        let mut current = gold_record("current", "same-file", 80.0);
        current.bpm = 120.0;
        let mut faster = gold_record("faster", "same-file", 99.0);
        faster.bpm = 60.0;
        let mut lower_same_tempo = gold_record("lower-same-tempo", "same-file", 70.0);
        lower_same_tempo.bpm = 120.0;
        let mut higher_same_tempo = gold_record("higher-same-tempo", "same-file", 90.0);
        higher_same_tempo.bpm = 120.0;
        let best = best_achievement(
            &current,
            &[
                faster.clone(),
                higher_same_tempo.clone(),
                lower_same_tempo.clone(),
                current.clone(),
            ],
        );
        assert_eq!(best.score, Some(90.0));
        // A faster-tempo 99 never suppresses this tempo's high score...
        assert!(is_new_high_score(
            &current,
            &[faster, lower_same_tempo, current.clone()]
        ));
        // ...while a higher same-tempo result does.
        assert!(!is_new_high_score(
            &current,
            &[higher_same_tempo, current.clone()]
        ));
    }

    #[test]
    fn timing_diagnostics_label_signed_error_and_consistency() {
        let mut summary = session_record("timing", "same-file", SCORING_VERSION, 80.0).summary;
        summary.signed_mean_error_ms = Some(-12.4);
        summary.timing_consistency_ms = Some(8.2);
        let diagnostic = timing_diagnostic(&summary).expect("matched timing exists");
        assert_eq!(diagnostic.average_label(), "12 ms early on average");
        assert_eq!(
            diagnostic.consistency_label().as_deref(),
            Some("±8 ms spread")
        );

        summary.signed_mean_error_ms = Some(4.6);
        assert_eq!(
            timing_diagnostic(&summary).unwrap().average_label(),
            "5 ms late on average"
        );

        summary.signed_mean_error_ms = Some(0.2);
        assert_eq!(
            timing_diagnostic(&summary).unwrap().average_label(),
            "on time on average"
        );

        summary.signed_mean_error_ms = Some(3.0);
        summary.timing_consistency_ms = None;
        let diagnostic = timing_diagnostic(&summary).unwrap();
        assert_eq!(diagnostic.average_label(), "3 ms late on average");
        assert_eq!(diagnostic.consistency_label(), None);

        summary.signed_mean_error_ms = None;
        assert_eq!(timing_diagnostic(&summary), None);
    }

    #[test]
    fn older_history_without_consistency_still_compares_and_labels() {
        // `timing_consistency_ms` was added after the original saved schema:
        // older records deserialize with `None` and must keep counting toward
        // best achievement without inventing a consistency measurement.
        let current = gold_record("current", "same-file", 80.0);
        let legacy = gold_record("legacy", "same-file", 96.0);
        let mut value = serde_json::to_value(&legacy).unwrap();
        value["summary"]
            .as_object_mut()
            .unwrap()
            .remove("timing_consistency_ms");
        let restored: SessionRecord = serde_json::from_value(value).unwrap();
        assert_eq!(restored.summary.timing_consistency_ms, None);
        let diagnostic = timing_diagnostic(&restored.summary).expect("signed error is present");
        assert_eq!(diagnostic.consistency_label(), None);
        let best = best_achievement(&current, &[restored, current.clone()]);
        assert_eq!(best.score, Some(96.0));
        assert_eq!(best.stars, 3);
    }

    #[test]
    fn white_mastery_requires_a_clean_perfect_or_good_run() {
        let expected = two_note_bar();
        let clean = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_025.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert!(is_white_mastery(&clean));

        let early = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_061.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert!(!is_white_mastery(&early));

        let extra = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0), observed_at(1_500.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        assert!(!is_white_mastery(&extra));
    }

    #[test]
    fn progress_includes_all_prior_scores_for_the_same_exercise() {
        let mut history = (0..12)
            .map(|index| {
                let mut session = session_record(
                    &format!("session-{index:02}"),
                    "same-file",
                    SCORING_VERSION,
                    index as f64,
                );
                session.ended_at = format!("2026-11-11T18:{index:02}:00Z");
                session
            })
            .collect::<Vec<_>>();
        let current = history.last().unwrap().clone();
        let mut other_tempo = session_record("other-tempo", "same-file", SCORING_VERSION, 99.0);
        other_tempo.bpm = 120.0;
        other_tempo.ended_at = "2026-11-11T18:05:30Z".into();
        history.push(other_tempo);
        let progress = progress_sessions(&current, &history);
        assert_eq!(progress.len(), 13);
        assert_eq!(progress[6], ("other-tempo".into(), 99.0));
        assert_eq!(progress.last().unwrap().0, current.id);

        let lone = session_record("lone", "new-file", SCORING_VERSION, 78.0);
        assert_eq!(progress_sessions(&lone, &[]), vec![("lone".into(), 78.0)]);
        assert_eq!(progress_chart_points(&[78.0]).len(), 1);
        assert_eq!(progress_chart_points(&[60.0, 80.0]).len(), 2);

        // The warm-up is transient for ordinary history: its chart never
        // consumes exercise sessions, even though it has its own separate
        // persisted history below.
        let warm_up = session_record("warm-up-run", "warm-up-file", SCORING_VERSION, 64.0);
        assert_eq!(
            progress_entries(&warm_up, &history),
            progress_sessions(&warm_up, &history)
        );
        let mut unscored = warm_up;
        unscored.summary.score = None;
        assert_eq!(progress_entries(&unscored, &[]), vec![]);
        assert_eq!(
            progress_sessions(&history[2], &history)
                .iter()
                .map(|(_, score)| *score)
                .collect::<Vec<_>>(),
            vec![0.0, 1.0, 2.0]
        );
        let mut unrelated = session_record("unrelated", "different-file", SCORING_VERSION, 100.0);
        unrelated.exercise_title = current.exercise_title.clone();
        assert!(!same_exercise(&current, &unrelated));
        let mut legacy = current.clone();
        legacy.exercise_hash.clear();
        assert!(same_exercise(&current, &legacy));
    }

    fn warm_up_record(
        id: &str,
        ended_at: &str,
        score: f64,
        bpm: f64,
        exercise_ids: &[&str],
    ) -> WarmUpSessionRecord {
        WarmUpSessionRecord {
            id: id.into(),
            ended_at: ended_at.into(),
            score,
            bpm,
            difficulty: "Beginner".into(),
            exercise_ids: exercise_ids.iter().map(|id| (*id).into()).collect(),
        }
    }

    #[test]
    fn warm_up_history_charts_completed_sessions_and_only_compares_like_for_like() {
        let first = warm_up_record("warm-up-1", "2026-12-13T12:00:00Z", 55.0, 72.0, &["a", "b"]);
        let second = warm_up_record("warm-up-2", "2026-12-13T12:05:00Z", 70.0, 72.0, &["a", "b"]);
        let mut current = session_record("warm-up-2", "warm-up-file", SCORING_VERSION, 70.0);
        current.ended_at = second.ended_at.clone();
        // The current completed run is already persisted: it appears once in
        // chronological order and never duplicates a stored record.
        let entries = warm_up_progress_entries(&current, &[second.clone(), first.clone()]);
        assert_eq!(
            entries,
            vec![("warm-up-1".into(), 55.0), ("warm-up-2".into(), 70.0)]
        );
        assert_eq!(
            warm_up_comparison(&second, &[second.clone(), first.clone()]),
            "+15 points from the previous warm-up."
        );
        assert!(
            warm_up_comparison(&first, std::slice::from_ref(&first)).contains("First recorded")
        );
        // A different tempo or exercise mix is named instead of implying that
        // the raw score change measures improvement.
        let faster = warm_up_record("warm-up-3", "2026-12-13T12:10:00Z", 80.0, 90.0, &["a", "b"]);
        let comparison =
            warm_up_comparison(&faster, &[first.clone(), second.clone(), faster.clone()]);
        assert!(comparison.contains("Not directly comparable"));
        assert!(comparison.contains("tempo"));
        let remixed = warm_up_record("warm-up-4", "2026-12-13T12:15:00Z", 60.0, 72.0, &["c", "d"]);
        let comparison =
            warm_up_comparison(&remixed, &[first.clone(), second.clone(), remixed.clone()]);
        assert!(comparison.contains("exercise mix changed"));
        // Unscored runs have no chart point at all.
        let mut unscored = current;
        unscored.summary.score = None;
        assert!(warm_up_progress_entries(&unscored, &[first, second]).is_empty());
    }

    #[test]
    fn pas_rudiments_display_in_the_manifest_learning_order() {
        // The manifest supplies one complete Vic Firth/John Wooton learning
        // sequence for the PAS 40; the library must present it instead of PAS
        // numerical order while keeping every other block unchanged.
        let catalogue = builtin_catalogue();
        let pas: Vec<(u32, u32)> = catalogue
            .iter()
            .filter(|item| item.pas_number.is_some())
            .map(|item| {
                (
                    item.pas_number.expect("filtered to PAS entries"),
                    item.pas_learning_order.expect("PAS learning order"),
                )
            })
            .collect();
        assert_eq!(pas.len(), 40);
        let mut orders: Vec<u32> = pas.iter().map(|(_, order)| *order).collect();
        orders.sort_unstable();
        assert_eq!(orders, (1..=40).collect::<Vec<u32>>());

        let mut displayed: Vec<&BuiltinRudiment> =
            catalogue.iter().collect::<Vec<&BuiltinRudiment>>();
        displayed.sort_by_key(|item| library_display_order(item));
        // Fundamentals keep the front of the catalogue, the PAS block follows
        // in learning order, then the startup paradiddle and the routines.
        let displayed_pas: Vec<u32> = displayed
            .iter()
            .filter(|item| item.pas_number.is_some())
            .map(|item| item.pas_learning_order.expect("PAS learning order"))
            .collect();
        assert_eq!(displayed_pas, (1..=40).collect::<Vec<u32>>());
        let displayed_ids: Vec<&str> = displayed.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(displayed_ids.first().copied(), Some("f01_singles_quarters"));
        let paradiddle_position = displayed_ids
            .iter()
            .position(|id| *id == "single-paradiddle")
            .expect("startup paradiddle is displayed");
        assert!(
            displayed[paradiddle_position..]
                .iter()
                .all(|item| item.pas_number.is_none()),
            "the PAS block ends before the startup paradiddle and routines"
        );
        assert_eq!(displayed_ids.last().copied(), Some("w12_advanced_warmup"));
        // The very first PAS entry shown must be the single stroke roll, and
        // the fourth the single paradiddle — the learning order, not PAS 4.
        let first_pas = displayed_ids[displayed
            .iter()
            .position(|item| item.pas_number.is_some())
            .unwrap()..]
            .iter()
            .take(4);
        assert_eq!(
            first_pas.collect::<Vec<&&str>>(),
            vec![
                &"pas01_single_stroke_roll",
                &"pas04_multiple_bounce_roll",
                &"pas06_double_stroke_open_roll",
                &"pas16_single_paradiddle"
            ]
        );
    }

    #[test]
    fn startup_paradiddle_and_library_entry_share_canonical_identity() {
        let entry = builtin_catalogue()
            .iter()
            .find(|item| item.id == "single-paradiddle")
            .expect("canonical startup paradiddle is catalogued");
        // The in-memory startup model carries the canonical built-in identity
        // without changing its rhythm, sticking, velocities or 60 BPM tempo.
        let startup = paradiddle();
        assert_eq!(startup.id, entry.id);
        assert_eq!(startup.content_hash, entry.sha256);
        assert_eq!(startup.title, "Single Paradiddle");
        assert_eq!(startup.tempo_bpm, 60.0);

        // Selecting the same exercise from the library parses the canonical
        // asset and adopts the manifest's stable id; the hash already agrees.
        let path = format!(
            "{}/public/exercises/rudiments/single-paradiddle.mid",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).expect("canonical startup MIDI is present");
        let parsed = parse_midi(&data, &format!("{}.mid", entry.title), None)
            .expect("canonical startup MIDI parses");
        assert_eq!(parsed.content_hash, entry.sha256);
        let loaded = canonical_library_exercise(parsed.clone(), &entry.id);
        assert_eq!(loaded.id, "single-paradiddle");
        assert_eq!(loaded.content_hash, startup.content_hash);
        // Identical musical content: onsets, sticking, instruments, accents
        // and velocities all agree with the startup model.
        assert_eq!(loaded.hits.len(), startup.hits.len());
        for (parsed_hit, model_hit) in loaded.hits.iter().zip(startup.hits.iter()) {
            assert_eq!(parsed_hit.beat, model_hit.beat);
            assert_eq!(parsed_hit.hand, model_hit.hand);
            assert_eq!(parsed_hit.instrument, model_hit.instrument);
            assert_eq!(parsed_hit.velocity, model_hit.velocity);
            assert_eq!(parsed_hit.accent, model_hit.accent);
        }
        // A session recorded against either path keys to the same exercise.
        let mut startup_session =
            session_record("startup", &startup.content_hash, SCORING_VERSION, 80.0);
        startup_session.exercise_id = startup.id.clone();
        let mut library_session =
            session_record("library", &loaded.content_hash, SCORING_VERSION, 90.0);
        library_session.exercise_id = loaded.id.clone();
        assert!(same_exercise(&library_session, &startup_session));
        // Sessions recorded before the canonical identity was unified keep
        // their history and high scores (non-destructive compatibility).
        startup_session.exercise_hash = LEGACY_PARADIDDLE_HASH.into();
        assert!(same_exercise(&library_session, &startup_session));
        assert!(is_new_high_score(&library_session, &[startup_session]));
    }

    #[test]
    fn canonical_identity_is_stable_across_repeat_loads_and_isolated_for_personal_imports() {
        let path = format!(
            "{}/public/exercises/rudiments/single-paradiddle.mid",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(&path).expect("canonical startup MIDI is present");
        let first = canonical_library_exercise(
            parse_midi(&data, "Single Paradiddle - startup.mid", None).unwrap(),
            "single-paradiddle",
        );
        let second = canonical_library_exercise(
            parse_midi(&data, "Single Paradiddle - startup.mid", None).unwrap(),
            "single-paradiddle",
        );
        assert_eq!(first.id, second.id);
        assert_eq!(first.content_hash, second.content_hash);

        // Personal imports keep their content-hash identity even when their
        // file name matches a built-in exercise.
        let personal =
            parse_midi(&data, "single-paradiddle.mid", None).expect("personal import parses");
        let untouched = canonical_library_exercise(personal.clone(), "");
        assert_eq!(untouched.id, personal.id);
        assert!(untouched.id.starts_with("import-"));
        assert_eq!(untouched.content_hash, personal.content_hash);
        let unknown = canonical_library_exercise(personal, "not-a-builtin-id");
        assert!(unknown.id.starts_with("import-"));
        // Personal imports keep their content-hash identity: byte-identical
        // content still matches sessions by hash, but the import never adopts
        // the built-in's stable id through a library-load override.
    }

    #[test]
    fn every_builtin_exercise_has_canonical_metadata() {
        // Issue 497: one canonical metadata record per exercise, keyed by the
        // existing stable ID so learner progress identity is unchanged.
        let catalogue = builtin_catalogue();
        assert_eq!(catalogue.len(), 70);
        let mut ids = HashSet::new();
        for item in catalogue {
            assert!(ids.insert(item.id.as_str()), "duplicate id {}", item.id);
            assert_eq!(item.metadata.stable_id, item.id, "{}", item.title);
            assert_eq!(
                item.metadata.technique_tags, item.technique_tags,
                "{}",
                item.title
            );
            assert!(!item.metadata.skill_tags.is_empty(), "{}", item.title);
            assert!(!item.sha256.is_empty(), "{}", item.title);
            // Equipment gating always carries a fallback for unavailable kits.
            assert!(item.metadata.equipment.fallback.is_some(), "{}", item.title);
        }
        let metadata: Vec<_> = catalogue.iter().map(|item| item.metadata.clone()).collect();
        rudiment_core::metadata::validate_catalogue(&metadata)
            .expect("built-in exercise metadata is valid");
        // Weighted multi-skill membership lives on one record per exercise.
        assert!(
            catalogue
                .iter()
                .any(|item| item.metadata.skill_tags.len() >= 3),
            "expected exercises training several skill areas"
        );
    }

    #[test]
    fn builtin_library_levels_have_valid_midi_and_simple_beginner_patterns() {
        // Catalogue counts from the versioned issue 116 manifest.
        assert_eq!(builtin_count(Some(Difficulty::Beginner)), 21);
        assert_eq!(builtin_count(Some(Difficulty::Intermediate)), 24);
        assert_eq!(builtin_count(Some(Difficulty::Advanced)), 25);
        assert_eq!(builtin_count(None), 70);
        for item in builtin_catalogue() {
            // The manifest's asset path must resolve inside the deployed
            // rudiments directory with a matching stable id.
            let file_name = item
                .asset_path
                .rsplit('/')
                .next()
                .expect("asset path has a file name");
            assert_eq!(file_name, format!("{}.mid", item.id), "{}", item.title);
            let path = format!(
                "{}/public/exercises/rudiments/{file_name}",
                env!("CARGO_MANIFEST_DIR")
            );
            let data = std::fs::read(path).expect("built-in MIDI is present");
            let exercise = parse_midi(&data, &item.title, None).expect("built-in MIDI parses");
            assert!(!exercise.hits.is_empty(), "{}", item.title);
            // The whole catalogue is a fixed-tempo 4/4 arrangement set; the
            // manifest must agree with the parsed audio data.
            assert!(
                (exercise.tempo_bpm - item.starting_bpm).abs() < 0.01,
                "{}",
                item.title
            );
            assert_eq!(exercise.hits.len(), item.note_count, "{}", item.title);
            assert_eq!(exercise.content_hash, item.sha256, "{}", item.title);
            assert_eq!(
                (exercise.meter_numerator, exercise.meter_denominator),
                (4, 4),
                "{}",
                item.title
            );
            let last_bar = (exercise.hits.last().unwrap().beat / 4.0).floor() + 1.0;
            assert!(last_bar <= item.bars as f64, "{}", item.title);
            if item.difficulty == Difficulty::Beginner {
                assert!(
                    exercise
                        .hits
                        .iter()
                        .all(|hit| hit.hand != rudiment_core::Hand::Unknown
                            || hit.instrument == rudiment_core::Instrument::Kick),
                    "{}",
                    item.title
                );
                assert!(exercise.hits.last().unwrap().beat < item.bars as f64 * 4.0);
                // Snare-only beginner stroke exercises keep one uniform
                // subdivision; pyramids, warm-ups and grooves mix meters,
                // subdivisions or instruments by design.
                let mono = exercise
                    .hits
                    .iter()
                    .all(|hit| hit.instrument == rudiment_core::Instrument::Snare);
                if mono
                    && matches!(
                        item.id.as_str(),
                        "f01_singles_quarters"
                            | "f02_singles_eighths"
                            | "f04_singles_sixteenths"
                            | "f11_accent_displacement_eighths"
                    )
                {
                    let expected_spacing = match item.id.as_str() {
                        "f01_singles_quarters" => 1.0,
                        "f04_singles_sixteenths" => 0.25,
                        _ => 0.5,
                    };
                    assert!(
                        exercise
                            .hits
                            .windows(2)
                            .all(
                                |pair| ((pair[1].beat - pair[0].beat) - expected_spacing).abs()
                                    < 0.001
                            ),
                        "{}",
                        item.title
                    );
                }
            }
        }
    }

    #[test]
    fn practice_time_formats_accumulated_minutes_and_hours() {
        assert_eq!(format_practice_time(0.0), "0 minutes");
        assert_eq!(format_practice_time(60_000.0), "1 minute");
        assert_eq!(format_practice_time(12.0 * 60_000.0), "12 minutes");
        assert_eq!(format_practice_time(85.0 * 60_000.0), "1 hour 25 minutes");
        assert_eq!(
            format_practice_time(850.0 * 60_000.0),
            "14 hours 10 minutes"
        );
    }

    #[test]
    fn repeat_attempt_aggregate_matches_combined_summaries() {
        let expected = two_note_bar();
        let score = |timestamps: &[f64]| {
            score_session_with_tempo_map(
                &expected,
                &timestamps
                    .iter()
                    .copied()
                    .map(observed_at)
                    .collect::<Vec<_>>(),
                60.0,
                0.0,
                0.0,
                ScoringConfig::default(),
                &[],
            )
        };
        let attempts = vec![
            score(&[0.0, 1_000.0]),
            score(&[10.0]),
            score(&[0.0, 1_040.0, 1_500.0]),
        ];

        let combined = combined_summaries(&attempts);
        let mut aggregate = RepeatAttemptAggregate::default();
        for attempt in &attempts {
            aggregate.push(attempt, 4.0, &[0]);
        }
        let incremental = aggregate.summary();

        assert_eq!(incremental.score, combined.score);
        assert_eq!(incremental.matched, combined.matched);
        assert_eq!(incremental.expected, combined.expected);
        assert_eq!(incremental.missed, combined.missed);
        assert_eq!(incremental.extras, combined.extras);
        assert_eq!(incremental.wrong_instrument, combined.wrong_instrument);
        assert_eq!(incremental.mean_abs_error_ms, combined.mean_abs_error_ms);
        assert_eq!(
            incremental.signed_mean_error_ms,
            combined.signed_mean_error_ms
        );
        // The running aggregate derives the spread from accumulated sums, so
        // it can differ from the concatenated two-pass result only by rounding.
        assert!(
            (incremental.timing_consistency_ms.unwrap() - combined.timing_consistency_ms.unwrap())
                .abs()
                < 1e-9
        );
        assert_eq!(incremental.scoring_version, combined.scoring_version);
        // Per-hit detail is intentionally not retained.
        assert!(incremental.results.is_empty());

        assert_eq!(
            aggregate.aggregates(),
            SessionAggregates::from_summary(&combined)
        );

        // The finish-time diagnosis input must match what the concatenated
        // summary produced. Downstream state keeps only the counts, so compare
        // the recorded attempt rather than the intentionally unretained
        // per-hit error lists.
        let conditions =
            PracticeConditions::new(60.0, MetronomeSupport::Click, DEFAULT_GOOD_MS, 80.0);
        let expected_observation =
            diagnosis_observation(1, "exercise", &[0], conditions, 4.0, &combined);
        let actual_observation = aggregate.observation(1, "exercise", &[0], conditions);
        assert_eq!(actual_observation.canonical, expected_observation.canonical);
        assert_eq!(
            actual_observation
                .bars
                .iter()
                .map(|bar| (bar.bar, bar.expected, bar.perfect, bar.good, bar.missed))
                .collect::<Vec<_>>(),
            expected_observation
                .bars
                .iter()
                .map(|bar| (bar.bar, bar.expected, bar.perfect, bar.good, bar.missed))
                .collect::<Vec<_>>()
        );
        let mut expected_state = LearningState::new(16);
        let mut actual_state = LearningState::new(16);
        let mut expected_record = expected_state.record(&expected_observation, 0).record;
        let mut actual_record = actual_state.record(&actual_observation, 0).record;
        // The repeat aggregate deliberately keeps only counts, so it has no
        // per-hit errors from which to build the bounded timing summary. Every
        // other recorded field must still match exactly.
        assert!(!expected_record.bar_timing.is_empty());
        assert!(actual_record.bar_timing.is_empty());
        expected_record.bar_timing.clear();
        actual_record.bar_timing.clear();
        assert_eq!(actual_record, expected_record);
    }

    #[test]
    fn repeat_attempt_aggregate_retains_no_per_attempt_detail() {
        let expected = two_note_bar();
        let attempt = score_session_with_tempo_map(
            &expected,
            &[observed_at(0.0), observed_at(1_000.0)],
            60.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &[],
        );
        let mut aggregate = RepeatAttemptAggregate::default();
        let baseline = std::mem::size_of_val(&aggregate);
        for _ in 0..1_000 {
            aggregate.push(&attempt, 4.0, &[0]);
        }
        assert_eq!(std::mem::size_of_val(&aggregate), baseline);
        assert_eq!(aggregate.attempts, 1_000);
        // The bar map is bounded by the performed selection, not attempts.
        assert_eq!(aggregate.bars.len(), 1);
        assert!(aggregate.summary().results.is_empty());
    }

    #[test]
    fn failed_repeat_attempts_remain_in_the_score() {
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
        let failed = live_feedback(&expected, &[0.0]);
        include_failed_repeat_attempts(&mut summary, &[(2, failed)]);
        assert_eq!(summary.expected, 4);
        assert_eq!(summary.matched, 3);
        assert_eq!(summary.missed, 1);
        assert_eq!(summary.score, Some(75.0));
    }

    #[test]
    fn live_projection_bounds_unmatched_markers_without_losing_expected_feedback() {
        let expected = LiveJudgement {
            expected_id: Some("expected-note".into()),
            iteration: Some(0),
            expected_beat: Some(0.0),
            actual_beat: None,
            instrument: Instrument::Snare,
            judgement: Judgement::Missed,
            error_ms: 0.0,
            excellent: false,
            note_score: 0.0,
            event_id: Some("expected-note:none:0".into()),
            confirmed: true,
        };
        let mut update = vec![expected];
        update.extend((0..300).map(|index| LiveJudgement {
            expected_id: None,
            iteration: None,
            expected_beat: None,
            actual_beat: Some(index as f64),
            instrument: Instrument::Snare,
            judgement: Judgement::Extra,
            error_ms: 0.0,
            excellent: false,
            note_score: 0.0,
            event_id: Some(format!("extra-{index}")),
            confirmed: true,
        }));

        let mut visible = Vec::new();
        merge_live_feedback(&mut visible, update);

        assert_eq!(visible.len(), LIVE_UNMATCHED_FEEDBACK_LIMIT + 1);
        assert!(
            visible
                .iter()
                .any(|judgement| judgement.expected_id.as_deref() == Some("expected-note"))
        );
        let unmatched = visible
            .iter()
            .filter(|judgement| judgement.expected_id.is_none())
            .collect::<Vec<_>>();
        assert_eq!(unmatched.len(), LIVE_UNMATCHED_FEEDBACK_LIMIT);
        assert_eq!(unmatched[0].event_id.as_deref(), Some("extra-44"));
        assert_eq!(
            unmatched.last().unwrap().event_id.as_deref(),
            Some("extra-299")
        );
    }

    #[test]
    fn live_projection_merge_keeps_only_the_latest_value_for_each_key() {
        let judgement = |expected_id: Option<&str>,
                         iteration: Option<usize>,
                         event_id: Option<&str>,
                         judgement: Judgement,
                         confirmed: bool| LiveJudgement {
            expected_id: expected_id.map(str::to_string),
            iteration,
            expected_beat: expected_id.map(|_| 1.0),
            actual_beat: Some(1.0),
            instrument: Instrument::Snare,
            judgement,
            error_ms: 0.0,
            excellent: judgement == Judgement::Perfect,
            note_score: 0.0,
            event_id: event_id.map(str::to_string),
            confirmed,
        };
        let mut visible = vec![
            judgement(
                Some("expected"),
                Some(0),
                Some("old-expected"),
                Judgement::Perfect,
                true,
            ),
            judgement(None, None, Some("extra"), Judgement::Extra, true),
            judgement(None, None, Some("stale"), Judgement::Extra, false),
        ];
        let update = vec![
            judgement(
                Some("expected"),
                Some(0),
                Some("first-expected"),
                Judgement::Good,
                false,
            ),
            judgement(
                Some("expected"),
                Some(0),
                Some("latest-expected"),
                Judgement::Late,
                false,
            ),
            judgement(None, None, Some("extra"), Judgement::WrongInstrument, false),
            judgement(None, None, Some("extra"), Judgement::Extra, false),
        ];

        merge_live_feedback(&mut visible, update);

        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].event_id.as_deref(), Some("latest-expected"));
        assert_eq!(visible[0].judgement, Judgement::Late);
        assert_eq!(visible[1].event_id.as_deref(), Some("extra"));
        assert_eq!(visible[1].judgement, Judgement::Extra);
    }

    #[test]
    fn merge_live_feedback_reports_whether_the_projection_changed() {
        let judgement = |event_id: &str, confirmed: bool| LiveJudgement {
            expected_id: Some("expected".into()),
            iteration: Some(0),
            expected_beat: Some(0.0),
            actual_beat: Some(0.0),
            instrument: Instrument::Snare,
            judgement: Judgement::Perfect,
            error_ms: 0.0,
            excellent: true,
            note_score: 100.0,
            event_id: Some(event_id.into()),
            confirmed,
        };

        let mut projection = vec![judgement("first", true)];
        // An empty update - a scoring turn that produced nothing - neither
        // clones nor marks the projection, so no visual commit is scheduled.
        assert!(!merge_live_feedback(&mut projection, vec![]));
        assert_eq!(projection.len(), 1);
        // A provisional correction replaces the keyed entry.
        assert!(merge_live_feedback(
            &mut projection,
            vec![judgement("second", false)]
        ));
        assert_eq!(projection[0].event_id.as_deref(), Some("second"));
        // A confirmation of the same entry is a change.
        assert!(merge_live_feedback(
            &mut projection,
            vec![judgement("second", true)]
        ));
        assert_eq!(projection.len(), 1);
        assert!(projection[0].confirmed);
        // Dropping the last unmatched entry through the visual bound is also
        // a change, even though nothing was appended.
        let overflow = (0..LIVE_UNMATCHED_FEEDBACK_LIMIT + 1)
            .map(|index| LiveJudgement {
                expected_id: None,
                iteration: None,
                expected_beat: None,
                actual_beat: Some(index as f64),
                instrument: Instrument::Snare,
                judgement: Judgement::Extra,
                error_ms: 0.0,
                excellent: false,
                note_score: 0.0,
                event_id: Some(format!("overflow-{index}")),
                confirmed: true,
            })
            .collect();
        assert!(merge_live_feedback(&mut projection, overflow));
    }

    /// Issue 278 (A): the boundary drain merges the outgoing attempt's
    /// settled tail feedback into the running successor's projection. Once
    /// the outgoing summary is complete, exactly those judgements are erased
    /// so the repeated attempt begins unjudged - while the successor's own
    /// judgements, including a fresh re-judgement of the same expected note
    /// under a different event id, survive untouched.
    #[test]
    fn drained_tail_feedback_is_erased_without_touching_successor_judgements() {
        let judgement = |expected_id: Option<&str>, event_id: &str| LiveJudgement {
            expected_id: expected_id.map(str::to_string),
            iteration: Some(0),
            expected_beat: expected_id.map(|_| 1.0),
            actual_beat: Some(1.0),
            instrument: Instrument::Snare,
            judgement: Judgement::Late,
            error_ms: 12.0,
            excellent: false,
            note_score: 70.0,
            event_id: Some(event_id.into()),
            confirmed: true,
        };
        // The outgoing attempt's final two notes settled during the drain and
        // were merged onto the successor's frames; the successor has already
        // judged its own first note, and re-judged one of the tail notes
        // under a fresh event id (the keyed merge replaced the drained
        // entry).
        let mut projection = vec![
            judgement(Some("bar-0-note-14"), "bar-0-note-14:3221.400:12"),
            judgement(Some("bar-0-note-15"), "bar-0-note-15:3327.900:13"),
            judgement(Some("bar-0-note-0"), "bar-0-note-0:3335.100:0"),
            judgement(Some("bar-0-note-15"), "bar-0-note-15:3340.200:1"),
        ];
        let drained_ids = [
            "bar-0-note-14:3221.400:12".to_string(),
            "bar-0-note-15:3327.900:13".to_string(),
        ];

        assert!(remove_drained_events(&mut projection, &drained_ids));
        let event_ids: Vec<_> = projection
            .iter()
            .map(|judgement| judgement.event_id.as_deref().unwrap())
            .collect();
        assert_eq!(
            event_ids,
            ["bar-0-note-0:3335.100:0", "bar-0-note-15:3340.200:1"]
        );
        // Erasing again is a no-op and schedules no commit.
        assert!(!remove_drained_events(&mut projection, &drained_ids));
        // An empty ledger never touches the projection.
        assert!(!remove_drained_events(&mut projection, &[]));
        assert_eq!(projection.len(), 2);
    }

    /// Quantify the projection cost that each visual commit serializes at
    /// early, middle and late positions of a long iteration. This is a
    /// labelled proxy: serde_json bytes here stand in for the
    /// serde_wasm_bindgen payload the browser receives. Per hit the presenter
    /// performs none of this work - only the commit does.
    #[test]
    fn visual_commit_payload_proxy_across_long_iterations() {
        let unmatched = |index: usize| LiveJudgement {
            expected_id: None,
            iteration: None,
            expected_beat: None,
            actual_beat: Some(index as f64),
            instrument: Instrument::Snare,
            judgement: Judgement::Extra,
            error_ms: 0.0,
            excellent: false,
            note_score: 0.0,
            event_id: Some(format!("unmatched:{index}")),
            confirmed: true,
        };
        let mut projection = Vec::new();
        for (position, count) in [("early", 32), ("middle", 128), ("late", 256)] {
            while projection.len() < count {
                let index = projection.len();
                let update = if index % 8 == 0 {
                    vec![LiveJudgement {
                        expected_id: Some(format!("expected-{index}")),
                        iteration: Some(0),
                        expected_beat: Some(index as f64),
                        actual_beat: Some(index as f64),
                        instrument: Instrument::Snare,
                        judgement: Judgement::Good,
                        error_ms: 12.0,
                        excellent: false,
                        note_score: 90.0,
                        event_id: Some(format!("expected-{index}:hit")),
                        confirmed: true,
                    }]
                } else {
                    vec![unmatched(index)]
                };
                assert!(merge_live_feedback(&mut projection, update));
            }
            let items = projection.len();
            let bytes = serde_json::to_vec(&projection)
                .expect("proxy serialization")
                .len();
            assert_eq!(items, count, "{position} position item count");
            // The whole projection is still handed to the notation diff per
            // commit; entry-level deltas are the coordinated F06/F07 follow-up.
            assert!(bytes > 0, "{position} position must quantify payload bytes");
            assert!(
                bytes < 64 * 1024,
                "{position} position payload {bytes} bytes"
            );
        }
    }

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

    fn diagnostic_sample(velocity: u8) -> DiagnosticSample {
        DiagnosticSample {
            id: 0,
            timestamp: Some(velocity as f64),
            receipt_ms: None,
            message_type: "note_on".into(),
            channel: 10,
            note: 38,
            velocity,
            raw: vec![0x99, 38, velocity],
            delivery: None,
        }
    }

    #[test]
    fn diagnostic_sample_line_preserves_message_details() {
        let sample = DiagnosticSample {
            id: 0,
            timestamp: Some(1234.567),
            receipt_ms: None,
            message_type: "cc".into(),
            channel: 10,
            note: 4,
            velocity: 90,
            raw: vec![153, 38, 100],
            delivery: None,
        };
        assert_eq!(
            sample.line(),
            "1234.567 ms · cc ch10 · note 4 · velocity 90 · raw [153, 38, 100]"
        );
    }

    #[test]
    fn diagnostic_sample_line_reports_delivery_details() {
        let sample = DiagnosticSample {
            delivery: Some(DeliveryNote {
                recovered: false,
                event_ms: 1_000.0,
                watermark_ms: 1_150.0,
                instrument: "snare",
            }),
            ..diagnostic_sample(100)
        };
        let line = sample.line();
        assert!(line.contains("⚠ quarantined snare event 1000.000 ms · watermark 1150.000 ms"));
        let recovered = DiagnosticSample {
            delivery: Some(DeliveryNote {
                recovered: true,
                event_ms: 1_030.0,
                watermark_ms: 1_150.0,
                instrument: "snare",
            }),
            ..diagnostic_sample(100)
        };
        let line = recovered.line();
        assert!(line.contains("recovered snare event 1030.000 ms · watermark 1150.000 ms"));
        assert!(!line.contains("quarantined"));
    }

    #[test]
    fn diagnostic_sample_line_reports_receipt_delay_and_foreign_domain() {
        // A wrapper stamp near its receipt time stays unflagged.
        let sample = DiagnosticSample {
            id: 0,
            timestamp: Some(1234.0),
            receipt_ms: Some(1234.25),
            message_type: "note_off".into(),
            channel: 10,
            note: 38,
            velocity: 0,
            raw: vec![137, 38, 0],
            delivery: None,
        };
        assert_eq!(
            sample.line(),
            "1234.000 ms · note_off ch10 · note 38 · velocity 0 · raw [137, 38, 0] · Δreceipt +0.250 ms"
        );
        // An epoch-like stamp sits in a foreign time domain and is flagged.
        let epoch_sample = DiagnosticSample {
            timestamp: Some(1_765_000_000_000.0),
            receipt_ms: Some(1234.25),
            ..sample.clone()
        };
        assert!(
            epoch_sample
                .line()
                .contains("Δreceipt -1764999998765.750 ms")
        );
        assert!(epoch_sample.line().contains("⚠ stamp-domain"));
        // A missing wrapper stamp is surfaced instead of masquerading as 0 ms.
        let missing = DiagnosticSample {
            timestamp: None,
            receipt_ms: Some(1234.25),
            ..sample
        };
        assert!(missing.line().starts_with("stamp missing · note_off"));
    }

    #[test]
    fn wrapper_stamp_domain_classification_matches_the_wrapper_contract() {
        assert_eq!(
            wrapper_stamp_domain(Some(1200.0), Some(1200.5)),
            StampDomain::InDomain
        );
        // Epoch-like native stamp, far ahead of the performance clock.
        assert_eq!(
            wrapper_stamp_domain(Some(1_765_000_000_000.0), Some(1200.5)),
            StampDomain::Foreign
        );
        // A stamp far behind the receipt clock is also a foreign domain, and
        // scoring must not silently re-time such events.
        assert_eq!(
            wrapper_stamp_domain(Some(-120_001.0), Some(0.0)),
            StampDomain::Foreign
        );
        assert_eq!(
            wrapper_stamp_domain(Some(f64::NAN), Some(1200.5)),
            StampDomain::NonFinite
        );
        assert_eq!(
            wrapper_stamp_domain(None, Some(1200.5)),
            StampDomain::Missing
        );
        assert_eq!(
            wrapper_stamp_domain(Some(1200.0), None),
            StampDomain::Unknown
        );
    }

    #[test]
    fn stamp_audit_summary_detects_nonmonotonic_stamps_bursts_and_max_delay() {
        let samples = vec![
            // In-order stamp, no delay.
            DiagnosticSample {
                id: 0,
                timestamp: Some(100.0),
                receipt_ms: Some(100.2),
                message_type: "note_on".into(),
                channel: 10,
                note: 38,
                velocity: 90,
                raw: vec![],
                delivery: None,
            },
            // Burst member: delivered within 1 ms of the previous receipt.
            DiagnosticSample {
                id: 1,
                timestamp: Some(100.1),
                receipt_ms: Some(100.3),
                message_type: "note_off".into(),
                channel: 10,
                note: 38,
                velocity: 0,
                raw: vec![],
                delivery: None,
            },
            // Burst member with a backwards wrapper stamp.
            DiagnosticSample {
                id: 2,
                timestamp: Some(99.0),
                receipt_ms: Some(100.4),
                message_type: "cc".into(),
                channel: 10,
                note: 4,
                velocity: 90,
                raw: vec![],
                delivery: None,
            },
            // Separate delivery, foreign epoch-like domain.
            DiagnosticSample {
                id: 3,
                timestamp: Some(1_765_000_000_000.0),
                receipt_ms: Some(101.6),
                message_type: "cc".into(),
                channel: 10,
                note: 7,
                velocity: 90,
                raw: vec![],
                delivery: None,
            },
            // Missing wrapper stamp.
            DiagnosticSample {
                id: 4,
                timestamp: None,
                receipt_ms: Some(102.0),
                message_type: "cc".into(),
                channel: 10,
                note: 9,
                velocity: 90,
                raw: vec![],
                delivery: None,
            },
        ];
        let summary = stamp_audit_summary(&samples);
        assert_eq!(summary.samples, 5);
        assert_eq!(summary.missing_stamps, 1);
        assert_eq!(summary.non_finite_stamps, 0);
        assert_eq!(summary.foreign_domain_stamps, 1);
        assert_eq!(summary.nonmonotonic_stamps, 1);
        assert_eq!(summary.burst_runs, 2);
        assert_eq!(summary.largest_burst, 3);
        assert_eq!(summary.max_receipt_delay_ms, Some(100.4 - 99.0));
    }

    #[test]
    fn format_stamp_audit_line_records_wrapper_version_and_metrics() {
        let line = format_stamp_audit_line(
            Some("3.3.1"),
            Some(StampAuditSummary {
                samples: 12,
                missing_stamps: 1,
                non_finite_stamps: 0,
                foreign_domain_stamps: 2,
                nonmonotonic_stamps: 1,
                burst_runs: 3,
                largest_burst: 5,
                max_receipt_delay_ms: Some(4.213),
                recovered: 0,
                quarantined: 0,
            }),
        );
        assert_eq!(
            line,
            "WebMidi.js 3.3.1 · 12 stamps · missing 1 · non-finite 0 · foreign-domain 2 · nonmonotonic 1 · bursts 3 (max 5) · max Δreceipt +4.213 ms"
        );
        assert_eq!(
            format_stamp_audit_line(None, None),
            "wrapper version unknown · stamp audit unavailable"
        );
    }

    #[test]
    fn publish_ring_snapshot_sets_the_list_and_its_audit_from_the_same_window() {
        let diagnostics = RwSignal::new(Vec::<DiagnosticEntry>::new());
        let stamp_audit = RwSignal::new(None::<StampAuditSummary>);
        let mut ring = VecDeque::new();
        ring.push_back(diagnostic_sample(90));
        publish_ring_snapshot(&diagnostics, &stamp_audit, &mut ring);
        let entries = diagnostics.get_untracked();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].line, ring.front().expect("sample").line());
        let summary = stamp_audit.get_untracked().expect("audit summary");
        assert_eq!(summary.samples, 1);
        assert_eq!(summary.max_receipt_delay_ms, None);
    }

    #[test]
    fn diagnostics_ring_is_bounded_and_keeps_the_newest_messages() {
        let mut ring = VecDeque::new();
        let next_id = Cell::new(0u64);
        for velocity in 1..=15u8 {
            push_diagnostic_sample(&mut ring, &next_id, diagnostic_sample(velocity));
        }
        assert_eq!(ring.len(), DIAGNOSTICS_RING_LEN);
        // The newest sample is last in the ring and first in the visible list.
        assert_eq!(ring.back().expect("newest sample").velocity, 15);
        assert_eq!(ring.front().expect("oldest sample").velocity, 4);
        let entries = diagnostics_entries_from_ring(&ring);
        assert_eq!(entries.len(), DIAGNOSTICS_RING_LEN);
        assert_eq!(entries[0].line, ring.back().expect("newest sample").line());
        assert_eq!(
            entries[DIAGNOSTICS_RING_LEN - 1].line,
            ring.front().expect("oldest sample").line()
        );
        // Keys are unique and strictly decreasing, so a keyed list only
        // inserts the newest row and removes the oldest one on each update.
        assert!(entries.windows(2).all(|pair| pair[0].id > pair[1].id));
        let unique_ids: HashSet<u64> = entries.iter().map(|entry| entry.id).collect();
        assert_eq!(unique_ids.len(), DIAGNOSTICS_RING_LEN);
    }

    #[test]
    fn diagnostics_ring_retains_hidden_traffic_for_a_reopening_view() {
        // Messages that arrive while every diagnostics view is hidden are
        // still retained in the ring, so a view that opens later shows them.
        let mut ring = VecDeque::new();
        let next_id = Cell::new(0u64);
        push_diagnostic_sample(&mut ring, &next_id, diagnostic_sample(7));
        push_diagnostic_sample(&mut ring, &next_id, diagnostic_sample(112));
        let entries = diagnostics_entries_from_ring(&ring);
        assert!(entries[0].line.contains("velocity 112"));
        assert!(entries[1].line.contains("velocity 7"));
    }

    #[test]
    fn active_pathway_round_trips_through_the_settings_store() {
        // Issue 180: the active pathway context persists through the existing
        // camelCase settings store alongside the retained path selection, so it
        // survives ordinary navigation and a reload without a second store.
        let saved = Settings {
            active_pathway: Some("pas-40".into()),
            ..Settings::default()
        };
        let value = serde_json::to_value(&saved).unwrap();
        assert_eq!(value["activePathway"], "pas-40");
        let restored: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(restored.active_pathway.as_deref(), Some("pas-40"));

        // Older stores without the field restore to no active pathway, and
        // exiting writes the cleared value back the same way.
        let cleared: Settings = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(cleared.active_pathway, None);
        let cleared_value = serde_json::to_value(&Settings {
            active_pathway: None,
            ..Settings::default()
        })
        .unwrap();
        assert_eq!(cleared_value["activePathway"], serde_json::Value::Null);
    }

    #[test]
    fn malformed_settings_field_preserves_valid_neighbours() {
        // F-01/F-02: a stored 111 BPM with a malformed precision payload used
        // to fail the whole record parse, reload as 60 BPM and then be
        // overwritten by autosave. Field-by-field recovery keeps the tempo and
        // rejects only the unreadable field.
        let value = serde_json::json!({
            "bpm": 111,
            "precision": {"schema_version": "not-a-number"},
            "snareReferenceMode": "notes"
        });
        let recovered = recover_settings(&value).expect("object record");
        assert_eq!(recovered.settings.bpm, Some(111.0));
        assert_eq!(
            recovered.settings.snare_reference_mode.as_deref(),
            Some("notes")
        );
        assert_eq!(recovered.rejected, vec!["precision"]);
        assert_eq!(recovered.recovered, 2);
    }

    #[test]
    fn non_object_settings_record_is_not_recovered() {
        // Preserve the original record: the caller must not enable autosave.
        assert!(recover_settings(&serde_json::json!("broken")).is_none());
        assert!(recover_settings(&serde_json::json!(42)).is_none());
    }

    #[test]
    fn wholly_malformed_settings_record_recovers_nothing() {
        let value = serde_json::json!({"bpm": "fast", "precision": 7});
        let recovered = recover_settings(&value).expect("object record");
        assert_eq!(recovered.recovered, 0);
        assert_eq!(recovered.settings.bpm, None);
        assert_eq!(recovered.rejected, vec!["bpm", "precision"]);
    }

    fn diagnosis_hit(beat: Option<f64>, judgement: Judgement, error: Option<f64>) -> HitResult {
        HitResult {
            expected_id: beat.map(|_| "expected".into()),
            expected_beat: beat,
            expected_timestamp_ms: None,
            observed_ms: error.map(|error| 1_000.0 + error),
            actual_timestamp_ms: None,
            error_ms: error,
            window_ms: 100.0,
            instrument: Instrument::Snare,
            midi_note: None,
            judgement,
            excellent: false,
            note_score: 0.0,
            missed: matches!(judgement, Judgement::Missed),
        }
    }

    #[test]
    fn diagnosis_groups_canonical_results_by_source_bar() {
        let results = vec![
            diagnosis_hit(Some(0.0), Judgement::Perfect, Some(5.0)),
            diagnosis_hit(Some(5.0), Judgement::Missed, None),
            diagnosis_hit(Some(4.0), Judgement::Good, Some(-3.0)),
            // Extra hits carry no expected beat and stay attempt-level.
            diagnosis_hit(None, Judgement::Extra, None),
        ];
        let bars = diagnosis_bar_observations(&results, 4.0, &[0, 1]);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].bar, 0);
        assert_eq!(bars[0].expected, 1);
        assert_eq!(bars[0].perfect, 1);
        assert_eq!(bars[0].matched_errors_ms, vec![5.0]);
        assert_eq!(bars[1].bar, 1);
        assert_eq!(bars[1].expected, 2);
        assert_eq!(bars[1].good, 1);
        assert_eq!(bars[1].missed, 1);
        assert_eq!(bars[1].matched_errors_ms, vec![-3.0]);

        let summary = SessionSummary {
            score: None,
            matched: 2,
            expected: 3,
            missed: 1,
            extras: 1,
            wrong_instrument: 0,
            mean_abs_error_ms: None,
            signed_mean_error_ms: None,
            timing_consistency_ms: None,
            scoring_version: SCORING_VERSION.into(),
            results,
        };
        let conditions = PracticeConditions::new(
            60.0,
            diagnosis_metronome_support(true, 1),
            DEFAULT_GOOD_MS,
            80.0,
        );
        let observation = diagnosis_observation(7, "exercise", &[0, 1], conditions, 4.0, &summary);
        assert_eq!(observation.attempt, 7);
        assert_eq!(observation.performed_bars, vec![0, 1]);
        assert_eq!(observation.canonical.expected, 3);
        assert_eq!(observation.canonical.perfect, 1);
        assert_eq!(observation.canonical.good, 1);
        assert_eq!(observation.canonical.missed, 1);
        assert_eq!(observation.canonical.extra, 1);
        assert_eq!(observation.bars.len(), 2);
        assert_eq!(conditions.metronome, MetronomeSupport::Click);
    }

    fn diagnosis_summary_of(results: Vec<HitResult>) -> SessionSummary {
        let missed = results
            .iter()
            .filter(|result| result.judgement == Judgement::Missed)
            .count();
        let matched = results
            .iter()
            .filter(|result| {
                matches!(
                    result.judgement,
                    Judgement::Perfect
                        | Judgement::Good
                        | Judgement::OnTime
                        | Judgement::Early
                        | Judgement::Late
                )
            })
            .count();
        SessionSummary {
            score: None,
            matched,
            expected: matched + missed,
            missed,
            extras: 0,
            wrong_instrument: 0,
            mean_abs_error_ms: None,
            signed_mean_error_ms: None,
            timing_consistency_ms: None,
            scoring_version: SCORING_VERSION.into(),
            results,
        }
    }

    #[test]
    fn diagnosis_maps_noncontiguous_timeline_beats_to_performed_bars() {
        // Performed bars 1 and 3: timeline bar 1 is source 1, timeline bar 2
        // is source 3 (not source 2).
        let results = vec![
            diagnosis_hit(Some(4.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(8.0), Judgement::Missed, None),
        ];
        let bars = diagnosis_bar_observations(&results, 4.0, &[1, 3]);
        assert_eq!(
            bars.iter().map(|bar| bar.bar).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(bars[0].perfect, 1);
        assert_eq!(bars[1].missed, 1);
    }

    #[test]
    fn looped_noncontiguous_diagnosis_practises_only_performed_weak_bars() {
        // Two loops over bars [1, 3]: timeline bars 1..4 map to 1, 3, 1, 3.
        let results = vec![
            diagnosis_hit(Some(4.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(8.0), Judgement::Missed, None),
            diagnosis_hit(Some(12.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(16.0), Judgement::Missed, None),
        ];
        let summary = diagnosis_summary_of(results);
        let bars = diagnosis_bar_observations(&summary.results, 4.0, &[1, 3]);
        assert_eq!(
            bars.iter().map(|bar| bar.bar).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(bars[0].perfect, 2);
        assert_eq!(bars[1].missed, 2);

        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let conditions =
            PracticeConditions::new(60.0, MetronomeSupport::Click, DEFAULT_GOOD_MS, 80.0);
        let mut recommendation = None;
        for attempt in 1..=4u64 {
            let observation =
                diagnosis_observation(attempt, "exercise", &[1, 3], conditions, 4.0, &summary);
            state.record(&observation, 0);
            if let DiagnosisOutcome::Recommendation(found) =
                policy.observe(&state, &observation, PracticeMode::Practice)
            {
                recommendation = Some(found);
            }
        }
        let recommendation = recommendation.expect("expected a recommendation");
        assert_eq!(recommendation.range, BarRange::new(3, 3));
        let practise_selection: Vec<usize> = recommendation.range.bars().collect();
        assert_eq!(practise_selection, vec![3]);
    }

    #[test]
    fn diagnosis_metronome_support_tracks_enablement_and_subdivision() {
        assert_eq!(diagnosis_metronome_support(false, 4), MetronomeSupport::Off);
        assert_eq!(
            diagnosis_metronome_support(true, 1),
            MetronomeSupport::Click
        );
        assert_eq!(
            diagnosis_metronome_support(true, 2),
            MetronomeSupport::Subdivision
        );
    }

    #[test]
    fn a_drained_attempt_keeps_its_launch_time_metronome() {
        // A seamless successor may already play new support when the previous
        // attempt's scoring tail drains. The drained attempt is observed with
        // what it launched with; an ordinary attempt uses its own launch.
        assert_eq!(
            attempt_metronome_support(Some(MetronomeSupport::Click), MetronomeSupport::Subdivision,),
            MetronomeSupport::Click
        );
        assert_eq!(
            attempt_metronome_support(None, MetronomeSupport::Subdivision),
            MetronomeSupport::Subdivision
        );
    }

    fn diagnosis_summary(fail_bar_one: bool) -> SessionSummary {
        let results = (0..4)
            .map(|bar| {
                let beat = bar as f64 * 4.0;
                if bar == 1 && fail_bar_one {
                    diagnosis_hit(Some(beat), Judgement::Missed, None)
                } else {
                    diagnosis_hit(Some(beat), Judgement::Perfect, Some(2.0))
                }
            })
            .collect::<Vec<_>>();
        let missed = results
            .iter()
            .filter(|result| result.judgement == Judgement::Missed)
            .count();
        SessionSummary {
            score: None,
            matched: results.len() - missed,
            expected: results.len(),
            missed,
            extras: 0,
            wrong_instrument: 0,
            mean_abs_error_ms: None,
            signed_mean_error_ms: None,
            timing_consistency_ms: None,
            scoring_version: SCORING_VERSION.into(),
            results,
        }
    }

    #[test]
    fn assembled_observations_drive_a_dismissible_recommendation() {
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let conditions =
            PracticeConditions::new(60.0, MetronomeSupport::Click, DEFAULT_GOOD_MS, 80.0);
        let mut last = None;
        for attempt in 1..=4u64 {
            // The first attempt is warm-up; the next three repeat the weak bar.
            let summary = diagnosis_summary(attempt >= 2);
            let observation = diagnosis_observation(
                attempt,
                "exercise",
                &[0, 1, 2, 3],
                conditions,
                4.0,
                &summary,
            );
            state.record(&observation, 0);
            let outcome = policy.observe(&state, &observation, PracticeMode::Practice);
            last = Some((observation, outcome));
        }
        let (observation, outcome) = last.unwrap();
        let DiagnosisOutcome::Recommendation(recommendation) = outcome else {
            panic!("expected a recommendation, got {outcome:?}");
        };
        assert!(recommendation.range.contains(1));
        let key = diagnosis_prompt_key(&recommendation);
        policy.choose(DiagnosisChoice::Dismiss, &recommendation);
        // Unchanged evidence is suppressed after a dismissal.
        assert_eq!(
            policy.observe(&state, &observation, PracticeMode::Practice),
            DiagnosisOutcome::Dismissed
        );
        assert_eq!(diagnosis_prompt_key(&recommendation), key);
    }

    fn repetition_context(expected_per_repetition: usize) -> RepetitionDiagnosisContext {
        RepetitionDiagnosisContext {
            exercise: "exercise".into(),
            content_hash: "hash".into(),
            selected_track: 0,
            performed_bars: vec![0],
            patterns: Vec::new(),
            conditions: PracticeConditions::new(
                60.0,
                MetronomeSupport::Click,
                DEFAULT_GOOD_MS,
                80.0,
            ),
            bar_beats: 4.0,
            sequence_origin: 0.0,
            sequence_length: 4.0,
            expected_per_repetition,
            origin_ms: 0.0,
            bpm: 60.0,
            tempo_map: Vec::new(),
        }
    }

    #[test]
    fn looped_run_splits_into_one_independent_attempt_per_repetition() {
        // Four repetitions of one bar: repetitions 2 and 4 fail the bar.
        let results = vec![
            diagnosis_hit(Some(0.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(1.0), Judgement::Perfect, Some(-2.0)),
            diagnosis_hit(Some(4.0), Judgement::Missed, None),
            diagnosis_hit(Some(5.0), Judgement::Perfect, Some(3.0)),
            diagnosis_hit(Some(8.0), Judgement::Perfect, Some(1.0)),
            diagnosis_hit(Some(9.0), Judgement::Perfect, Some(-1.0)),
            diagnosis_hit(Some(12.0), Judgement::Missed, None),
            diagnosis_hit(Some(13.0), Judgement::Missed, None),
        ];
        let summary = diagnosis_summary_of(results);
        let context = repetition_context(2);
        let attempts = (0..4)
            .map(|repetition| context.summary_for(&summary, repetition, 4))
            .collect::<Vec<_>>();
        assert_eq!(attempts.len(), 4);
        assert!(attempts.iter().all(|attempt| attempt.expected == 2));
        assert_eq!(attempts[0].missed, 0);
        assert_eq!(attempts[1].missed, 1);
        assert_eq!(attempts[2].missed, 0);
        assert_eq!(attempts[3].missed, 2);

        // Each repetition is its own diagnosis attempt: the first is
        // familiarisation and the remaining three are comparable evidence.
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let mut recommendation = None;
        for (index, attempt) in attempts.iter().enumerate() {
            let observation = context.observation(index as u64 + 1, attempt);
            state.record(&observation, 0);
            if let DiagnosisOutcome::Recommendation(found) =
                policy.observe(&state, &observation, PracticeMode::Practice)
            {
                recommendation = Some(found);
            }
        }
        let recommendation =
            recommendation.expect("four finite loops should establish persistent weakness");
        assert_eq!(recommendation.range, BarRange::new(0, 0));
    }

    fn observe_looped_summaries(
        context: &RepetitionDiagnosisContext,
        state: &mut LearningState,
        policy: &mut DiagnosisPolicy,
        attempt_offset: u64,
        summaries: &[SessionSummary],
    ) -> Vec<DiagnosisOutcome> {
        summaries
            .iter()
            .enumerate()
            .map(|(index, summary)| {
                let observation = context.observation(attempt_offset + index as u64 + 1, summary);
                state.record(&observation, 0);
                policy.observe(state, &observation, PracticeMode::Practice)
            })
            .collect()
    }

    #[test]
    fn clean_looped_repetitions_never_suggest_focused_practice() {
        // Four clean repetitions: enough comparable attempts, but no weakness.
        let results = (0..4)
            .flat_map(|repetition| {
                let base = repetition as f64 * 4.0;
                [
                    diagnosis_hit(Some(base), Judgement::Perfect, Some(1.0)),
                    diagnosis_hit(Some(base + 1.0), Judgement::Perfect, Some(-1.0)),
                ]
            })
            .collect::<Vec<_>>();
        let summary = diagnosis_summary_of(results);
        let context = repetition_context(2);
        let summaries = (0..4)
            .map(|repetition| context.summary_for(&summary, repetition, 4))
            .collect::<Vec<_>>();
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let outcomes = observe_looped_summaries(&context, &mut state, &mut policy, 0, &summaries);
        assert!(
            outcomes
                .iter()
                .all(|outcome| !matches!(outcome, DiagnosisOutcome::Recommendation(_))),
            "clean repetitions must not diagnose: {outcomes:?}"
        );
    }

    #[test]
    fn too_few_looped_repetitions_stay_below_the_evidence_threshold() {
        // Three failing repetitions are still one warm-up plus only two
        // assessed attempts, one short of the policy's default requirement.
        let results = (0..3)
            .flat_map(|repetition| {
                let base = repetition as f64 * 4.0;
                [
                    diagnosis_hit(Some(base), Judgement::Missed, None),
                    diagnosis_hit(Some(base + 1.0), Judgement::Missed, None),
                ]
            })
            .collect::<Vec<_>>();
        let summary = diagnosis_summary_of(results);
        let context = repetition_context(2);
        let summaries = (0..3)
            .map(|repetition| context.summary_for(&summary, repetition, 3))
            .collect::<Vec<_>>();
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let outcomes = observe_looped_summaries(&context, &mut state, &mut policy, 0, &summaries);
        assert!(
            outcomes
                .iter()
                .all(|outcome| !matches!(outcome, DiagnosisOutcome::Recommendation(_))),
            "insufficient repetitions must not diagnose: {outcomes:?}"
        );
        assert!(matches!(
            outcomes.last(),
            Some(DiagnosisOutcome::InsufficientEvidence { .. })
        ));
    }

    #[test]
    fn changed_conditions_do_not_pool_repetition_evidence() {
        let failing = diagnosis_summary_of(vec![
            diagnosis_hit(Some(0.0), Judgement::Missed, None),
            diagnosis_hit(Some(1.0), Judgement::Missed, None),
        ]);
        let context = repetition_context(2);
        let summaries = (0..4).map(|_| failing.clone()).collect::<Vec<_>>();
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let outcomes = observe_looped_summaries(&context, &mut state, &mut policy, 0, &summaries);
        assert!(
            outcomes
                .iter()
                .any(|outcome| matches!(outcome, DiagnosisOutcome::Recommendation(_))),
            "the first run should establish persistent weakness: {outcomes:?}"
        );

        // A tempo change makes the new repetition incomparable with the first
        // run, so it starts a fresh warm-up instead of inheriting a prompt.
        let mut faster = repetition_context(2);
        faster.conditions =
            PracticeConditions::new(75.0, MetronomeSupport::Click, DEFAULT_GOOD_MS, 80.0);
        faster.bpm = 75.0;
        let outcomes = observe_looped_summaries(&faster, &mut state, &mut policy, 4, &[failing]);
        assert_eq!(outcomes, vec![DiagnosisOutcome::WarmingUp { remaining: 1 }]);
    }

    #[test]
    fn dismissal_identity_ignores_monotonic_evidence_counts() {
        let failing = diagnosis_summary_of(vec![
            diagnosis_hit(Some(0.0), Judgement::Missed, None),
            diagnosis_hit(Some(1.0), Judgement::Missed, None),
        ]);
        let context = repetition_context(2);
        let summaries = (0..5).map(|_| failing.clone()).collect::<Vec<_>>();
        let mut state = LearningState::new(16);
        let mut policy = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let outcomes = observe_looped_summaries(&context, &mut state, &mut policy, 0, &summaries);
        let recommendations = outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                DiagnosisOutcome::Recommendation(recommendation) => Some(recommendation),
                _ => None,
            })
            .collect::<Vec<_>>();
        let (first, later) = (
            recommendations.first().expect("first recommendation"),
            recommendations.last().expect("later recommendation"),
        );
        // The exact evidence digest changes as the weakness continues...
        assert_ne!(diagnosis_prompt_key(first), diagnosis_prompt_key(later));
        // ...but the stable identity does not, so a dismissal still holds.
        let identity = diagnosis_recommendation_identity(first);
        assert_eq!(identity, diagnosis_recommendation_identity(later));
        assert!(diagnosis_prompt_suppressed(later, None, Some(&identity)));
    }

    #[test]
    fn unaddressed_hits_are_owned_by_the_repetition_they_sounded_in() {
        let mut extra = diagnosis_hit(None, Judgement::Extra, None);
        extra.actual_timestamp_ms = Some(4_500.0);
        let results = vec![
            diagnosis_hit(Some(0.0), Judgement::Perfect, Some(2.0)),
            diagnosis_hit(Some(1.0), Judgement::Perfect, Some(-2.0)),
            diagnosis_hit(Some(4.0), Judgement::Missed, None),
            diagnosis_hit(Some(5.0), Judgement::Perfect, Some(3.0)),
            extra,
            diagnosis_hit(Some(8.0), Judgement::Perfect, Some(1.0)),
            diagnosis_hit(Some(9.0), Judgement::Perfect, Some(-1.0)),
        ];
        let summary = diagnosis_summary_of(results);
        let context = repetition_context(2);
        let attempts = (0..3)
            .map(|repetition| context.summary_for(&summary, repetition, 3))
            .collect::<Vec<_>>();
        assert_eq!(attempts[0].extras, 0);
        assert_eq!(attempts[1].extras, 1);
        assert_eq!(attempts[2].extras, 0);
    }

    #[test]
    fn continuous_tracker_consumes_each_settled_repetition_exactly_once() {
        let mut expected = two_note_bar();
        let mut second = expected.clone();
        for hit in &mut second {
            hit.id = format!("{}-second", hit.id);
            hit.beat += 4.0;
            hit.notation_beat += 4.0;
        }
        expected.extend(second);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        let mut tracker = ContinuousRepetitionDiagnosis {
            context: repetition_context(2),
            next: 0,
            match_ms: DEFAULT_MATCH_MS,
        };

        // The first repetition's tail is not settled yet.
        let before_tail = 4_000.0 + DEFAULT_MATCH_MS;
        scorer.advance_event_time(before_tail).unwrap();
        assert!(tracker.settled(&scorer, 2).is_empty());
        assert_eq!(tracker.next, 0);

        // Once its last note can no longer match, exactly one attempt lands.
        scorer
            .advance_event_time(4_000.0 + 2.0 * DEFAULT_MATCH_MS + 1.0)
            .unwrap();
        let settled = tracker.settled(&scorer, 2);
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].expected, 2);
        assert_eq!(tracker.next, 1);
        // Re-observing the same settled ledger must not duplicate it.
        assert!(tracker.settled(&scorer, 2).is_empty());

        scorer
            .advance_event_time(8_000.0 + 2.0 * DEFAULT_MATCH_MS + 1.0)
            .unwrap();
        let settled = tracker.settled(&scorer, 2);
        assert_eq!(settled.len(), 1);
        assert_eq!(tracker.next, 2);
        assert!(tracker.settled(&scorer, 2).is_empty());
    }

    #[test]
    fn diagnosis_choice_persists_through_the_settings_store() {
        let saved = Settings {
            diagnosis_enabled: Some(false),
            diagnosis_dismissed: Some("exercise|0|1|60".into()),
            ..Settings::default()
        };
        let value = serde_json::to_value(&saved).unwrap();
        assert_eq!(value["diagnosisEnabled"], false);
        assert_eq!(value["diagnosisDismissed"], "exercise|0|1|60");
        let restored: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(restored.diagnosis_enabled, Some(false));
        assert_eq!(
            restored.diagnosis_dismissed.as_deref(),
            Some("exercise|0|1|60")
        );

        let recovered = recover_settings(&serde_json::json!({
            "diagnosisEnabled": true,
            "diagnosisDismissed": "other"
        }))
        .expect("object record");
        assert_eq!(recovered.settings.diagnosis_enabled, Some(true));
        assert_eq!(
            recovered.settings.diagnosis_dismissed.as_deref(),
            Some("other")
        );
    }

    #[test]
    fn trial_boundary_keeps_or_replaces_the_seamless_placeholder() {
        use TrialBoundaryAction::*;
        // No placeholder: launch the decided pass immediately.
        assert_eq!(
            trial_boundary_action(Some(TrialStage::Focus), false, false, None),
            Launch
        );
        assert_eq!(
            trial_boundary_action(Some(TrialStage::Reassess), false, false, None),
            Launch
        );
        // The placeholder already performs the decided stage: keep it.
        assert_eq!(
            trial_boundary_action(
                Some(TrialStage::Focus),
                false,
                true,
                Some(TrialStage::Focus)
            ),
            KeepPlaceholder
        );
        assert_eq!(
            trial_boundary_action(
                Some(TrialStage::Reassess),
                false,
                true,
                Some(TrialStage::Reassess)
            ),
            KeepPlaceholder
        );
        // Competence changed the stage while a focused placeholder runs: defer
        // the reassessment launch to that placeholder's own boundary.
        assert_eq!(
            trial_boundary_action(
                Some(TrialStage::Reassess),
                false,
                true,
                Some(TrialStage::Focus)
            ),
            DeferLaunch
        );
        // The trial is finished: no further pass is launched.
        assert_eq!(
            trial_boundary_action(
                Some(TrialStage::Finished),
                false,
                true,
                Some(TrialStage::Focus)
            ),
            Stop
        );
        assert_eq!(trial_boundary_action(None, false, false, None), Stop);
    }

    #[test]
    fn recovery_offer_stops_the_trial_instead_of_continuing() {
        use TrialBoundaryAction::*;
        // #364: at the floor the learner must choose; never launch another
        // pass, whether or not a seamless placeholder is running.
        assert_eq!(
            trial_boundary_action(Some(TrialStage::Focus), true, false, None),
            Stop
        );
        assert_eq!(
            trial_boundary_action(Some(TrialStage::Focus), true, true, Some(TrialStage::Focus)),
            Stop
        );
        assert!(!trial_continues_after_attempt(
            Some(TrialStage::Focus),
            true,
            true
        ));
        // Without a recovery offer a comparable focused attempt continues,
        // and an incomparable one does not.
        assert!(trial_continues_after_attempt(
            Some(TrialStage::Focus),
            false,
            true
        ));
        assert!(trial_continues_after_attempt(
            Some(TrialStage::Reassess),
            false,
            true
        ));
        assert!(!trial_continues_after_attempt(
            Some(TrialStage::Focus),
            false,
            false
        ));
        assert!(!trial_continues_after_attempt(
            Some(TrialStage::Finished),
            false,
            true
        ));
    }

    #[test]
    fn cancelling_a_focused_trial_restores_the_original_tempo() {
        // #364: a trial may start below the target. Cancelling it from
        // adaptive start/toggle must restore the original tempo, not leave the
        // slowed practice tempo for the adaptive session to adopt.
        let selected_bars = RwSignal::new(vec![2, 3]);
        let loops = RwSignal::new(1u8);
        let repeat = RwSignal::new(false);
        let tolerance = RwSignal::new(40.0);
        let bpm = RwSignal::new(45.0);
        let metronome = RwSignal::new(false);
        let subdivision = RwSignal::new(1u8);
        restore_trial_settings(
            TrialRestoration {
                selection: vec![0, 1, 2, 3],
                loops: 2,
                repeat_until_good: true,
                tolerance_ms: 60.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Click,
                subdivision: 1,
            },
            selected_bars,
            loops,
            repeat,
            tolerance,
            bpm,
            metronome,
            subdivision,
        );
        assert_eq!(bpm.get_untracked(), 60.0);
        assert!(metronome.get_untracked());
        assert_eq!(selected_bars.get_untracked(), vec![0, 1, 2, 3]);
        assert_eq!(loops.get_untracked(), 2);
        assert!(repeat.get_untracked());
        assert_eq!(tolerance.get_untracked(), 60.0);
    }

    #[test]
    fn cancelling_a_focused_trial_restores_the_exact_subdivision() {
        // The support level only distinguishes "some subdivision" from a
        // click. Leaving the trial must put back the learner's exact
        // subdivision (here sixteenth notes), not collapse it to eighths.
        let selected_bars = RwSignal::new(vec![2, 3]);
        let loops = RwSignal::new(1u8);
        let repeat = RwSignal::new(false);
        let tolerance = RwSignal::new(40.0);
        let bpm = RwSignal::new(45.0);
        let metronome = RwSignal::new(true);
        let subdivision = RwSignal::new(2u8);
        restore_trial_settings(
            TrialRestoration {
                selection: vec![0, 1, 2, 3],
                loops: 2,
                repeat_until_good: true,
                tolerance_ms: 60.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Subdivision,
                subdivision: 4,
            },
            selected_bars,
            loops,
            repeat,
            tolerance,
            bpm,
            metronome,
            subdivision,
        );
        assert!(metronome.get_untracked());
        assert_eq!(subdivision.get_untracked(), 4);
    }

    #[test]
    fn full_reset_discards_the_focused_trial_without_restoring_its_context() {
        // #393: confirming a full reset while a focused trial runs must not
        // leave the trial alive to restore its pre-trial tempo, selection and
        // loops on Exit or at the next boundary.
        let conditions = PracticeConditions::new(45.0, MetronomeSupport::Off, 30.0, 80.0);
        let session = TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(1, 2),
            conditions,
            TrialRestoration {
                selection: vec![0, 1, 2, 3],
                loops: 2,
                repeat_until_good: true,
                tolerance_ms: 55.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Subdivision,
                subdivision: 4,
            },
            Some(75.0),
        )
        .unwrap();
        let trial_session = Rc::new(RefCell::new(Some(session)));
        let trial_pending = Rc::new(RefCell::new(Some(ExecutionStart::resolve(
            CountIn::Off,
            false,
        ))));
        let trial_placeholder_stage = Rc::new(Cell::new(Some(TrialStage::Focus)));
        let trial_prompt = RwSignal::new(Some(TrialPrompt::Practising {
            range: BarRange::new(1, 2),
            clean_streak: 1,
            required: 3,
            note: "focused".into(),
        }));
        let trial_precision_hold = RwSignal::new(Some(30.0));
        let precision_tolerance = RwSignal::new(30.0);
        let precision_tracker = Rc::new(RefCell::new(PrecisionTracker::new()));
        let tracker_tolerance = precision_tracker.borrow().tolerance_ms();
        let metronome = RwSignal::new(false);
        let subdivision = RwSignal::new(1u8);

        discard_trial_for_exercise_reset(
            &trial_session,
            &trial_pending,
            &trial_placeholder_stage,
            trial_prompt,
            trial_precision_hold,
            precision_tolerance,
            &precision_tracker,
            metronome,
            subdivision,
        );

        assert!(trial_session.borrow().is_none());
        assert!(trial_pending.borrow().is_none());
        assert_eq!(trial_placeholder_stage.get(), None);
        assert!(trial_prompt.get_untracked().is_none());
        assert!(trial_precision_hold.get_untracked().is_none());
        // The trial's frozen tolerance is released to the autonomous tracker,
        // not to the pre-trial value it would have restored on a normal exit.
        assert_eq!(precision_tolerance.get_untracked(), tracker_tolerance);
        // Exact support the trial interrupted comes back.
        assert!(metronome.get_untracked());
        assert_eq!(subdivision.get_untracked(), 4);
    }

    #[test]
    fn trial_hold_wins_over_autonomous_precision_requests() {
        // While held, an autonomous request (the adaptive tracker) can never
        // change the practice tolerance; only the safety cap can lower it.
        assert_eq!(
            resolve_practice_tolerance(Some(60.0), Some(20.0), 100.0),
            Some(60.0)
        );
        assert_eq!(
            resolve_practice_tolerance(Some(60.0), Some(90.0), 100.0),
            Some(60.0)
        );
        assert_eq!(
            resolve_practice_tolerance(Some(60.0), None, 40.0),
            Some(40.0)
        );
        // Without a hold the caller keeps its own autonomous value.
        assert_eq!(resolve_practice_tolerance(None, Some(20.0), 100.0), None);
    }

    #[test]
    fn focused_trial_uses_production_observations_and_restores_context() {
        let conditions = PracticeConditions::new(60.0, MetronomeSupport::Click, 60.0, 80.0);
        let selection = vec![0, 1, 2, 3];
        let mut state = LearningState::new(8);
        let baseline_summary = diagnosis_summary(true);
        state.record(
            &diagnosis_observation(
                1,
                "exercise",
                &selection,
                conditions,
                4.0,
                &baseline_summary,
            ),
            0,
        );
        let baseline = baseline_accuracy_pct(&state, &selection);
        assert_eq!(baseline, Some(75.0));

        let mut trial = TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(1, 2),
            conditions,
            TrialRestoration {
                selection: selection.clone(),
                loops: 2,
                repeat_until_good: false,
                tolerance_ms: 60.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Click,
                subdivision: 1,
            },
            baseline,
        )
        .unwrap();
        let mut competent = None;
        for attempt in 2..=5u64 {
            let event = trial.observe(&diagnosis_observation(
                attempt,
                "exercise",
                &[1, 2],
                conditions,
                4.0,
                &diagnosis_summary(false),
            ));
            if let TrialEvent::Competent { restoration, .. } = event {
                competent = Some(restoration);
            }
        }
        assert_eq!(
            competent
                .expect("three clean repetitions demonstrate competence")
                .selection,
            selection
        );
        assert_eq!(trial.stage(), rudiment_core::learning::TrialStage::Reassess);

        let event = trial.observe(&diagnosis_observation(
            6,
            "exercise",
            &selection,
            conditions,
            4.0,
            &diagnosis_summary(false),
        ));
        let TrialEvent::Reassessed(reassessment) = event else {
            panic!("expected a reassessment, got {event:?}");
        };
        assert_eq!(reassessment.verdict, ReassessmentVerdict::Improved);
        assert_eq!(trial.stage(), rudiment_core::learning::TrialStage::Finished);
    }
}

#[cfg(test)]
mod timing_trend_lifecycle_tests {
    use super::*;

    const ALL_BOUNDARIES: [TimingTrendBoundary; 6] = [
        TimingTrendBoundary::AttemptStart,
        TimingTrendBoundary::TempoChange,
        TimingTrendBoundary::CountIn,
        TimingTrendBoundary::Pause,
        TimingTrendBoundary::Resume,
        TimingTrendBoundary::SelectionChange,
    ];

    fn feedback(judgement: Judgement, error_ms: Option<f64>, confirmed: bool) -> ScoringFeedback {
        ScoringFeedback {
            result: HitResult {
                expected_id: Some("note-1".into()),
                expected_beat: Some(4.0),
                expected_timestamp_ms: Some(4000.0),
                observed_ms: Some(4000.0 + error_ms.unwrap_or(0.0)),
                actual_timestamp_ms: Some(4000.0 + error_ms.unwrap_or(0.0)),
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
        // Strong late hits: the cue waits for enough samples and sustained
        // evidence before entering, and late results routed from an outgoing
        // attempt never advance it.
        for _ in 0..7 {
            trend.observe_update(&[feedback(Judgement::Late, Some(30.0), true)], false);
        }
        assert_eq!(trend.cue(), TimingCue::Neutral);
        trend.observe_update(&[feedback(Judgement::Late, Some(30.0), true)], false);
        assert_eq!(trend.cue(), TimingCue::Dragging);
        trend.observe_update(&[feedback(Judgement::Early, Some(-60.0), true)], true);
        assert_eq!(trend.cue(), TimingCue::Dragging);
        trend.reset_for(TimingTrendBoundary::CountIn);
        assert_eq!(trend.cue(), TimingCue::Neutral);
        assert!(trend.snapshot().is_empty());
    }

    #[test]
    fn every_attempt_lifecycle_boundary_discards_the_prior_trend() {
        for boundary in ALL_BOUNDARIES {
            let trend = TimingTrendHandle::new();
            for index in 0..8 {
                trend.observe_update(
                    &[feedback(Judgement::Late, Some(20.0 + index as f64), true)],
                    false,
                );
            }
            assert!(!trend.snapshot().is_empty(), "{boundary:?} needs history");
            trend.reset_for(boundary);
            assert!(
                trend.snapshot().is_empty(),
                "{boundary:?} must discard the prior trend"
            );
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
