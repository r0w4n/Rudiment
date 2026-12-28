//! The compact personal lesson outcome written once when a Coach check
//! settles (issue #590, C11a).
//!
//! The record is assembled only from authoritative scoring evidence and the
//! actual attempt conditions: canonical counts, the timing trend's signed
//! movement and spread, the settled decision's target/outcome and the setup the
//! player actually used. It never holds a second raw hit stream, and it is
//! serialised straight to the storage contract; no presentation state, DOM
//! data or transport timing participates.

use serde::Serialize;
use wasm_bindgen::{JsCast, JsValue, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};

use rudiment_core::learning::{CanonicalAttemptResult, CoachRetest};

use crate::{AdaptiveDecision, Exercise, SCORING_VERSION, coach_trend::CompletedTimingTrend};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = rudiment, js_name = getCoachHistoryContext)]
    fn get_coach_history_context() -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = saveCoachLesson)]
    fn save_coach_lesson(value: JsValue) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = loadLatestCoachLesson)]
    fn load_latest_coach_lesson(material: JsValue) -> js_sys::Promise;
    #[wasm_bindgen(js_namespace = rudiment, js_name = clearCoachHistory)]
    fn clear_coach_history() -> js_sys::Promise;
}

/// Compact counts and timing aggregates for one settled outcome.
#[derive(Debug, Clone, Copy, Serialize)]
struct OutcomeCounts {
    status: &'static str,
    expected_count: Option<usize>,
    matched_count: Option<usize>,
    missed_count: Option<usize>,
    signed_movement_ms: Option<f64>,
    target_signed_error_ms: Option<f64>,
    spread_ms: Option<f64>,
}

impl OutcomeCounts {
    fn retest(
        summary: &rudiment_core::SessionSummary,
        verdict: CoachRetest,
        target_signed_error_ms: Option<f64>,
    ) -> Self {
        Self {
            status: match verdict {
                CoachRetest::Held => "held",
                CoachRetest::TargetUnresolved => "target_unresolved",
                CoachRetest::OtherErrors => "other_errors",
                CoachRetest::Inconclusive => "inconclusive",
            },
            expected_count: Some(summary.expected),
            matched_count: Some(summary.matched),
            missed_count: Some(summary.missed),
            signed_movement_ms: summary.signed_mean_error_ms,
            target_signed_error_ms,
            spread_ms: summary.timing_consistency_ms,
        }
    }

    fn baseline(counts: CanonicalAttemptResult) -> Self {
        Self {
            status: "observed",
            expected_count: Some(counts.expected),
            matched_count: Some(counts.matched()),
            missed_count: Some(counts.missed),
            signed_movement_ms: None,
            target_signed_error_ms: None,
            spread_ms: None,
        }
    }
}

/// The versioned storage record. Field names mirror the checked-in
/// `coach-history.mjs` contract exactly; unknown values stay `null`.
#[derive(Debug, Serialize)]
pub(super) struct CoachLesson {
    schema_version: u32,
    lesson_id: String,
    attempt_id: String,
    profile_id: String,
    history_epoch: u64,
    completed_at_ms: f64,
    day_id: String,
    material: Material,
    tempo: Tempo,
    support: Support,
    input: Input,
    scoring: Scoring,
    evidence: Evidence,
    target: Option<TargetNote>,
    intervention: Option<&'static str>,
    baseline: Option<OutcomeCounts>,
    focus: Option<TargetNote>,
    retest: Option<OutcomeCounts>,
}

#[derive(Debug, Serialize)]
struct Material {
    exercise_id: Option<String>,
    content_hash: Option<String>,
    track: Option<usize>,
    source_bars: Vec<usize>,
}

#[derive(Debug, Serialize)]
struct Tempo {
    target_bpm: Option<f64>,
    actual_bpm: Option<f64>,
    tempo_map_hash: Option<String>,
}

#[derive(Debug, Serialize)]
struct Support {
    metronome: Option<bool>,
    subdivision: Option<u8>,
    support_state: Option<&'static str>,
    cue_state: Option<&'static str>,
    /// Whether the focused passes added a straight-eighth click that the
    /// player's original setup did not already provide. `None` when no focused
    /// retest was recorded.
    focused_eighth_click: Option<bool>,
}

#[derive(Debug, Serialize)]
struct Input {
    input_class: Option<&'static str>,
    setup_revision: Option<String>,
}

#[derive(Debug, Serialize)]
struct Scoring {
    version: Option<&'static str>,
    window_version: Option<&'static str>,
    windows: Windows,
}

#[derive(Debug, Serialize)]
struct Windows {
    excellent_ms: Option<f64>,
    good_ms: Option<f64>,
    match_ms: Option<f64>,
}

#[derive(Debug, Serialize)]
struct Evidence {
    expected_count: Option<usize>,
    matched_count: Option<usize>,
    missed_count: Option<usize>,
    extra_count: Option<usize>,
    wrong_instrument_count: Option<usize>,
    on_time_count: Option<usize>,
    distinct_onset_count: Option<usize>,
    onset_span_ms: Option<f64>,
    signed_movement_ms: Option<f64>,
    spread_ms: Option<f64>,
}

#[derive(Debug, Serialize)]
struct TargetNote {
    bar: Option<usize>,
    beat: Option<f64>,
    voice: Option<&'static str>,
}

impl CoachLesson {
    /// Assemble the one compact outcome for the settled check that just
    /// finished. `summary` is the final settled attempt the decision consumed;
    /// the timing snapshot supplies the confirmed signed movement and spread.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn settled(
        exercise: &Exercise,
        summary: &rudiment_core::SessionSummary,
        performed_bars: &[usize],
        decision: &AdaptiveDecision,
        timing: &CompletedTimingTrend,
        target_bpm: f64,
        actual_bpm: f64,
        metronome: bool,
        subdivision: u8,
        excellent_ms: f64,
        good_ms: f64,
        input_class: &'static str,
        setup_revision: Option<u64>,
        lesson_id: &str,
    ) -> Self {
        let completed_at_ms = js_sys::Date::now().floor();
        let guidance = decision.guidance.as_ref();
        let check = guidance.and_then(|guidance| guidance.coach_retest_result);
        let repeated = check
            .map(|check| check.target)
            .or_else(|| guidance.and_then(|guidance| guidance.repeated_timing));
        let target_note = |target: rudiment_core::learning::RepeatedTimingTarget| TargetNote {
            bar: Some(target.bar),
            beat: Some(target.offset_micro_beats as f64 / 1_000_000.0 + 1.0),
            voice: Some(rudiment_core::learning::instrument_label(target.instrument)),
        };
        // The focused retest records the player's own click setup separately
        // from any eighth click temporarily added for focus. Legacy records
        // without focused assistance evidence fall back to the settled check
        // conditions and make no added-support claim.
        let (metronome, subdivision) = check
            .map(|check| {
                (
                    check.original_metronome != rudiment_core::learning::MetronomeSupport::Off,
                    check.original_subdivision,
                )
            })
            .unwrap_or((metronome, subdivision));
        let focused_eighth_click = check.map(|check| check.eighth_click_assisted);
        let target_signed_error_ms = check.and_then(|check| {
            crate::coach_observation::target_signed_error_ms(
                exercise,
                performed_bars,
                summary,
                check.target,
            )
        });
        let snapshot = &timing.snapshot;
        Self {
            schema_version: 1,
            lesson_id: lesson_id.to_string(),
            attempt_id: lesson_id.to_string(),
            profile_id: String::new(),
            history_epoch: 0,
            completed_at_ms,
            day_id: day_id(completed_at_ms),
            material: Material {
                exercise_id: Some(exercise.id.clone()),
                content_hash: Some(exercise.content_hash.clone()),
                track: Some(exercise.selected_track),
                source_bars: performed_bars.to_vec(),
            },
            tempo: Tempo {
                target_bpm: Some(target_bpm),
                actual_bpm: Some(actual_bpm),
                tempo_map_hash: Some(format!("{:x}", tempo_map_hash(exercise))),
            },
            support: Support {
                metronome: Some(metronome),
                subdivision: Some(subdivision),
                support_state: Some(if metronome { "audible" } else { "silent" }),
                cue_state: Some(if snapshot.samples > 0 {
                    "shown"
                } else {
                    "not-shown"
                }),
                focused_eighth_click,
            },
            input: Input {
                input_class: Some(input_class),
                setup_revision: setup_revision.map(|revision| revision.to_string()),
            },
            scoring: Scoring {
                version: Some(SCORING_VERSION),
                window_version: None,
                windows: Windows {
                    excellent_ms: Some(excellent_ms),
                    good_ms: Some(good_ms),
                    match_ms: Some(rudiment_core::DEFAULT_MATCH_MS),
                },
            },
            evidence: Evidence {
                expected_count: Some(summary.expected),
                matched_count: Some(summary.matched),
                missed_count: Some(summary.missed),
                extra_count: Some(summary.extras),
                wrong_instrument_count: Some(summary.wrong_instrument),
                on_time_count: Some(
                    summary
                        .results
                        .iter()
                        .filter(|result| {
                            matches!(
                                result.judgement,
                                rudiment_core::Judgement::Perfect
                                    | rudiment_core::Judgement::Good
                                    | rudiment_core::Judgement::OnTime
                            )
                        })
                        .count(),
                ),
                distinct_onset_count: Some(distinct_onsets(summary)),
                onset_span_ms: onset_span_ms(summary),
                signed_movement_ms: summary.signed_mean_error_ms,
                spread_ms: summary.timing_consistency_ms,
            },
            target: repeated.map(target_note),
            intervention: Some(if check.is_some() {
                "focused-repeat"
            } else {
                "steady-check"
            }),
            baseline: check
                .and_then(|check| check.baseline)
                .map(OutcomeCounts::baseline),
            focus: check.map(|check| target_note(check.target)),
            retest: check
                .map(|check| OutcomeCounts::retest(summary, check.verdict, target_signed_error_ms)),
        }
    }
}

/// A stable ID for one settled write, independent of page-local run counters.
pub(super) fn new_lesson_id() -> Option<String> {
    let crypto = web_sys::window()?.crypto().ok()?;
    let mut random = [0u8; 16];
    crypto.get_random_values_with_u8_array(&mut random).ok()?;
    Some(format!("coach-{:032x}", u128::from_be_bytes(random)))
}

fn day_id(completed_at_ms: f64) -> String {
    let date = js_sys::Date::new(&JsValue::from_f64(completed_at_ms));
    date.to_iso_string().as_string().unwrap_or_default()[..10].to_string()
}

fn tempo_map_hash(exercise: &Exercise) -> u64 {
    exercise.tempo_map.iter().fold(0u64, |hash, change| {
        hash.wrapping_mul(31)
            .wrapping_add(change.tick)
            .wrapping_mul(31)
            .wrapping_add(change.beat.to_bits())
            .wrapping_mul(31)
            .wrapping_add(change.bpm.to_bits())
    })
}

fn distinct_onsets(summary: &rudiment_core::SessionSummary) -> usize {
    summary
        .results
        .iter()
        .filter(|result| result.expected_id.is_some())
        .map(|result| result.expected_id.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .len()
}

fn onset_span_ms(summary: &rudiment_core::SessionSummary) -> Option<f64> {
    let times = summary
        .results
        .iter()
        .filter_map(|result| result.actual_timestamp_ms)
        .collect::<Vec<_>>();
    let first = times.first()?;
    let last = times.last()?;
    Some((last - first).max(0.0))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct CoachLessonSave {
    pub(super) saved: bool,
    pub(super) message: String,
}

fn save_result_message(value: JsValue) -> CoachLessonSave {
    let saved = js_sys::Reflect::get(&value, &JsValue::from_str("saved"))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let stale = js_sys::Reflect::get(&value, &JsValue::from_str("stale"))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mismatch = js_sys::Reflect::get(&value, &JsValue::from_str("profileMismatch"))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let expired = js_sys::Reflect::get(&value, &JsValue::from_str("expired"))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let duplicate = js_sys::Reflect::get(&value, &JsValue::from_str("duplicate"))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let conflict = js_sys::Reflect::get(&value, &JsValue::from_str("conflict"))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let message = if saved {
        "This lesson was saved on this device.".into()
    } else if stale || mismatch {
        "This lesson was not saved. It will last for this session only.".into()
    } else if expired {
        "This lesson was not kept. It will last for this session only.".into()
    } else if duplicate {
        "This lesson was already saved on this device.".into()
    } else if conflict {
        "This lesson could not be saved. It will last for this session only.".into()
    } else {
        "This lesson will last for this session only.".into()
    };
    CoachLessonSave { saved, message }
}

/// Save the settled outcome through the storage contract. Deduplication,
/// retention, profile identity and epoch checks all live in that contract.
pub(super) fn save_settled_lesson(
    lesson: CoachLesson,
    set_status: impl Fn(CoachLessonSave) + 'static,
) {
    spawn_local(async move {
        let context = match JsFuture::from(get_coach_history_context()).await {
            Ok(context) if context.is_object() => context,
            _ => {
                set_status(CoachLessonSave {
                    saved: false,
                    message: "This lesson will last for this session only.".into(),
                });
                return;
            }
        };
        let profile_id = js_string(&context, "profile_id");
        let history_epoch = js_number(&context, "history_epoch").filter(|epoch| {
            epoch.is_finite()
                && *epoch >= 0.0
                && *epoch <= 9_007_199_254_740_991.0
                && epoch.fract() == 0.0
        });
        let (Some(profile_id), Some(history_epoch)) = (profile_id, history_epoch) else {
            set_status(CoachLessonSave {
                saved: false,
                message: "This lesson will last for this session only.".into(),
            });
            return;
        };
        let json = serde_json::to_string(&lesson).unwrap_or_else(|_| "null".into());
        let record = js_sys::JSON::parse(&json).unwrap_or(JsValue::NULL);
        if !record.is_object() {
            set_status(CoachLessonSave {
                saved: false,
                message: "This lesson will last for this session only.".into(),
            });
            return;
        }
        if let Some(object) = record.dyn_ref::<js_sys::Object>() {
            let _ = js_sys::Reflect::set(
                object,
                &JsValue::from_str("profile_id"),
                &JsValue::from_str(&profile_id),
            );
            let _ = js_sys::Reflect::set(
                object,
                &JsValue::from_str("history_epoch"),
                &JsValue::from_f64(history_epoch),
            );
        }
        match JsFuture::from(save_coach_lesson(record)).await {
            Ok(value) => set_status(save_result_message(value)),
            Err(_) => set_status(CoachLessonSave {
                saved: false,
                message: "This lesson will last for this session only.".into(),
            }),
        }
    });
}

fn js_string(value: &JsValue, key: &str) -> Option<String> {
    js_sys::Reflect::get(value, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_string())
}
fn js_number(value: &JsValue, key: &str) -> Option<f64> {
    js_sys::Reflect::get(value, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_f64())
}
fn js_object(value: &JsValue, key: &str) -> Option<JsValue> {
    js_sys::Reflect::get(value, &JsValue::from_str(key))
        .ok()
        .filter(|v| v.is_object())
}

/// The latest compact lesson recap for this material, if one exists.
pub(super) async fn latest_lesson_recap(
    exercise: &Exercise,
    source_bars: &[usize],
) -> Option<String> {
    let material = serde_json::json!({
        "exercise_id": exercise.id,
        "content_hash": exercise.content_hash,
        "track": exercise.selected_track,
        "source_bars": source_bars,
    });
    let material_json = serde_json::to_string(&material).ok()?;
    let material = js_sys::JSON::parse(&material_json).ok()?;
    let lesson = JsFuture::from(load_latest_coach_lesson(material))
        .await
        .ok()?;
    if lesson.is_null() || lesson.is_undefined() {
        return None;
    }
    let day = js_string(&lesson, "day_id").unwrap_or_else(|| "a previous day".into());
    let evidence = js_object(&lesson, "evidence");
    let (on_time, expected) = evidence
        .as_ref()
        .map(|e| {
            (
                js_number(e, "on_time_count"),
                js_number(e, "expected_count"),
            )
        })
        .unwrap_or((None, None));
    let counts = match (on_time, expected) {
        (Some(on_time), Some(expected)) => format!("{on_time:.0} of {expected:.0} on time"),
        _ => "a recorded result".into(),
    };
    let retest = js_object(&lesson, "retest").and_then(|r| js_string(&r, "status"));
    let outcome = match retest.as_deref() {
        Some("held") => "the fix held",
        Some("still_difficult") | Some("other_errors") | Some("target_unresolved") => {
            "it was still difficult"
        }
        Some("inconclusive") => "the check was inconclusive",
        _ => "the lesson finished",
    };
    Some(format!("Last lesson ({day}): {counts}; {outcome}."))
}

/// The latest compact lesson outcome as a follow-up check, if the stored
/// record earns one. The material lookup matches exercise identity, content
/// hash, track and the exact full source bars; the pure decision owns age,
/// support naming and whether a clean check retired the reminder.
pub(super) async fn latest_lesson_followup(
    exercise: &Exercise,
    source_bars: &[usize],
) -> Option<crate::coach_followup::FollowupHint> {
    let material = serde_json::json!({
        "exercise_id": exercise.id,
        "content_hash": exercise.content_hash,
        "track": exercise.selected_track,
        "source_bars": source_bars,
    });
    let material_json = serde_json::to_string(&material).ok()?;
    let material = js_sys::JSON::parse(&material_json).ok()?;
    let lesson = JsFuture::from(load_latest_coach_lesson(material))
        .await
        .ok()?;
    if lesson.is_null() || lesson.is_undefined() {
        return None;
    }
    let json = js_sys::JSON::stringify(&lesson).ok()?.as_string()?;
    let parsed = crate::coach_followup::parse_lesson(&json)?;
    crate::coach_followup::followup_hint(&parsed, js_sys::Date::now())
}

/// Forget every compact lesson outcome for the active player.
pub(super) fn forget_coach_history(on_done: impl Fn() + 'static) {
    spawn_local(async move {
        let _ = JsFuture::from(clear_coach_history()).await;
        on_done();
    });
}
