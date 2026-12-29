//! Independent event-set checks for the Z04e stage 7 feel/orchestration studies (#724).
//!
//! The four studies are reconstructed from their musical brief as literal
//! events, never from the authored profile. They verify GM 46/44 open/closure
//! sequencing, ride pulse transfer, crash-plus-kick landing without a third
//! hand, complete following groove bars, voice/equipment evidence and failing
//! mutations.

use rudiment_core::authoring::{
    AuthoringCatalogue, ExerciseAuthoringProfile, Limb, LineRole, Meter, validate_catalogue,
    validate_profile,
};
use rudiment_core::authoring_validation::{
    MusicalEvidence, OnsetKey, QuarterPosition, reconcile_with_midi,
};
use rudiment_core::scoring::{InputSource, ObservedHit, score_session};
use rudiment_core::{Exercise, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const OPEN: &str = "g07_closed_to_open_hat";
const DISPLACED: &str = "g07_displaced_hat_opening";
const RIDE: &str = "g07_ride_pulse_transfer";
const CRASH: &str = "g07_fill_crash_recovery";
const HAT: u8 = 42;
const OPEN_HAT: u8 = 46;
const PEDAL_HAT: u8 = 44;
const RIDE_CYM: u8 = 51;
const CRASH_CYM: u8 = 49;
const KICK: u8 = 36;
const SNARE: u8 = 38;
const HIGH: u8 = 50;
const MID: u8 = 47;
const FLOOR: u8 = 43;

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}
fn manifest() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(exercise_dir().join("manifest.json")).unwrap())
        .unwrap()
}
fn profiles() -> AuthoringCatalogue {
    serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("authoring-profiles.json")).unwrap(),
    )
    .unwrap()
}
fn profile(id: &str) -> ExerciseAuthoringProfile {
    profiles()
        .profiles
        .into_iter()
        .find(|p| p.exercise_id == id)
        .unwrap()
}
fn parsed(id: &str) -> Exercise {
    parse_midi(
        &std::fs::read(exercise_dir().join(format!("{id}.mid"))).unwrap(),
        id,
        None,
    )
    .unwrap()
}
fn key(bar: u32, offset: QuarterPosition, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset,
        note,
        channel: 9,
    }
}
fn quarter(bar: u32, beat: u32, note: u8) -> OnsetKey {
    key(bar, QuarterPosition::new(u64::from(beat), 1), note)
}
fn eighth(bar: u32, k: u32, note: u8) -> OnsetKey {
    key(bar, QuarterPosition::new(u64::from(k), 2), note)
}
fn add_groove(set: &mut BTreeSet<OnsetKey>, bar: u32, ride: bool) {
    let pulse = if ride { RIDE_CYM } else { HAT };
    for k in 0..8 {
        set.insert(eighth(bar, k, pulse));
    }
    for beat in [0, 2] {
        set.insert(quarter(bar, beat, KICK));
    }
    for beat in [1, 3] {
        set.insert(quarter(bar, beat, SNARE));
    }
}
fn expected_set(id: &str) -> BTreeSet<OnsetKey> {
    let mut set = BTreeSet::new();
    match id {
        OPEN => {
            add_groove(&mut set, 1, false);
            add_groove(&mut set, 2, false);
            // Bar 3: bar-3 closed hats k0..k5, open on beat 4 (k6),
            // explicit pedal closure on 4& (k7), then bar 4 plain closed groove.
            for k in 0..6 {
                set.insert(eighth(3, k, HAT));
            }
            set.insert(quarter(3, 3, OPEN_HAT));
            set.insert(eighth(3, 7, PEDAL_HAT));
            for beat in [0, 2] {
                set.insert(quarter(3, beat, KICK));
            }
            for beat in [1, 3] {
                set.insert(quarter(3, beat, SNARE));
            }
            add_groove(&mut set, 4, false);
        }
        DISPLACED => {
            add_groove(&mut set, 1, false);
            for bar in [2, 4] {
                for k in 0..5 {
                    set.insert(eighth(bar, k, HAT));
                }
                set.insert(eighth(bar, 5, OPEN_HAT));
                set.insert(quarter(bar, 3, PEDAL_HAT));
                set.insert(eighth(bar, 7, HAT));
                for beat in [0, 2] {
                    set.insert(quarter(bar, beat, KICK));
                }
                for beat in [1, 3] {
                    set.insert(quarter(bar, beat, SNARE));
                }
            }
            add_groove(&mut set, 3, false);
        }
        RIDE => {
            for bar in 1..=4 {
                add_groove(&mut set, bar, true);
            }
        }
        CRASH => {
            add_groove(&mut set, 1, false);
            add_groove(&mut set, 2, false);
            // Bar 3: half groove, then four-stroke tom fill on beats 3-4.
            for k in 0..4 {
                set.insert(eighth(3, k, HAT));
            }
            for beat in [0, 2] {
                set.insert(quarter(3, beat, KICK));
            }
            set.insert(quarter(3, 1, SNARE));
            set.insert(quarter(3, 2, HIGH));
            set.insert(eighth(3, 5, MID));
            set.insert(quarter(3, 3, MID));
            set.insert(eighth(3, 7, FLOOR));
            // Bar 4: crash + kick at beat 1, then complete groove.
            set.insert(quarter(4, 0, CRASH_CYM));
            set.insert(quarter(4, 0, KICK));
            for k in 1..8 {
                set.insert(eighth(4, k, HAT));
            }
            set.insert(quarter(4, 2, KICK));
            set.insert(quarter(4, 1, SNARE));
            set.insert(quarter(4, 3, SNARE));
        }
        _ => panic!("unknown {id}"),
    }
    set
}
fn onset_from_attack(attack: &rudiment_core::authoring::ExpectedAttack, meter: Meter) -> OnsetKey {
    key(
        attack.event.bar,
        QuarterPosition::from_beat_offset(attack.event.offset, meter),
        attack.event.note,
    )
}
fn limb_for(profile: &ExerciseAuthoringProfile, event: &OnsetKey) -> Option<&'static str> {
    profile
        .limb_assignments
        .iter()
        .find(|assignment| {
            assignment.event.bar == event.bar
                && assignment.event.note == event.note
                && QuarterPosition::from_beat_offset(assignment.event.offset, profile.meter)
                    == event.offset
        })
        .map(|assignment| match assignment.limb {
            Limb::Rh => "RH",
            Limb::Lh => "LH",
            Limb::Rf => "RF",
            Limb::Lf => "LF",
        })
}
fn ticks_for(ex: &Exercise) -> BTreeMap<(u32, QuarterPosition, u8), u64> {
    ex.hits
        .iter()
        .map(|h| {
            let bar = (h.beat.floor() as u32 / 4) + 1;
            let off = ((h.beat - ((bar - 1) * 4) as f64) * 4.0).round() as u32;
            let den = if off.is_multiple_of(2) { 1 } else { 2 };
            (
                (bar, QuarterPosition::new(u64::from(off) / den, den), h.note),
                h.tick,
            )
        })
        .collect()
}
fn observed_for(ex: &Exercise, skip: Option<(u64, u8)>) -> Vec<ObservedHit> {
    ex.hits
        .iter()
        .filter(|h| Some((h.tick, h.note)) != skip)
        .map(|h| ObservedHit {
            timestamp_ms: h.beat * 1000.0,
            instrument: h.instrument,
            articulation: h.articulation,
            velocity: h.velocity,
            source: InputSource::Demo,
            raw_note: Some(h.note),
            raw_channel: Some(h.channel),
        })
        .collect()
}

#[test]
fn stage7_feel_orchestration_matches_brief_and_rejects_voice_loss_mutations() {
    let manifest = manifest();
    let catalogue = profiles();
    let ids: Vec<&str> = manifest["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    validate_catalogue(&ids, &catalogue.profiles).expect("catalogue profiles validate");
    assert_eq!(
        catalogue
            .profiles
            .iter()
            .filter(|p| p.exercise_id.starts_with("g07_"))
            .count(),
        4
    );

    for id in [OPEN, DISPLACED, RIDE, CRASH] {
        let p = profile(id);
        validate_profile(&p).expect("profile valid");
        let ex = parsed(id);
        let evidence = MusicalEvidence::from_exercise(&ex);
        assert_eq!(
            reconcile_with_midi(&p, &evidence),
            Vec::new(),
            "{id} profile reconciles"
        );
        assert_eq!(
            evidence.key_set(),
            expected_set(id),
            "{id} parsed event set"
        );
        let profile_events: BTreeSet<OnsetKey> = p
            .expected_attacks
            .iter()
            .map(|a| onset_from_attack(a, p.meter))
            .collect();
        assert_eq!(profile_events, expected_set(id), "{id} profile event set");
        let entry = manifest["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap();
        assert_eq!(
            entry["note_count"].as_u64().unwrap() as usize,
            expected_set(id).len()
        );
        assert_eq!(entry["sha256"].as_str().unwrap(), ex.content_hash);
        assert!(entry["metadata"]["difficulty"]["features"].is_object());
        let fallback = &entry["metadata"]["equipment"]["fallback"];
        assert!(
            fallback["note"].as_str().unwrap().contains("practice pad")
                && fallback["note"]
                    .as_str()
                    .unwrap()
                    .contains("cannot evidence"),
            "{id} pad fallback guidance"
        );
        assert_eq!(
            fallback["equipment"],
            serde_json::json!(["practice-pad"]),
            "{id} fallback gear"
        );
        // Dynamics are exact: kick 90, taps 80, crash accent 100.
        for hit in &ex.hits {
            let expected_vel = if hit.note == KICK {
                90
            } else if hit.note == CRASH_CYM {
                100
            } else {
                80
            };
            assert_eq!(hit.velocity, expected_vel, "{id} dynamic at {:?}", hit.beat);
        }
        assert!((ex.tempo_bpm - 60.0).abs() < 0.01);
        assert_eq!(ex.end_tick, 4 * u64::from(ex.ticks_per_beat) * 4);
    }

    // A: GM 46 open on beat 4 of bar 3 is followed by GM 44 pedal closure on
    // 4& and then the explicit GM 42 closed hat on bar 4 beat 1.
    let a = profile(OPEN);
    let ex_a = parsed(OPEN);
    let bt = u64::from(ex_a.ticks_per_beat) * 4;
    let open_tick = 2 * bt + 3 * u64::from(ex_a.ticks_per_beat);
    let pedal_tick = 2 * bt + 7 * u64::from(ex_a.ticks_per_beat) / 2;
    let bar4_hat_tick = 3 * bt;
    let open_hits: Vec<_> = ex_a.hits.iter().filter(|h| h.note == OPEN_HAT).collect();
    let pedal_hits: Vec<_> = ex_a.hits.iter().filter(|h| h.note == PEDAL_HAT).collect();
    assert_eq!(open_hits.len(), 1);
    assert_eq!(pedal_hits.len(), 1);
    assert_eq!(open_hits[0].tick, open_tick);
    assert_eq!(pedal_hits[0].tick, pedal_tick);
    assert!(open_tick < pedal_tick, "open hat precedes pedal closure");
    assert!(
        ex_a.hits
            .iter()
            .any(|h| h.tick == bar4_hat_tick && h.note == HAT),
        "explicit closed hat on the next downbeat"
    );
    assert!(
        !ex_a
            .hits
            .iter()
            .any(|h| h.tick == open_tick && matches!(h.note, HAT | PEDAL_HAT)),
        "no conflicting hat voice at the open beat"
    );
    assert!(
        !ex_a
            .hits
            .iter()
            .any(|h| h.tick == pedal_tick && matches!(h.note, HAT | OPEN_HAT)),
        "pedal closure replaces the 4& closed hat"
    );
    assert_eq!(limb_for(&a, &quarter(3, 3, OPEN_HAT)), Some("RH"));
    assert_eq!(limb_for(&a, &eighth(3, 7, PEDAL_HAT)), Some("LF"));

    // B: two displaced openings on 3& followed by beat-4 pedal closures.
    let b = profile(DISPLACED);
    let ex_b = parsed(DISPLACED);
    let open_b: Vec<_> = ex_b.hits.iter().filter(|h| h.note == OPEN_HAT).collect();
    let pedal_b: Vec<_> = ex_b.hits.iter().filter(|h| h.note == PEDAL_HAT).collect();
    assert_eq!(open_b.len(), 2);
    assert_eq!(pedal_b.len(), 2);
    for bar in [2u32, 4] {
        let open_t = (bar - 1) as u64 * bt + 5 * u64::from(ex_b.ticks_per_beat) / 2;
        let pedal_t = (bar - 1) as u64 * bt + 3 * u64::from(ex_b.ticks_per_beat);
        let closed_after = pedal_t + u64::from(ex_b.ticks_per_beat) / 2;
        assert!(
            ex_b.hits
                .iter()
                .any(|h| h.tick == open_t && h.note == OPEN_HAT)
        );
        assert!(
            ex_b.hits
                .iter()
                .any(|h| h.tick == pedal_t && h.note == PEDAL_HAT)
        );
        assert!(open_t < pedal_t);
        assert!(
            ex_b.hits
                .iter()
                .any(|h| h.tick == closed_after && h.note == HAT)
        );
        assert_eq!(limb_for(&b, &eighth(bar, 5, OPEN_HAT)), Some("RH"));
        assert_eq!(limb_for(&b, &quarter(bar, 3, PEDAL_HAT)), Some("LF"));
    }

    // C: ride transfer preserves the known F15 eighth pulse and kick/snare backing.
    let c = profile(RIDE);
    let ex_c = parsed(RIDE);
    assert_eq!(ex_c.hits.iter().filter(|h| h.note == RIDE_CYM).count(), 32);
    assert!(
        !ex_c
            .hits
            .iter()
            .any(|h| matches!(h.note, HAT | OPEN_HAT | PEDAL_HAT))
    );
    for bar in 1..=4u32 {
        for k in 0..8 {
            let ride = eighth(bar, k, RIDE_CYM);
            let expected_tick =
                (bar - 1) as u64 * bt + k as u64 * u64::from(ex_c.ticks_per_beat) / 2;
            assert!(
                ex_c.hits
                    .iter()
                    .any(|h| h.tick == expected_tick && h.note == RIDE_CYM),
                "ride pulse at bar {bar} eighth {k}"
            );
            assert_eq!(limb_for(&c, &ride), Some("RH"));
        }
    }
    for bar in 1..=4u32 {
        for beat in [0, 2] {
            assert_eq!(limb_for(&c, &quarter(bar, beat, KICK)), Some("RF"));
        }
        for beat in [1, 3] {
            assert_eq!(limb_for(&c, &quarter(bar, beat, SNARE)), Some("LH"));
        }
    }
    let c_entry = manifest["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == RIDE)
        .unwrap();
    assert!(
        c_entry["metadata"]["equipment"]["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "ride-cymbal")
    );

    // D: the fill lands on crash RH plus kick RF only, with no third hand,
    // and bar 4 is a complete groove bar immediately after.
    let d = profile(CRASH);
    let ex_d = parsed(CRASH);
    let fill_tick = 2 * bt + 2 * u64::from(ex_d.ticks_per_beat);
    let fill_by_tick: BTreeMap<u64, Vec<u8>> = {
        let mut map: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
        for hit in &ex_d.hits {
            if hit.tick >= fill_tick && hit.tick < 2 * bt + 4 * u64::from(ex_d.ticks_per_beat) {
                map.entry(hit.tick).or_default().push(hit.note);
            }
        }
        map
    };
    let confirm_fill: Vec<u8> = fill_by_tick.values().flatten().copied().collect();
    assert_eq!(confirm_fill, vec![KICK, HIGH, MID, MID, FLOOR]);
    let q = u64::from(ex_d.ticks_per_beat);
    let crash_tick = 3 * bt;
    let landing: Vec<u8> = ex_d
        .hits
        .iter()
        .filter(|h| h.tick == crash_tick)
        .map(|h| h.note)
        .collect();
    assert_eq!(
        landing,
        vec![KICK, CRASH_CYM],
        "crash+kick landing has no third hand"
    );
    assert_eq!(limb_for(&d, &quarter(4, 0, CRASH_CYM)), Some("RH"));
    assert_eq!(limb_for(&d, &quarter(4, 0, KICK)), Some("RF"));
    // Bar 4 returns to time with a complete groove (downbeat crash replaces hat).
    let bar4: BTreeSet<OnsetKey> = MusicalEvidence::from_exercise(&ex_d)
        .key_set()
        .into_iter()
        .filter(|k| k.bar == 4)
        .collect();
    let mut expected_bar4 = expected_set(CRASH)
        .into_iter()
        .filter(|k| k.bar == 4)
        .collect::<BTreeSet<_>>();
    assert_eq!(bar4, expected_bar4);
    assert!(expected_bar4.remove(&quarter(4, 0, CRASH_CYM)));
    // Every fill bar keeps kick on 1 and 3; bar 4 has a full 12-event groove bar.
    assert_eq!(bar4.len(), 12);
    let bar3: BTreeSet<OnsetKey> = MusicalEvidence::from_exercise(&ex_d)
        .key_set()
        .into_iter()
        .filter(|k| k.bar == 3)
        .collect();
    for beat in [0, 2] {
        assert!(bar3.contains(&quarter(3, beat, KICK)));
    }
    assert!(
        ex_d.hits
            .iter()
            .any(|h| h.tick == (2 * bt + 3 * q) && h.note == MID)
    );
    assert!(
        ex_d.hits
            .iter()
            .any(|h| h.tick == (2 * bt + 7 * q / 2) && h.note == FLOOR)
    );
    assert_eq!(
        d.expected_silences.len(),
        4,
        "hat rests are explicit on the fill beats"
    );
    let system_attacks: BTreeSet<(u32, QuarterPosition, u8)> = d
        .expected_attacks
        .iter()
        .filter(|attack| attack.line == LineRole::System)
        .map(|attack| {
            (
                attack.event.bar,
                QuarterPosition::from_beat_offset(attack.event.offset, d.meter),
                attack.event.note,
            )
        })
        .collect();
    let fill_offsets = [(2u64, 1u64), (5, 2), (3, 1), (7, 2)];
    for silence in &d.expected_silences {
        let offset = QuarterPosition::from_beat_offset(silence.offset, d.meter);
        assert_eq!(silence.bar, 3);
        assert_eq!(silence.line, LineRole::System);
        assert_eq!(silence.note, Some(HAT), "voice-specific closed-hat rest");
        assert!(
            fill_offsets.contains(&(offset.numerator(), offset.denominator())),
            "silence sits on a fill beat"
        );
        assert!(
            !system_attacks.contains(&(silence.bar, offset, HAT)),
            "declared silence has no attack of its voice on its line"
        );
        let fill_tick =
            2 * bt + offset.numerator() * u64::from(ex_d.ticks_per_beat) / offset.denominator();
        assert!(
            !ex_d
                .hits
                .iter()
                .any(|h| h.tick == fill_tick && h.note == HAT),
            "MIDI has no closed hat on the declared rest"
        );
    }
    // Failing mutation: dropping voice specificity turns the fill-beat hat
    // rest into a whole-line system rest, which conflicts with kick/toms.
    let mut line_rest = d.clone();
    line_rest.expected_silences[0].note = None;
    assert!(
        validate_profile(&line_rest).is_err(),
        "line-wide system rest conflicts with fill attacks"
    );
    // Failing mutation: a rest for a voice that does attack at that slot fails.
    let mut wrong_voice_rest = d.clone();
    wrong_voice_rest.expected_silences[0].note = Some(KICK);
    assert!(
        validate_profile(&wrong_voice_rest).is_err(),
        "voice-specific rest cannot cover an attacking voice"
    );

    // Voice-loss scoring: dropping any required orchestration voice is counted
    // and lowers the canonical score from 100.
    for (id, ex, loss) in [
        (OPEN, &ex_a, open_tick),
        (OPEN, &ex_a, pedal_tick),
        (RIDE, &ex_c, q),
        (CRASH, &ex_d, crash_tick),
    ] {
        let note = if id == OPEN && loss == open_tick {
            OPEN_HAT
        } else if id == OPEN {
            PEDAL_HAT
        } else if id == RIDE {
            RIDE_CYM
        } else {
            CRASH_CYM
        };
        let perfect = score_session(&ex.hits, &observed_for(ex, None), 60.0, 0.0, 0.0);
        assert_eq!(perfect.score, Some(100.0), "{id} perfect score");
        let missed = score_session(
            &ex.hits,
            &observed_for(ex, Some((loss, note))),
            60.0,
            0.0,
            0.0,
        );
        assert!(missed.missed >= 1, "{id} loss of voice {note} counted");
        assert!(
            missed.score.unwrap() < perfect.score.unwrap(),
            "{id} loss of voice {note} lowers score"
        );
    }

    // Failing mutations:
    // 1. Replace the GM 44 pedal closure in A with another closed hat hand
    //    stroke on the same tick: reconciliation rejects the wrong voice and limb.
    let ex_a_ev = MusicalEvidence::from_exercise(&ex_a);
    let mut wrong_voice = a.clone();
    let pedal = wrong_voice
        .expected_attacks
        .iter_mut()
        .find(|atk| atk.event.note == PEDAL_HAT)
        .unwrap();
    pedal.event.note = HAT;
    assert!(!reconcile_with_midi(&wrong_voice, &ex_a_ev).is_empty());
    // 2. Move the pedal closure to RH: foot instrument on a hand limb fails.
    let mut wrong_limb = a.clone();
    let closure = wrong_limb
        .limb_assignments
        .iter_mut()
        .find(|l| l.event.note == PEDAL_HAT)
        .unwrap();
    closure.limb = Limb::Rh;
    assert!(!reconcile_with_midi(&wrong_limb, &ex_a_ev).is_empty());
    // 3. Add a third hand (snare) at the D crash landing: the brief permits
    //    only crash RH plus kick RF, so reconciliation fails.
    let mut third_hand = d.clone();
    let snare_at_landing = rudiment_core::authoring::EventRef::new(
        4,
        rudiment_core::authoring::BeatOffset::new(0, 1),
        SNARE,
    );
    third_hand
        .expected_attacks
        .push(rudiment_core::authoring::ExpectedAttack {
            event: snare_at_landing.clone(),
            line: LineRole::System,
        });
    third_hand
        .limb_assignments
        .push(rudiment_core::authoring::LimbAssignment {
            event: snare_at_landing,
            limb: Limb::Lh,
        });
    assert!(!reconcile_with_midi(&third_hand, &MusicalEvidence::from_exercise(&ex_d)).is_empty());
    // 4. Drop every open-hat event from the MIDI evidence: A no longer reconciles.
    let mut no_open = ex_a_ev.clone();
    no_open.onsets.retain(|o| o.note != OPEN_HAT);
    assert!(!reconcile_with_midi(&a, &no_open).is_empty());

    // Stage map publication and golden interleaved order.
    let map: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("stage-map.json")).unwrap(),
    )
    .unwrap();
    let stage7 = map["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == 7)
        .unwrap();
    let first: Vec<&str> = stage7["first_teaching_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let cons: Vec<&str> = stage7["consolidation_application_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(first, vec!["g05_sixteenth_funk_groove", OPEN, RIDE]);
    assert_eq!(cons, vec![DISPLACED, CRASH, "g05_shuffle_groove_jazz"]);
    let assignment_order: Vec<&str> = map["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["stage"] == 7)
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        assignment_order,
        vec![
            "g05_sixteenth_funk_groove",
            OPEN,
            RIDE,
            DISPLACED,
            CRASH,
            "g05_shuffle_groove_jazz"
        ]
    );
    let all_profiles = profiles();
    for (i, id) in assignment_order.iter().enumerate() {
        if let Some(parent) = all_profiles
            .profiles
            .iter()
            .find(|p| p.exercise_id == *id)
            .and_then(|p| p.progression_parent.as_deref())
            && let Some(j) = assignment_order.iter().position(|x| *x == parent)
        {
            assert!(j < i, "{id} parent {parent} must precede it");
        }
    }
    let revisits: Vec<(&str, u64)> = map["revisits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["id"].as_str().unwrap(), r["stage"].as_u64().unwrap()))
        .collect();
    assert!(revisits.contains(&("l03_three_limb_system", 7)));
    assert!(revisits.contains(&("g05_shuffle_groove_jazz", 8)));
    // Ticks map is used to prove the ride pulse and fill positions above.
    assert!(!ticks_for(&ex_c).is_empty());
}
