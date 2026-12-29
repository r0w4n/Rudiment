//! Independent event-set checks for the Z05c stage 9 comping studies (#727).
//!
//! The four studies are reconstructed from their musical brief as literal
//! 4/4 triplet-grid events, never from the authored profile. They verify
//! displaced snare responses, longer silences, transfer to kick, complementary
//! snare/kick phrases, fixed ride/pedal time across phrase boundaries,
//! feasible simultaneous limbs, per-reader attacks and rests, backing-line
//! mutations and a wrong-voice scoring fixture.

use rudiment_core::authoring::{
    AuthoringCatalogue, ExerciseAuthoringProfile, ExpectedAttack, Limb, LineRole, Meter,
    validate_catalogue, validate_profile,
};
use rudiment_core::authoring_validation::{
    MusicalEvidence, MusicalProfileError, OnsetKey, QuarterPosition, reconcile_with_midi,
};
use rudiment_core::scoring::{InputSource, ObservedHit, score_session};
use rudiment_core::{Exercise, ExpectedHit, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const SNARE_DISPLACED: &str = "s09_snare_displaced_responses";
const SNARE_SILENCE: &str = "s09_snare_long_silence_consolidation";
const KICK_TRANSFER: &str = "s09_kick_response_transfer";
const COMPLEMENTARY: &str = "s09_complementary_snare_kick_comping";
const RIDE_NOTE: u8 = 51;
const PEDAL_NOTE: u8 = 44;
const SNARE_NOTE: u8 = 38;
const KICK_NOTE: u8 = 36;
const PPQ: u64 = 480;
const BAR_TICKS: u64 = PPQ * 4;
const TRIPLET: u64 = PPQ / 3;

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}
fn manifest() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(exercise_dir().join("manifest.json")).unwrap())
        .unwrap()
}
fn stage_map() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(exercise_dir().join("stage-map.json")).unwrap())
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
fn key(bar: u32, q: u32, note: u8) -> OnsetKey {
    OnsetKey {
        bar,
        offset: QuarterPosition::new(u64::from(q), 3),
        note,
        channel: 9,
    }
}
fn tick(bar: u32, q: u32) -> u64 {
    u64::from(bar - 1) * BAR_TICKS + u64::from(q) * TRIPLET
}
fn std_ride() -> Vec<u32> {
    vec![0, 3, 5, 6, 9, 11]
}
fn changed_ride() -> Vec<u32> {
    vec![0, 2, 3, 6, 8, 9]
}
fn ride_bars() -> Vec<Vec<u32>> {
    vec![std_ride(), std_ride(), changed_ride(), changed_ride()]
}
fn snare_bars(id: &str) -> Vec<Vec<u32>> {
    match id {
        SNARE_DISPLACED | KICK_TRANSFER => {
            vec![vec![2, 5, 8], vec![1, 7, 11], vec![2, 6, 8], vec![0, 5, 10]]
        }
        SNARE_SILENCE => vec![vec![2], vec![8], vec![], vec![0, 6]],
        COMPLEMENTARY => vec![vec![2, 8], vec![1, 11], vec![2, 8], vec![0, 10]],
        _ => panic!("unknown {id}"),
    }
}
fn kick_bars(id: &str) -> Vec<Vec<u32>> {
    match id {
        SNARE_DISPLACED | SNARE_SILENCE => vec![vec![], vec![], vec![], vec![]],
        KICK_TRANSFER => snare_bars(SNARE_DISPLACED),
        COMPLEMENTARY => vec![vec![5], vec![7], vec![6], vec![5]],
        _ => panic!("unknown {id}"),
    }
}
fn pedal_positions() -> Vec<u32> {
    vec![3, 9]
}
fn expected_set(id: &str) -> BTreeSet<OnsetKey> {
    let mut set = BTreeSet::new();
    for bar in 1..=4u32 {
        for q in &ride_bars()[bar as usize - 1] {
            set.insert(key(bar, *q, RIDE_NOTE));
        }
        for q in pedal_positions() {
            set.insert(key(bar, q, PEDAL_NOTE));
        }
        for q in kick_bars(id)[bar as usize - 1].iter() {
            set.insert(key(bar, *q, KICK_NOTE));
        }
        if id != KICK_TRANSFER {
            for q in snare_bars(id)[bar as usize - 1].iter() {
                set.insert(key(bar, *q, SNARE_NOTE));
            }
        }
    }
    set
}
fn reader_positions(id: &str) -> Vec<u32> {
    snare_bars(id).into_iter().flatten().collect()
}
fn expected_silences(id: &str) -> BTreeSet<(u32, QuarterPosition)> {
    let positions = if id == KICK_TRANSFER {
        snare_bars(KICK_TRANSFER)
    } else {
        snare_bars(id)
    };
    let mut out = BTreeSet::new();
    for bar in 1..=4u32 {
        for q in 0..12u32 {
            if !positions[bar as usize - 1].contains(&q) {
                out.insert((bar, QuarterPosition::new(u64::from(q), 3)));
            }
        }
    }
    out
}
fn onset_from_attack(attack: &ExpectedAttack, meter: Meter) -> OnsetKey {
    OnsetKey {
        bar: attack.event.bar,
        offset: QuarterPosition::from_beat_offset(attack.event.offset, meter),
        note: attack.event.note,
        channel: 9,
    }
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
fn hit_at(ex: &Exercise, tick: u64, note: u8) -> Option<&ExpectedHit> {
    ex.hits.iter().find(|h| h.tick == tick && h.note == note)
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
fn stage9_comping_proves_fixed_time_reader_rests_and_wrong_voice_rejection() {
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
            .filter(|p| p.exercise_id.starts_with("s09_"))
            .count(),
        4
    );

    // Single primary demand per edge and explicit parent chain from the
    // separately prepared stage 8 ride/pedal time.
    let edges = [
        (SNARE_DISPLACED, "s08_swing_pedal_backbeat", "displacement"),
        (SNARE_SILENCE, SNARE_DISPLACED, "silence"),
        (KICK_TRANSFER, SNARE_SILENCE, "orchestration"),
        (COMPLEMENTARY, KICK_TRANSFER, "limb-relationship"),
    ];
    for (id, parent, primary) in edges {
        let p = profile(id);
        assert_eq!(p.progression_parent.as_deref(), Some(parent), "{id} parent");
        assert!(p.expected_parent_edit.is_some(), "{id} parent edit");
        assert_eq!(p.primary_dimension.as_str(), primary, "{id} primary demand");
        assert!(!p.fixed_dimensions.contains_key(&p.primary_dimension));
        assert_eq!(p.family_id, "comping-over-time");
        assert_eq!(
            p.meter,
            Meter {
                numerator: 4,
                denominator: 4
            }
        );
        assert_eq!(p.grid.subdivisions_per_beat, 3);
        validate_profile(&p).expect("profile valid");
    }
    let edits: BTreeSet<String> = [SNARE_DISPLACED, SNARE_SILENCE, KICK_TRANSFER, COMPLEMENTARY]
        .iter()
        .map(|id| {
            profile(id)
                .expected_parent_edit
                .unwrap()
                .summary
                .to_lowercase()
        })
        .collect();
    assert_eq!(edits.len(), 4, "distinct parent deltas");
    let manifest_entry = |id: &str| -> serde_json::Value {
        manifest["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap()
            .clone()
    };

    for id in [SNARE_DISPLACED, SNARE_SILENCE, KICK_TRANSFER, COMPLEMENTARY] {
        let p = profile(id);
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
        assert_eq!(ex.end_tick, 4 * BAR_TICKS);
        assert!((ex.tempo_bpm - 60.0).abs() < 0.01);
        let entry = manifest_entry(id);
        assert_eq!(entry["meter"], "4/4");
        assert_eq!(entry["bars"], 4);
        assert_eq!(
            entry["note_count"].as_u64().unwrap() as usize,
            expected_set(id).len()
        );
        assert_eq!(entry["sha256"].as_str().unwrap(), ex.content_hash);
        assert!(entry["metadata"]["difficulty"]["features"].is_object());
        let fallback = &entry["metadata"]["equipment"]["fallback"];
        assert!(fallback["note"].as_str().unwrap().contains("practice pad"));
        assert!(
            fallback["note"]
                .as_str()
                .unwrap()
                .contains("cannot evidence")
        );
        assert_eq!(fallback["equipment"], serde_json::json!(["practice-pad"]));

        // Exact ticks, dynamics and limbs for every hit; every hit lands on
        // the 12-position triplet grid.
        for hit in &ex.hits {
            assert_eq!((hit.tick % BAR_TICKS) % TRIPLET, 0, "{id} on triplet grid");
            let bar = (hit.tick / BAR_TICKS) as u32 + 1;
            let q = ((hit.tick % BAR_TICKS) / TRIPLET) as u32;
            assert!(expected_set(id).contains(&key(bar, q, hit.note)));
            let expected_vel = match hit.note {
                RIDE_NOTE | PEDAL_NOTE => 80,
                SNARE_NOTE | KICK_NOTE => 90,
                _ => panic!("unexpected note"),
            };
            assert_eq!(hit.velocity, expected_vel, "{id} dynamic bar {bar} q {q}");
            let expected_limb = match hit.note {
                RIDE_NOTE => "RH",
                PEDAL_NOTE => "LF",
                SNARE_NOTE => "LH",
                KICK_NOTE => "RF",
                _ => panic!("unexpected"),
            };
            assert_eq!(
                limb_for(&p, &key(bar, q, hit.note)),
                Some(expected_limb),
                "{id} limb at bar {bar} q {q}"
            );
        }

        // Declared reading silences equal every rest for the reader; no
        // silence contains a reader onset.
        let declared: BTreeSet<(u32, QuarterPosition)> = p
            .expected_silences
            .iter()
            .filter(|silence| silence.line == LineRole::Reading)
            .map(|silence| {
                (
                    silence.bar,
                    QuarterPosition::from_beat_offset(silence.offset, p.meter),
                )
            })
            .collect();
        assert_eq!(declared, expected_silences(id), "{id} declared silences");
        for (bar, position) in &declared {
            let q = (position.numerator() * 3 / position.denominator()) as u32;
            let reader_note = if id == KICK_TRANSFER {
                KICK_NOTE
            } else {
                SNARE_NOTE
            };
            assert!(hit_at(&ex, tick(*bar, q), reader_note).is_none());
        }

        // Each reader has at least one independent attack and at least one
        // deliberate rest while time continues. Readers: LH snare in
        // displaced, silence and complementary; RF kick in transfer and
        // complementary.
        let readers: Vec<(u8, &str)> = match id {
            KICK_TRANSFER => vec![(KICK_NOTE, "RF")],
            COMPLEMENTARY => vec![(SNARE_NOTE, "LH"), (KICK_NOTE, "RF")],
            _ => vec![(SNARE_NOTE, "LH")],
        };
        for (reader_note, limb) in readers {
            let attacks: Vec<&ExpectedHit> =
                ex.hits.iter().filter(|h| h.note == reader_note).collect();
            assert!(!attacks.is_empty(), "{id} reader {reader_note} has attacks");
            let rest_count = 4 * 12 - attacks.len();
            assert!(
                rest_count > 0,
                "{id} reader {reader_note} has deliberate rests"
            );
            for attack in &attacks {
                let bar = (attack.tick / BAR_TICKS) as u32 + 1;
                let q = ((attack.tick % BAR_TICKS) / TRIPLET) as u32;
                assert_eq!(limb_for(&p, &key(bar, q, reader_note)), Some(limb));
            }
            // Independent attack: at least one reader attack and at least one
            // reader rest both coincide with continuing ride/pedal time.
            let mut attack_with_time = 0usize;
            let mut rest_with_time = 0usize;
            for bar in 1..=4u32 {
                let reader_positions = if reader_note == SNARE_NOTE {
                    snare_bars(id)[bar as usize - 1].clone()
                } else if reader_note == KICK_NOTE {
                    kick_bars(id)[bar as usize - 1].clone()
                } else {
                    panic!("unknown reader")
                };
                for q in 0..12u32 {
                    let time_here = hit_at(&ex, tick(bar, q), RIDE_NOTE).is_some()
                        || hit_at(&ex, tick(bar, q), PEDAL_NOTE).is_some();
                    if !time_here {
                        continue;
                    }
                    if reader_positions.contains(&q) {
                        attack_with_time += 1;
                    } else {
                        rest_with_time += 1;
                    }
                }
            }
            assert!(
                attack_with_time >= 1,
                "{id} reader {reader_note} independent attack"
            );
            assert!(
                rest_with_time >= 1,
                "{id} reader {reader_note} independent rest"
            );
        }

        // Feasible simultaneous limb assignments: each tick uses distinct
        // limbs, at most four, never two voices on one limb.
        let mut by_tick: BTreeMap<u64, Vec<(u8, &'static str)>> = BTreeMap::new();
        for hit in &ex.hits {
            let bar = (hit.tick / BAR_TICKS) as u32 + 1;
            let q = ((hit.tick % BAR_TICKS) / TRIPLET) as u32;
            let limb = limb_for(&p, &key(bar, q, hit.note)).expect("limb resolves");
            by_tick.entry(hit.tick).or_default().push((hit.note, limb));
        }
        for (t, voices) in &by_tick {
            assert!(
                voices.len() <= 4,
                "{id} at most four simultaneous limbs at tick {t}"
            );
            let limbs: BTreeSet<&str> = voices.iter().map(|(_, limb)| *limb).collect();
            assert_eq!(limbs.len(), voices.len(), "{id} no shared limb at tick {t}");
        }
    }

    // Fixed time across the phrase boundaries: ride and pedal events are
    // identical in every study and identical to the stage 8 prepared parent.
    let parent = parsed("s08_swing_pedal_backbeat");
    let expected_time: Vec<(u64, u8, u8)> = parent
        .hits
        .iter()
        .filter(|h| h.note == RIDE_NOTE || h.note == PEDAL_NOTE)
        .map(|h| (h.tick, h.note, h.velocity))
        .collect();
    assert_eq!(expected_time.len(), 32);
    for id in [SNARE_DISPLACED, SNARE_SILENCE, KICK_TRANSFER, COMPLEMENTARY] {
        let ex = parsed(id);
        let time: Vec<(u64, u8, u8)> = ex
            .hits
            .iter()
            .filter(|h| h.note == RIDE_NOTE || h.note == PEDAL_NOTE)
            .map(|h| (h.tick, h.note, h.velocity))
            .collect();
        assert_eq!(
            time, expected_time,
            "{id} fixed ride/pedal time across phrase boundaries"
        );
        assert_eq!(ex.hits.iter().filter(|h| h.note == RIDE_NOTE).count(), 24);
        assert_eq!(ex.hits.iter().filter(|h| h.note == PEDAL_NOTE).count(), 8);
        for bar in 1..=4u32 {
            for q in pedal_positions() {
                assert!(hit_at(&ex, tick(bar, q), PEDAL_NOTE).is_some());
                assert_eq!(limb_for(&profile(id), &key(bar, q, PEDAL_NOTE)), Some("LF"));
            }
            for q in 0..12u32 {
                if !pedal_positions().contains(&q) {
                    assert!(hit_at(&ex, tick(bar, q), PEDAL_NOTE).is_none());
                }
            }
        }
    }

    // Study 2: longer silences, including a full silent snare bar 3, while
    // ride and pedal time continue.
    let ex_silence = parsed(SNARE_SILENCE);
    assert_eq!(
        ex_silence
            .hits
            .iter()
            .filter(|h| h.note == SNARE_NOTE)
            .count(),
        4
    );
    assert_eq!(reader_positions(SNARE_SILENCE), vec![2, 8, 0, 6]);
    let mut bar3_time_events = 0usize;
    for q in 0..12u32 {
        assert!(hit_at(&ex_silence, tick(3, q), SNARE_NOTE).is_none());
        if hit_at(&ex_silence, tick(3, q), RIDE_NOTE).is_some()
            || hit_at(&ex_silence, tick(3, q), PEDAL_NOTE).is_some()
        {
            bar3_time_events += 1;
        }
    }
    assert_eq!(
        bar3_time_events, 6,
        "bar 3 keeps six ride ticks (including two with pedal) while snare is silent"
    );
    assert!(
        hit_at(&ex_silence, tick(4, 0), SNARE_NOTE).is_some(),
        "returns on beat 1 in bar 4"
    );

    // Study 3: kick response positions equal the known snare response pattern
    // and are distinct from the pedal positions on every bar.
    let ex_kick = parsed(KICK_TRANSFER);
    assert_eq!(
        reader_positions(SNARE_DISPLACED),
        reader_positions(KICK_TRANSFER)
    );
    assert_eq!(
        ex_kick.hits.iter().filter(|h| h.note == KICK_NOTE).count(),
        12
    );
    assert_eq!(
        ex_kick.hits.iter().filter(|h| h.note == SNARE_NOTE).count(),
        0
    );
    for bar in 1..=4u32 {
        for q in &kick_bars(KICK_TRANSFER)[bar as usize - 1] {
            assert!(
                !pedal_positions().contains(q),
                "kick distinct from pedal position"
            );
            assert!(!snare_bars(SNARE_DISPLACED)[bar as usize - 1].is_empty());
            assert_eq!(
                limb_for(&profile(KICK_TRANSFER), &key(bar, *q, KICK_NOTE)),
                Some("RF")
            );
        }
    }

    // Study 4: complementary snare and kick phrases, no shared positions,
    // both readers off pedal positions, four limbs integrated.
    let ex_comp = parsed(COMPLEMENTARY);
    let p_comp = profile(COMPLEMENTARY);
    assert_eq!(
        ex_comp.hits.iter().filter(|h| h.note == SNARE_NOTE).count(),
        8
    );
    assert_eq!(
        ex_comp.hits.iter().filter(|h| h.note == KICK_NOTE).count(),
        4
    );
    for bar in 1..=4u32 {
        let snare = &snare_bars(COMPLEMENTARY)[bar as usize - 1];
        let kick = &kick_bars(COMPLEMENTARY)[bar as usize - 1];
        assert!(
            snare.iter().all(|q| !kick.contains(q)),
            "no snare/kick overlap bar {bar}"
        );
        assert!(
            snare
                .iter()
                .chain(kick.iter())
                .all(|q| !pedal_positions().contains(q))
        );
        assert!(
            snare.iter().all(|q| *q != 3 && *q != 9),
            "snare off backbeat quarters"
        );
        for q in kick {
            assert_eq!(limb_for(&p_comp, &key(bar, *q, KICK_NOTE)), Some("RF"));
            assert!(hit_at(&ex_comp, tick(bar, *q), KICK_NOTE).is_some());
        }
        for q in snare {
            assert_eq!(limb_for(&p_comp, &key(bar, *q, SNARE_NOTE)), Some("LH"));
            assert!(hit_at(&ex_comp, tick(bar, *q), SNARE_NOTE).is_some());
        }
    }
    assert_eq!(
        p_comp
            .limb_assignments
            .iter()
            .map(|assignment| assignment.limb)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([Limb::Rh, Limb::Lh, Limb::Rf, Limb::Lf]),
        "integrated four-limb application"
    );

    // Backing-line mutations: a missing ride line is rejected as unexpected
    // real onsets, and a doubled ride line is rejected as duplicate expected
    // onsets / extra voices.
    let p_first = profile(SNARE_DISPLACED);
    let evidence_first = MusicalEvidence::from_exercise(&parsed(SNARE_DISPLACED));
    let mut missing_backing = p_first.clone();
    missing_backing
        .expected_attacks
        .retain(|attack| attack.event.note != RIDE_NOTE);
    missing_backing
        .reading_event_selector
        .events
        .retain(|event| event.note != RIDE_NOTE);
    missing_backing
        .limb_assignments
        .retain(|assignment| assignment.event.note != RIDE_NOTE);
    let errors = reconcile_with_midi(&missing_backing, &evidence_first);
    assert!(
        errors
            .iter()
            .any(|e| matches!(e, MusicalProfileError::UnexpectedOnset { .. })),
        "missing ride backing line leaves real ride onsets rejected: {errors:?}"
    );
    let mut doubled_backing = p_first.clone();
    let ride_attacks: Vec<ExpectedAttack> = p_first
        .expected_attacks
        .iter()
        .filter(|attack| attack.event.note == RIDE_NOTE)
        .cloned()
        .collect();
    doubled_backing.expected_attacks.extend(ride_attacks);
    let errors = reconcile_with_midi(&doubled_backing, &evidence_first);
    assert!(
        errors
            .iter()
            .any(|e| matches!(e, MusicalProfileError::DuplicateExpectedOnset { .. })),
        "doubled ride backing line is rejected: {errors:?}"
    );

    // Wrong-voice scoring fixture: canonical scoring counts a wrong voice and
    // a missing ride voice, lowering the score from 100.
    let perfect = score_session(&ex_comp.hits, &observed_for(&ex_comp, None), 60.0, 0.0, 0.0);
    assert_eq!(perfect.missed + perfect.wrong_instrument, 0);
    assert_eq!(perfect.score, Some(100.0));
    let missing_ride = score_session(
        &ex_comp.hits,
        &observed_for(&ex_comp, Some((tick(1, 0), RIDE_NOTE))),
        60.0,
        0.0,
        0.0,
    );
    assert!(missing_ride.missed >= 1, "missing backing ride is counted");
    assert!(missing_ride.score.unwrap() < 100.0);
    let snare_tick = tick(1, 2);
    let mut wrong_voice_obs = observed_for(&ex_comp, Some((snare_tick, SNARE_NOTE)));
    // Strike the ride instead of the expected snare at the sparse response.
    let ride = ex_comp.hits.iter().find(|h| h.note == RIDE_NOTE).unwrap();
    wrong_voice_obs.push(ObservedHit {
        timestamp_ms: (snare_tick as f64 / PPQ as f64) * 1000.0,
        instrument: ride.instrument,
        articulation: ride.articulation,
        velocity: 90,
        source: InputSource::Demo,
        raw_note: Some(RIDE_NOTE),
        raw_channel: Some(ride.channel),
    });
    let wrong_voice = score_session(&ex_comp.hits, &wrong_voice_obs, 60.0, 0.0, 0.0);
    assert!(
        wrong_voice.wrong_instrument >= 1,
        "wrong snare voice counted"
    );
    assert!(
        wrong_voice.missed >= 1,
        "expected snare not matched by ride"
    );
    assert!(wrong_voice.score.unwrap() < 100.0);

    // Equipment required per study and skill weights below focused thresholds
    // (groove and limb-independence stay below 20; no syncopation tag).
    for (id, required) in [
        (
            SNARE_DISPLACED,
            vec!["hi-hat", "hi-hat-pedal", "snare-drum", "ride-cymbal"],
        ),
        (
            SNARE_SILENCE,
            vec!["hi-hat", "hi-hat-pedal", "snare-drum", "ride-cymbal"],
        ),
        (
            KICK_TRANSFER,
            vec![
                "bass-drum",
                "bass-drum-pedal",
                "hi-hat",
                "hi-hat-pedal",
                "ride-cymbal",
            ],
        ),
        (
            COMPLEMENTARY,
            vec![
                "bass-drum",
                "bass-drum-pedal",
                "hi-hat",
                "hi-hat-pedal",
                "snare-drum",
                "ride-cymbal",
            ],
        ),
    ] {
        let entry = manifest_entry(id);
        let equip = &entry["metadata"]["equipment"];
        for gear in required {
            assert!(equip.to_string().contains(gear), "{id} registers {gear}");
        }
        for tag in entry["metadata"]["skill_tags"].as_array().unwrap() {
            let name = tag["tag"].as_str().unwrap();
            let weight = tag["weight"].as_u64().unwrap();
            assert!(weight < 20, "{id} {name} {weight} below focused threshold");
            assert_ne!(name, "syncopation");
        }
    }

    // Stage map: both outcomes covered, four primaries, integrated four-limb
    // study and explicit returns to reading and control tasks.
    let map = stage_map();
    let stage9 = map["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == 9)
        .unwrap();
    assert_eq!(stage9["unseen_evidence"], false);
    assert_eq!(stage9["missing_outcomes"], serde_json::json!([]));
    assert_eq!(
        stage9["first_teaching_ids"],
        serde_json::json!([SNARE_DISPLACED])
    );
    assert_eq!(
        stage9["consolidation_application_ids"],
        serde_json::json!([SNARE_SILENCE, KICK_TRANSFER, COMPLEMENTARY])
    );
    let outcomes: BTreeSet<&str> = stage9["observable_outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        outcomes,
        BTreeSet::from(["comping-chart", "coordination-song-form"])
    );
    for (id, outcome) in [
        (SNARE_DISPLACED, "comping-chart"),
        (SNARE_SILENCE, "comping-chart"),
        (KICK_TRANSFER, "comping-chart"),
        (COMPLEMENTARY, "coordination-song-form"),
    ] {
        let assignment = map["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .expect("stage 9 assignment");
        assert_eq!(assignment["stage"], 9);
        assert_eq!(assignment["disposition"], "primary");
        assert_eq!(assignment["outcome_key"], outcome);
        assert_eq!(assignment["family"], "comping-over-time");
        assert!(assignment["reason"].as_str().is_some_and(|r| !r.is_empty()));
        assert_ne!(
            profile(id).role,
            rudiment_core::authoring::LearningRole::Assessment
        );
    }
    for (key, id, word) in [
        (
            "stage-9-l04-reading-foot-return",
            "l04_reading_foot_transfer",
            "reading",
        ),
        (
            "stage-9-l04-pedal-control-return",
            "l04_pedal_foot_independence",
            "control",
        ),
    ] {
        let revisit = map["revisits"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["occurrence_key"] == key)
            .unwrap_or_else(|| panic!("missing revisit {key}"));
        assert_eq!(revisit["id"], id);
        assert_eq!(revisit["stage"], 9);
        assert_eq!(revisit["primary_stage"], 6);
        assert!(
            revisit["objective"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains(word)
        );
        assert!(!revisit["changed_demand"].as_str().unwrap().is_empty());
    }
    assert!(
        map["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["disposition"] == "held_out_probe"
                && a["id"].as_str().is_some_and(|id| id.starts_with("s09_")))
            .count()
            == 0,
        "no stage 9 assessment probe"
    );
}
