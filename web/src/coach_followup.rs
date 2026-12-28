//! Coach C11b (issue 591): turn the latest compact lesson outcome into one
//! fresh follow-up check of the previous target.
//!
//! This module is pure and deterministic. The browser layer reads the latest
//! compact lesson record for the exact material and passes its JSON here; the
//! decision about whether it earns a reminder, what it names, the stored check
//! conditions and the age boundary all live in this one owner.

const FOLLOWUP_MAX_AGE_MS: f64 = 28.0 * 86_400_000.0;
const DIRECTION_MIN_MS: f64 = 1.0;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct FollowupLesson {
    pub(super) completed_at_ms: f64,
    pub(super) bpm: f64,
    pub(super) bar: Option<usize>,
    pub(super) signed_movement_ms: Option<f64>,
    pub(super) retest_status: Option<String>,
    pub(super) metronome: bool,
    pub(super) subdivision: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct FollowupHint {
    pub(super) text: String,
    pub(super) bpm: f64,
    pub(super) metronome: bool,
    pub(super) subdivision: u8,
}

fn format_bpm(bpm: f64) -> String {
    if (bpm - bpm.round()).abs() < 1e-9 {
        format!("{}", bpm.round() as i64)
    } else {
        format!("{bpm}")
    }
}

/// Parse the compact record returned by the storage contract. Unknown or
/// malformed values yield `None` rather than an invented claim.
pub(super) fn parse_lesson(json: &str) -> Option<FollowupLesson> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let completed_at_ms = value.get("completed_at_ms")?.as_f64()?;
    let tempo = value.get("tempo");
    let bpm = tempo
        .and_then(|tempo| tempo.get("actual_bpm").and_then(|v| v.as_f64()))
        .or_else(|| tempo.and_then(|tempo| tempo.get("target_bpm").and_then(|v| v.as_f64())))?;
    let target_bar = value
        .get("target")
        .and_then(|target| target.get("bar"))
        .and_then(|bar| bar.as_u64())
        .map(|bar| bar as usize);
    let retest = value.get("retest");
    let retest_status = retest
        .and_then(|retest| retest.get("status"))
        .and_then(|status| status.as_str())
        .map(str::to_owned);
    // Only the settled retest carries the check outcome. The whole-run
    // evidence offset is not evidence of the target's direction.
    let signed_movement_ms = retest
        .and_then(|retest| retest.get("signed_movement_ms"))
        .and_then(|v| v.as_f64());
    let support = value.get("support");
    let metronome = support
        .and_then(|support| support.get("metronome"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let subdivision = support
        .and_then(|support| support.get("subdivision"))
        .and_then(|v| v.as_u64())
        .unwrap_or(1)
        .clamp(1, 255) as u8;
    Some(FollowupLesson {
        completed_at_ms,
        bpm,
        bar: target_bar,
        signed_movement_ms,
        retest_status,
        metronome,
        subdivision,
    })
}

/// Choose the single follow-up check taught by the latest lesson, or `None`
/// when the check was clean, held without extra support, is stale, or is not
/// settled evidence of an unresolved target.
pub(super) fn followup_hint(lesson: &FollowupLesson, now_ms: f64) -> Option<FollowupHint> {
    if !lesson.completed_at_ms.is_finite() || !now_ms.is_finite() || !lesson.bpm.is_finite() {
        return None;
    }
    let age = now_ms - lesson.completed_at_ms;
    if !(0.0..=FOLLOWUP_MAX_AGE_MS).contains(&age) {
        return None;
    }
    let status = lesson.retest_status.as_deref()?;
    let click_label = |subdivision: u8| -> &'static str {
        match subdivision {
            2 => "eighth-note click",
            4 => "sixteenth-note click",
            _ => "extra click",
        }
    };
    let supported = lesson.metronome && lesson.subdivision >= 2;
    match status {
        // Held only with added click support: offer the original click once.
        "held" if supported => Some(FollowupHint {
            text: format!(
                "Last time you needed the {} at {} BPM. Let\u{2019}s try the original click once.",
                click_label(lesson.subdivision),
                format_bpm(lesson.bpm)
            ),
            bpm: lesson.bpm,
            metronome: true,
            subdivision: 1,
        }),
        // Only an unresolved target earns a reminder about the target. A held
        // result or other-notes error is not a target failure claim.
        "target_unresolved" => {
            let bar = lesson.bar? + 1;
            let direction = match lesson.signed_movement_ms {
                Some(signed) if signed <= -DIRECTION_MIN_MS => "early",
                Some(signed) if signed >= DIRECTION_MIN_MS => "late",
                _ => "unresolved",
            };
            let support = if supported {
                format!(" with the {}", click_label(lesson.subdivision))
            } else {
                String::new()
            };
            if direction == "unresolved" {
                Some(FollowupHint {
                    text: format!(
                        "Last time bar {bar} needed work{support}. Let\u{2019}s check it in the full run."
                    ),
                    bpm: lesson.bpm,
                    metronome: lesson.metronome,
                    subdivision: lesson.subdivision,
                })
            } else {
                Some(FollowupHint {
                    text: format!(
                        "Last time bar {bar} was {direction}{support}. Let\u{2019}s check it in the full run."
                    ),
                    bpm: lesson.bpm,
                    metronome: lesson.metronome,
                    subdivision: lesson.subdivision,
                })
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesson() -> FollowupLesson {
        FollowupLesson {
            completed_at_ms: 1_000_000.0,
            bpm: 70.0,
            bar: Some(4),
            signed_movement_ms: Some(-14.0),
            retest_status: Some("target_unresolved".into()),
            metronome: true,
            subdivision: 1,
        }
    }

    #[test]
    fn unresolved_target_names_bar_direction_and_full_run() {
        let hint = followup_hint(&lesson(), 2_000_000.0).expect("a follow-up hint");
        assert_eq!(
            hint.text,
            "Last time bar 5 was early. Let\u{2019}s check it in the full run."
        );
        assert_eq!(hint.bpm, 70.0);
        assert!(hint.metronome);
        assert_eq!(hint.subdivision, 1);

        let mut late = lesson();
        late.signed_movement_ms = Some(12.0);
        assert_eq!(
            followup_hint(&late, 2_000_000.0).unwrap().text,
            "Last time bar 5 was late. Let\u{2019}s check it in the full run."
        );
    }

    #[test]
    fn eighth_click_support_is_named() {
        let mut assisted = lesson();
        assisted.subdivision = 2;
        let hint = followup_hint(&assisted, 2_000_000.0).unwrap();
        assert_eq!(
            hint.text,
            "Last time bar 5 was early with the eighth-note click. Let\u{2019}s check it in the full run."
        );
        assert_eq!(hint.subdivision, 2);
    }

    #[test]
    fn held_only_with_eighth_click_offers_original_click() {
        let mut held = lesson();
        held.retest_status = Some("held".into());
        held.subdivision = 2;
        let hint = followup_hint(&held, 2_000_000.0).unwrap();
        assert_eq!(
            hint.text,
            "Last time you needed the eighth-note click at 70 BPM. Let\u{2019}s try the original click once."
        );
        assert_eq!(hint.subdivision, 1);

        held.subdivision = 1;
        assert!(
            followup_hint(&held, 2_000_000.0).is_none(),
            "a clean held check without extra support retires the reminder"
        );
    }

    #[test]
    fn fresh_clean_inconclusive_missing_bar_and_stale_lessons_make_no_claim() {
        let mut clean = lesson();
        clean.retest_status = None;
        assert!(followup_hint(&clean, 2_000_000.0).is_none());

        let mut inconclusive = lesson();
        inconclusive.retest_status = Some("inconclusive".into());
        assert!(followup_hint(&inconclusive, 2_000_000.0).is_none());

        let mut no_bar = lesson();
        no_bar.bar = None;
        assert!(followup_hint(&no_bar, 2_000_000.0).is_none());

        let base = lesson();
        assert!(followup_hint(&base, base.completed_at_ms).is_some());
        let last_fresh = base.completed_at_ms + FOLLOWUP_MAX_AGE_MS;
        assert!(followup_hint(&base, last_fresh).is_some());
        assert!(followup_hint(&base, last_fresh + 1.0).is_none());
        assert!(followup_hint(&base, base.completed_at_ms - 1.0).is_none());
    }

    #[test]
    fn other_errors_and_unconfirmed_direction_make_no_false_claim() {
        let mut other = lesson();
        other.retest_status = Some("other_errors".into());
        assert!(
            followup_hint(&other, 2_000_000.0).is_none(),
            "other notes errors must not claim the target was early or late"
        );

        let mut no_direction = lesson();
        no_direction.signed_movement_ms = None;
        let hint = followup_hint(&no_direction, 2_000_000.0).unwrap();
        assert_eq!(
            hint.text,
            "Last time bar 5 needed work. Let\u{2019}s check it in the full run."
        );
        assert!(!hint.text.contains("early"));
        assert!(!hint.text.contains("late"));

        let mut sixteenth = lesson();
        sixteenth.retest_status = Some("held".into());
        sixteenth.subdivision = 4;
        let hint = followup_hint(&sixteenth, 2_000_000.0).unwrap();
        assert_eq!(
            hint.text,
            "Last time you needed the sixteenth-note click at 70 BPM. Let\u{2019}s try the original click once."
        );
    }

    #[test]
    fn parse_reads_compact_contract_and_rejects_malformed_json() {
        let json = serde_json::json!({
            "completed_at_ms": 1_000_000.0,
            "tempo": { "target_bpm": 70.0, "actual_bpm": 70.0 },
            "target": { "bar": 4, "beat": 3.0, "voice": "snare" },
            "focus": null,
            "support": { "metronome": true, "subdivision": 2 },
            "evidence": { "signed_movement_ms": 20.0 },
            "retest": { "status": "target_unresolved", "signed_movement_ms": -18.0 }
        });
        let parsed = parse_lesson(&json.to_string()).unwrap();
        assert_eq!(parsed.bar, Some(4));
        assert_eq!(parsed.signed_movement_ms, Some(-18.0));
        let hint = followup_hint(&parsed, 2_000_000.0).unwrap();
        assert!(
            hint.text
                .contains("bar 5 was early with the eighth-note click")
        );
        let mut without_retest_direction = json.clone();
        without_retest_direction["retest"]["signed_movement_ms"] = serde_json::Value::Null;
        let parsed = parse_lesson(&without_retest_direction.to_string()).unwrap();
        assert_eq!(parsed.signed_movement_ms, None);
        assert!(
            !followup_hint(&parsed, 2_000_000.0)
                .unwrap()
                .text
                .contains("early"),
            "whole-run evidence offset is not target direction evidence"
        );
        assert!(parse_lesson("not json").is_none());
        assert!(parse_lesson("{}").is_none());
    }
}
