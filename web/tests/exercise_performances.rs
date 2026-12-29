//! Independent evidence checks for the Z05d stage 10 integrated performances (#728).
//!
//! The three 16-bar performances are reconstructed as literal event tables,
//! never from the authored profiles. Checks cover exact events, dynamics,
//! limbs, explicit reading rests, section boundaries, voice continuity,
//! dynamic contrast, landing/recovery, independent lines, bar-level comparison
//! with the nearest earlier tasks, a missed event near the end, and mutations
//! that must fail.

use rudiment_core::authoring::{
    AuthoringCatalogue, BeatOffset, ExerciseAuthoringProfile, Limb, LineRole, Meter,
    validate_catalogue, validate_profile,
};
use rudiment_core::authoring_validation::{
    MusicalEvidence, OnsetKey, QuarterPosition, reconcile_with_midi,
};
use rudiment_core::scoring::{InputSource, ObservedHit, score_session};
use rudiment_core::{Exercise, ExpectedHit, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const P1: &str = "p10_straight_dynamic_fill_landing";
const P2: &str = "p10_compound_phrase_reading";
const P3: &str = "p10_swing_comping_recovery";
const PARENT1: &str = "g07_fill_crash_recovery";
const PARENT2: &str = "c03_six_eight_kit_backing";
const PARENT3: &str = "s09_complementary_snare_kick_comping";
const RIDE: u8 = 51;
const HAT: u8 = 42;
const PEDAL: u8 = 44;
const SNARE: u8 = 38;
const KICK: u8 = 36;
const CRASH: u8 = 49;
const HIGH: u8 = 50;
const MID: u8 = 47;
const FLOOR: u8 = 43;
const PPQ: u64 = 480;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Ev {
    bar: u32,
    off: BeatOffset,
    note: u8,
    vel: u8,
    limb: &'static str,
    line: &'static str,
}

fn ev(
    bar: u32,
    num: u32,
    den: u32,
    note: u8,
    vel: u8,
    limb: &'static str,
    line: &'static str,
) -> Ev {
    Ev {
        bar,
        off: BeatOffset::new(num, den),
        note,
        vel,
        limb,
        line,
    }
}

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
fn catalogue() -> AuthoringCatalogue {
    serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("authoring-profiles.json")).unwrap(),
    )
    .unwrap()
}
fn profile(id: &str) -> ExerciseAuthoringProfile {
    catalogue()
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
fn manifest_entry(id: &str) -> serde_json::Value {
    manifest()["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap()
        .clone()
}

fn events(id: &str) -> Vec<Ev> {
    let mut out = Vec::new();
    match id {
        P1 => {
            let std_k = [0u32, 4];
            for bar in 1..=16u32 {
                let (hatv, kickv, snarev) = if bar <= 4 {
                    (80, 90, 80)
                } else if bar <= 8 {
                    (60, 75, 60)
                } else if bar <= 12 {
                    (95, 100, 95)
                } else {
                    (85, 95, 85)
                };
                if bar <= 12 {
                    for k in 0..8u32 {
                        if bar == 12 && k >= 4 {
                            continue;
                        }
                        out.push(ev(bar, k, 2, HAT, hatv, "RH", "system"));
                    }
                } else if bar == 13 {
                    out.push(ev(bar, 0, 1, CRASH, 100, "RH", "system"));
                    for k in 1..8u32 {
                        out.push(ev(bar, k, 2, RIDE, hatv, "RH", "system"));
                    }
                } else {
                    for k in 0..8u32 {
                        out.push(ev(bar, k, 2, RIDE, hatv, "RH", "system"));
                    }
                }
                for k in std_k {
                    out.push(ev(bar, k, 2, KICK, kickv, "RF", "system"));
                }
                if bar == 12 {
                    out.push(ev(bar, 2, 2, SNARE, 95, "LH", "reading"));
                    out.push(ev(bar, 4, 2, HIGH, 100, "RH", "system"));
                    out.push(ev(bar, 5, 2, MID, 100, "LH", "system"));
                    out.push(ev(bar, 6, 2, FLOOR, 100, "RH", "system"));
                    out.push(ev(bar, 7, 2, SNARE, 100, "LH", "reading"));
                } else {
                    for k in [2u32, 6] {
                        out.push(ev(bar, k, 2, SNARE, snarev, "LH", "reading"));
                    }
                }
            }
        }
        P2 => {
            let a = [
                vec![0u32, 1, 3],
                vec![0, 2, 4, 5],
                vec![0, 1, 3, 4],
                vec![0, 1, 2, 3, 4, 5],
            ];
            let b = [vec![2u32, 5], vec![2, 5], vec![2, 5], vec![2, 5]];
            let c = [
                vec![0u32, 2, 3],
                vec![0, 1, 3, 5],
                vec![0, 2, 4],
                vec![0, 1, 2, 3, 4, 5],
            ];
            for bar in 1..=16u32 {
                let (hatv, kickv, snarev, ride, pat) = if bar <= 4 {
                    (80, 90, 80, false, &a[(bar - 1) as usize])
                } else if bar <= 8 {
                    (60, 75, 60, false, &b[(bar - 5) as usize])
                } else if bar <= 12 {
                    (95, 100, 95, false, &c[(bar - 9) as usize])
                } else {
                    (85, 95, 88, true, &a[(bar - 13) as usize])
                };
                let time_note = if ride { RIDE } else { HAT };
                for p in 0..6u32 {
                    out.push(ev(bar, p, 1, time_note, hatv, "RH", "system"));
                }
                for p in [0u32, 3] {
                    out.push(ev(bar, p, 1, KICK, kickv, "RF", "system"));
                }
                for p in pat {
                    out.push(ev(bar, *p, 1, SNARE, snarev, "LH", "reading"));
                }
            }
        }
        P3 => {
            let std = [0u32, 3, 5, 6, 9, 11];
            let changed = [0u32, 2, 3, 6, 8, 9];
            let disp = [
                vec![2u32, 5, 8],
                vec![1, 7, 11],
                vec![2, 6, 8],
                vec![0, 5, 10],
            ];
            let comp_sn = [vec![2u32, 8], vec![1, 11], vec![2, 8], vec![0, 10]];
            let comp_k = [vec![5u32], vec![7], vec![6], vec![5]];
            for bar in 1..=16u32 {
                if bar <= 4 {
                    let (rv, pv, snv) = (80, 80, 90);
                    for q in std {
                        out.push(ev(bar, q, 3, RIDE, rv, "RH", "system"));
                    }
                    for q in [3u32, 9] {
                        out.push(ev(bar, q, 3, PEDAL, pv, "LF", "system"));
                    }
                    for q in &disp[(bar - 1) as usize] {
                        out.push(ev(bar, *q, 3, SNARE, snv, "LH", "reading"));
                    }
                } else if bar <= 8 {
                    let (rv, pv, kv) = (60, 60, 80);
                    for q in changed {
                        out.push(ev(bar, q, 3, RIDE, rv, "RH", "system"));
                    }
                    for q in [3u32, 9] {
                        out.push(ev(bar, q, 3, PEDAL, pv, "LF", "system"));
                    }
                    for q in &disp[(bar - 5) as usize] {
                        out.push(ev(bar, *q, 3, KICK, kv, "RF", "system"));
                    }
                } else if bar <= 12 {
                    let (rv, pv, cv) = (95, 95, 95);
                    for q in std {
                        out.push(ev(bar, q, 3, RIDE, rv, "RH", "system"));
                    }
                    for q in [3u32, 9] {
                        out.push(ev(bar, q, 3, PEDAL, pv, "LF", "system"));
                    }
                    for q in &comp_sn[(bar - 9) as usize] {
                        out.push(ev(bar, *q, 3, SNARE, cv, "LH", "reading"));
                    }
                    for q in &comp_k[(bar - 9) as usize] {
                        out.push(ev(bar, *q, 3, KICK, cv, "RF", "system"));
                    }
                } else {
                    let (rv, pv, snv) = (85, 85, 95);
                    if bar <= 14 {
                        for q in std {
                            out.push(ev(bar, q, 3, RIDE, rv, "RH", "system"));
                        }
                        for q in [3u32, 9] {
                            out.push(ev(bar, q, 3, PEDAL, pv, "LF", "system"));
                        }
                    } else if bar == 15 {
                        out.push(ev(bar, 0, 3, CRASH, 100, "RH", "system"));
                        for q in [3u32, 5, 6, 9, 11] {
                            out.push(ev(bar, q, 3, RIDE, rv, "RH", "system"));
                        }
                        for q in [3u32, 9] {
                            out.push(ev(bar, q, 3, PEDAL, pv, "LF", "system"));
                        }
                        for q in [2u32, 5, 8] {
                            out.push(ev(bar, q, 3, SNARE, snv, "LH", "reading"));
                        }
                    } else {
                        for q in std {
                            out.push(ev(bar, q, 3, RIDE, rv, "RH", "system"));
                        }
                        for q in [3u32, 9] {
                            out.push(ev(bar, q, 3, PEDAL, pv, "LF", "system"));
                        }
                        for q in [1u32, 7, 11] {
                            out.push(ev(bar, q, 3, SNARE, snv, "LH", "reading"));
                        }
                    }
                }
            }
        }
        _ => panic!("unknown performance {id}"),
    }
    out
}

fn meter(id: &str) -> Meter {
    if id == P2 {
        Meter {
            numerator: 6,
            denominator: 8,
        }
    } else {
        Meter {
            numerator: 4,
            denominator: 4,
        }
    }
}
fn grid(id: &str) -> u32 {
    if id == P2 {
        6
    } else if id == P1 {
        8
    } else {
        12
    }
}
fn bar_ticks(id: &str) -> u64 {
    if id == P2 { PPQ * 3 } else { PPQ * 4 }
}
fn tick_for(id: &str, e: &Ev) -> u64 {
    let beats_per_bar = if id == P2 { 6u64 } else { 4 };
    let beat_ticks = bar_ticks(id) / beats_per_bar;
    u64::from(e.bar - 1) * bar_ticks(id)
        + u64::from(e.off.numerator) * beat_ticks / u64::from(e.off.denominator)
}
fn onset(id: &str, e: &Ev) -> OnsetKey {
    OnsetKey {
        bar: e.bar,
        offset: QuarterPosition::from_beat_offset(e.off, meter(id)),
        note: e.note,
        channel: 9,
    }
}
fn expected_set(id: &str) -> BTreeSet<OnsetKey> {
    events(id).iter().map(|e| onset(id, e)).collect()
}
fn reading_rests(id: &str) -> BTreeSet<(u32, QuarterPosition)> {
    let evs = events(id);
    let meter = meter(id);
    let mut attacks = BTreeSet::new();
    for e in &evs {
        if e.line == "reading" {
            attacks.insert((e.bar, QuarterPosition::from_beat_offset(e.off, meter)));
        }
    }
    let mut out = BTreeSet::new();
    for bar in 1..=16u32 {
        for pos in 0..grid(id) {
            let off = if id == P2 {
                BeatOffset::new(pos, 1)
            } else if id == P1 {
                BeatOffset::new(pos, 2)
            } else {
                BeatOffset::new(pos, 3)
            };
            let q = QuarterPosition::from_beat_offset(off, meter);
            if !attacks.contains(&(bar, q)) {
                out.insert((bar, q));
            }
        }
    }
    out
}
fn limb_for(profile: &ExerciseAuthoringProfile, e: &Ev) -> Option<&'static str> {
    profile
        .limb_assignments
        .iter()
        .find(|a| {
            a.event.bar == e.bar
                && a.event.note == e.note
                && QuarterPosition::from_beat_offset(a.event.offset, profile.meter)
                    == QuarterPosition::from_beat_offset(e.off, profile.meter)
        })
        .map(|a| match a.limb {
            Limb::Rh => "RH",
            Limb::Lh => "LH",
            Limb::Rf => "RF",
            Limb::Lf => "LF",
        })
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
fn find(evs: &[Ev], bar: u32, pos: u32, den: u32, note: u8) -> &Ev {
    evs.iter()
        .find(|e| {
            e.bar == bar && e.off.numerator * den == pos * e.off.denominator && e.note == note
        })
        .unwrap_or_else(|| panic!("missing bar {bar} {pos}/{den} note {note}"))
}

#[test]
fn stage10_performances_are_integrated_multisection_forms_with_recovery_and_honest_scope() {
    let manifest = manifest();
    let catalogue = catalogue();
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
            .filter(|p| p.exercise_id.starts_with("p10_"))
            .count(),
        3
    );

    let metadata = [
        (P1, PARENT1, "dynamics", 4, 4, 16),
        (P2, PARENT2, "reading-variation", 6, 8, 16),
        (P3, PARENT3, "musical-application", 4, 4, 16),
    ];
    let mut edits = BTreeSet::new();
    for (id, parent, primary, num, den, bars) in metadata {
        let p = profile(id);
        assert_eq!(p.progression_parent.as_deref(), Some(parent), "{id} parent");
        assert_eq!(p.primary_dimension.as_str(), primary, "{id} primary demand");
        assert!(!p.fixed_dimensions.contains_key(&p.primary_dimension));
        assert_eq!(p.family_id, "integrated-performance");
        assert_eq!(format!("{:?}", p.pedagogical_method), "Groove");
        assert_eq!(
            p.meter,
            Meter {
                numerator: num,
                denominator: den
            }
        );
        assert_eq!(
            p.grid.subdivisions_per_beat,
            if id == P3 {
                3
            } else if id == P2 {
                1
            } else {
                2
            }
        );
        validate_profile(&p).expect("profile valid");
        let edit = p.expected_parent_edit.as_ref().unwrap();
        edits.insert(edit.summary.clone());
        assert!(!edit.invariants.is_empty());

        let ex = parsed(id);
        let evidence = MusicalEvidence::from_exercise(&ex);
        assert_eq!(
            reconcile_with_midi(&p, &evidence),
            Vec::new(),
            "{id} profile reconciles"
        );
        let evs = events(id);
        let expected = expected_set(id);
        assert_eq!(evidence.key_set(), expected, "{id} parsed event set");
        let profile_events: BTreeSet<OnsetKey> = p
            .expected_attacks
            .iter()
            .map(|a| OnsetKey {
                bar: a.event.bar,
                offset: QuarterPosition::from_beat_offset(a.event.offset, p.meter),
                note: a.event.note,
                channel: 9,
            })
            .collect();
        assert_eq!(profile_events, expected, "{id} profile event set");
        assert_eq!(ex.hits.len(), evs.len(), "{id} no extra hits");
        assert_eq!(ex.end_tick, 16 * bar_ticks(id));
        assert_eq!(bars, 16);
        assert!((ex.tempo_bpm - 60.0).abs() < 0.01);

        let entry = manifest_entry(id);
        assert_eq!(entry["meter"], format!("{num}/{den}"));
        assert_eq!(entry["bars"], 16);
        assert_eq!(
            entry["note_count"].as_u64().unwrap() as usize,
            expected.len()
        );
        assert_eq!(entry["sha256"].as_str().unwrap(), ex.content_hash);
        assert_eq!(entry["difficulty"], "Advanced");
        assert!(entry["metadata"]["difficulty"]["features"].is_object());
        assert_eq!(
            entry["metadata"]["prerequisites"],
            serde_json::json!([parent])
        );
        assert!(entry["provenance"].as_str().unwrap().contains("original"));
        assert_eq!(
            entry["metadata"]["equipment"]["fallback"]["equipment"],
            serde_json::json!(["practice-pad"])
        );
        assert!(
            entry["metadata"]["equipment"]["fallback"]["note"]
                .as_str()
                .unwrap()
                .contains("cannot evidence")
        );
        let tags: BTreeMap<String, u64> = entry["metadata"]["skill_tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                (
                    t["tag"].as_str().unwrap().to_string(),
                    t["weight"].as_u64().unwrap(),
                )
            })
            .collect();
        assert_eq!(tags.len(), 7, "{id} covers all seven skill areas");
        for (tag, weight) in &tags {
            assert!(
                *weight < 20,
                "{id} {tag} {weight} stays below focused threshold"
            );
        }

        // Exact ticks, dynamics, limbs and line assignments for every hit.
        for e in &evs {
            let tick = tick_for(id, e);
            let hit: &ExpectedHit = ex
                .hits
                .iter()
                .find(|h| h.tick == tick && h.note == e.note)
                .unwrap_or_else(|| {
                    panic!(
                        "{id} missing hit bar {} {} {} note {}",
                        e.bar, e.off.numerator, e.off.denominator, e.note
                    )
                });
            assert_eq!(
                hit.velocity, e.vel,
                "{id} velocity bar {} note {}",
                e.bar, e.note
            );
            assert_eq!(
                limb_for(&p, e),
                Some(e.limb),
                "{id} limb bar {} note {}",
                e.bar,
                e.note
            );
            assert_eq!(hit.channel, 9);
        }
        // No duplicate event keys or limb double-booking at the same tick.
        for e in &evs {
            assert_eq!(
                evs.iter().filter(|o| onset(id, o) == onset(id, e)).count(),
                1,
                "{id} unique key"
            );
        }
        let mut limbs_at_tick: BTreeMap<u64, BTreeSet<&str>> = BTreeMap::new();
        for e in &evs {
            assert!(
                limbs_at_tick
                    .entry(tick_for(id, e))
                    .or_default()
                    .insert(e.limb),
                "{id} same limb twice at bar {} note {}",
                e.bar,
                e.note
            );
        }
        // All three/four limbs are independent lines with attacks and rests.
        let limbs: BTreeSet<&str> = evs.iter().map(|e| e.limb).collect();
        let expected_limbs: BTreeSet<&str> = if id == P3 {
            ["RH", "LH", "RF", "LF"].into_iter().collect()
        } else {
            ["RH", "LH", "RF"].into_iter().collect()
        };
        assert_eq!(limbs, expected_limbs, "{id} limb lines");

        // Declared reading silences equal every rest for the reading line.
        let declared: BTreeSet<(u32, QuarterPosition)> = p
            .expected_silences
            .iter()
            .filter(|s| s.line == LineRole::Reading)
            .map(|s| (s.bar, QuarterPosition::from_beat_offset(s.offset, p.meter)))
            .collect();
        assert_eq!(declared, reading_rests(id), "{id} declared reading rests");
        for (bar, offset) in &declared {
            assert!(
                !evs.iter().any(|e| e.line == "reading"
                    && e.bar == *bar
                    && QuarterPosition::from_beat_offset(e.off, p.meter) == *offset),
                "{id} rest contains onset"
            );
        }
        // Reading line attacks all use LH.
        assert!(
            evs.iter()
                .filter(|e| e.line == "reading")
                .all(|e| e.limb == "LH"),
            "{id} reading limb"
        );

        // A missed reading event near the end is scored as exactly one miss and
        // lowers the perfect score.
        let final_reading = evs
            .iter()
            .filter(|e| e.line == "reading")
            .max_by_key(|e| tick_for(id, e))
            .unwrap();
        let skip = (tick_for(id, final_reading), final_reading.note);
        let scored = score_session(&ex.hits, &observed_for(&ex, Some(skip)), 60.0, 0.0, 0.0);
        assert_eq!(scored.missed, 1, "{id} missed near-end reading event");
        assert!(
            scored.score.unwrap() < 100.0,
            "{id} near-end miss lowers score"
        );
        let perfect = score_session(&ex.hits, &observed_for(&ex, None), 60.0, 0.0, 0.0);
        assert_eq!(perfect.missed, 0);
    }
    assert_eq!(edits.len(), 3, "distinct parent deltas");

    // ---------------- P1: straight groove, dynamics, fill landing, return --------
    let p1 = events(P1);
    assert_eq!(p1.len(), 191);
    assert_eq!(
        p1.iter().map(|e| tick_for(P1, e)).max().unwrap(),
        16 * 1920 - 240
    );
    let c1 = parsed(P1);
    assert_eq!(find(&p1, 1, 0, 2, HAT).vel, 80);
    assert_eq!(find(&p1, 5, 0, 2, HAT).vel, 60);
    assert_eq!(find(&p1, 9, 0, 2, HAT).vel, 95);
    assert_eq!(find(&p1, 14, 0, 2, RIDE).vel, 85);
    assert_eq!(find(&p1, 1, 2, 2, SNARE).vel, 80);
    assert_eq!(find(&p1, 5, 2, 2, SNARE).vel, 60);
    assert_eq!(find(&p1, 9, 2, 2, SNARE).vel, 95);
    assert_eq!(find(&p1, 13, 2, 2, SNARE).vel, 85);
    assert_eq!(find(&p1, 1, 0, 2, KICK).vel, 90);
    assert_eq!(find(&p1, 5, 0, 2, KICK).vel, 75);
    assert_eq!(find(&p1, 9, 0, 2, KICK).vel, 100);
    assert_eq!(find(&p1, 13, 0, 2, KICK).vel, 95);
    // fill and crash/kick landing
    for (pos, note) in [(4u32, HIGH), (5, MID), (6, FLOOR), (7, SNARE)] {
        assert_eq!(find(&p1, 12, pos, 2, note).vel, 100);
    }
    assert!(
        p1.iter()
            .filter(|e| e.bar == 12 && e.note == HAT)
            .all(|e| e.off.numerator < 4),
        "hat stops during bar 12 fill"
    );
    for note in [CRASH, KICK] {
        let tick = tick_for(P1, find(&p1, 13, 0, 1, note));
        assert!(
            c1.hits.iter().any(|h| h.tick == tick && h.note == note),
            "bar 13 crash+kick landing"
        );
    }
    // return section is ride voice, not the opening hat voice; groove recovers
    assert!(
        p1.iter()
            .filter(|e| (13..=16).contains(&e.bar))
            .all(|e| e.note == HAT
                || e.note == CRASH
                || e.note == RIDE
                || e.note == SNARE
                || e.note == KICK),
        "return keeps backbeat/kick and uses ride/crash"
    );
    assert!(
        !p1.iter()
            .any(|e| (13..=16).contains(&e.bar) && e.note == HAT)
    );
    for bar in 14..=16u32 {
        assert!(p1.iter().any(|e| e.bar == bar && e.note == RIDE));
        for k in [2u32, 6] {
            find(&p1, bar, k, 2, SNARE);
        }
    }
    // voice continuity: time and kick are present in every bar
    for bar in 1..=16u32 {
        assert!(
            p1.iter()
                .filter(|e| e.bar == bar && matches!(e.note, HAT | RIDE | CRASH))
                .count()
                >= 4,
            "p1 time bar {bar}"
        );
        assert_eq!(
            p1.iter().filter(|e| e.bar == bar && e.note == KICK).count(),
            2,
            "p1 kick bar {bar}"
        );
    }
    // no two 4-bar sections repeat unchanged
    for a in [1u32, 5, 9, 13] {
        for b in [1u32, 5, 9, 13] {
            if a >= b {
                continue;
            }
            let sig = |start: u32| -> Vec<(u32, u8, u8, &'static str)> {
                p1.iter()
                    .filter(|e| (start..start + 4).contains(&e.bar))
                    .map(|e| {
                        (
                            ((e.bar - start) * 8 + e.off.numerator * 8 / e.off.denominator) % 32,
                            e.note,
                            e.vel,
                            e.limb,
                        )
                    })
                    .collect()
            };
            assert_ne!(sig(a), sig(b), "p1 sections {a} and {b}");
        }
    }
    // nearest earlier task comparison: 4-bar fill/crash study vs 16-bar form
    let parent1 = parsed(PARENT1);
    assert_eq!(parent1.end_tick, 4 * 1920);
    assert!(parent1.hits.iter().any(|h| h.note == CRASH));
    assert_eq!(c1.end_tick, 16 * 1920);

    // ---------------- P2: compound 6/8 phrase reading ---------------
    let p2 = events(P2);
    assert_eq!(p2.len(), 186);
    assert_eq!(
        p2.iter().map(|e| tick_for(P2, e)).max().unwrap(),
        16 * 1440 - 240
    );
    assert_eq!(find(&p2, 1, 0, 1, HAT).vel, 80);
    assert_eq!(find(&p2, 5, 0, 1, HAT).vel, 60);
    assert_eq!(find(&p2, 9, 0, 1, HAT).vel, 95);
    assert_eq!(find(&p2, 13, 0, 1, RIDE).vel, 85);
    assert_eq!(find(&p2, 1, 0, 1, KICK).vel, 90);
    assert_eq!(find(&p2, 5, 0, 1, KICK).vel, 75);
    assert_eq!(find(&p2, 9, 0, 1, KICK).vel, 100);
    assert_eq!(find(&p2, 13, 0, 1, KICK).vel, 95);
    assert_eq!(find(&p2, 1, 0, 1, SNARE).vel, 80);
    assert_eq!(find(&p2, 5, 2, 1, SNARE).vel, 60);
    assert_eq!(find(&p2, 9, 0, 1, SNARE).vel, 95);
    assert_eq!(find(&p2, 13, 0, 1, SNARE).vel, 88);
    // return reuses opening reading phrase but changes time voice to ride and dynamics
    for (idx, bar_a) in (1..=4u32).enumerate() {
        let bar_d = 13 + idx as u32;
        let a: Vec<u32> = p2
            .iter()
            .filter(|e| e.bar == bar_a && e.note == SNARE)
            .map(|e| e.off.numerator)
            .collect();
        let d: Vec<u32> = p2
            .iter()
            .filter(|e| e.bar == bar_d && e.note == SNARE)
            .map(|e| e.off.numerator)
            .collect();
        assert_eq!(
            a, d,
            "p2 return repeats opening reading pattern bar {bar_d}"
        );
        assert!(
            p2.iter()
                .filter(|e| e.bar == bar_a && e.note == HAT)
                .count()
                == 6
        );
        assert!(
            p2.iter()
                .filter(|e| e.bar == bar_d && e.note == RIDE)
                .count()
                == 6
        );
    }
    // voices continue across all 16 6/8 bars; kick remains on dotted pulses
    for bar in 1..=16u32 {
        let time_notes = p2
            .iter()
            .filter(|e| e.bar == bar && matches!(e.note, HAT | RIDE))
            .count();
        assert_eq!(time_notes, 6, "p2 time bar {bar}");
        let kicks: Vec<u32> = p2
            .iter()
            .filter(|e| e.bar == bar && e.note == KICK)
            .map(|e| e.off.numerator)
            .collect();
        assert_eq!(kicks, vec![0, 3], "p2 dotted pulses bar {bar}");
    }
    // sections distinct; B quiet sparse reuses the parent backing snare pair [2,5]
    let parent2 = parsed(PARENT2);
    assert_eq!(parent2.end_tick, 4 * 1440);
    for bar in 5..=8u32 {
        let sn: Vec<u32> = p2
            .iter()
            .filter(|e| e.bar == bar && e.note == SNARE)
            .map(|e| e.off.numerator)
            .collect();
        assert_eq!(sn, vec![2, 5], "p2 B bar {bar} sparse pair");
        assert!(find(&p2, bar, 2, 1, SNARE).vel == 60);
    }
    for a in [1u32, 5, 9, 13] {
        for b in [1u32, 5, 9, 13] {
            if a >= b {
                continue;
            }
            let sig = |start: u32| -> Vec<(u32, u8, u8)> {
                p2.iter()
                    .filter(|e| (start..start + 4).contains(&e.bar))
                    .map(|e| (((e.bar - start) * 6 + e.off.numerator) % 24, e.note, e.vel))
                    .collect()
            };
            assert_ne!(sig(a), sig(b), "p2 sections {a} and {b}");
        }
    }

    // ---------------- P3: swing comping, recovery, crash landing and return ----
    let p3 = events(P3);
    assert_eq!(p3.len(), 170);
    assert_eq!(
        p3.iter().map(|e| tick_for(P3, e)).max().unwrap(),
        16 * 1920 - 160
    );
    let c3 = parsed(P3);
    // A standard ride displaced snare; B quiet changed ride + kick comp and no snare
    assert_eq!(find(&p3, 1, 0, 3, RIDE).vel, 80);
    assert_eq!(find(&p3, 5, 0, 3, RIDE).vel, 60);
    assert_eq!(find(&p3, 9, 0, 3, RIDE).vel, 95);
    assert_eq!(find(&p3, 13, 0, 3, RIDE).vel, 85);
    assert!(
        p3.iter()
            .filter(|e| (5..=8).contains(&e.bar))
            .all(|e| e.note != SNARE)
    );
    assert_eq!(
        p3.iter()
            .filter(|e| (5..=8).contains(&e.bar) && e.note == KICK)
            .count(),
        12
    );
    // C loud complementary snare/kick matches parent stage 9 patterns at bar offsets
    let parent3 = parsed(PARENT3);
    assert_eq!(parent3.end_tick, 4 * 1920);
    for idx in 0..4u32 {
        let parent_sn: BTreeSet<u32> = parent3
            .hits
            .iter()
            .filter(|h| h.note == SNARE && (h.tick / 1920) as u32 == idx)
            .map(|h| ((h.tick % 1920) / 160) as u32)
            .collect();
        let p3_sn: BTreeSet<u32> = p3
            .iter()
            .filter(|e| e.bar == 9 + idx && e.note == SNARE)
            .map(|e| e.off.numerator)
            .collect();
        assert_eq!(
            parent_sn,
            p3_sn,
            "p3 C comping bar {} matches parent snare",
            9 + idx
        );
        let parent_k: BTreeSet<u32> = parent3
            .hits
            .iter()
            .filter(|h| h.note == KICK && (h.tick / 1920) as u32 == idx)
            .map(|h| ((h.tick % 1920) / 160) as u32)
            .collect();
        let p3_k: BTreeSet<u32> = p3
            .iter()
            .filter(|e| e.bar == 9 + idx && e.note == KICK)
            .map(|e| e.off.numerator)
            .collect();
        assert_eq!(
            parent_k,
            p3_k,
            "p3 C comping bar {} matches parent kick",
            9 + idx
        );
    }
    // bars 13-14 recovery: time only, no comping at all
    for bar in 13..=14u32 {
        assert!(
            p3.iter()
                .filter(|e| e.bar == bar)
                .all(|e| matches!(e.note, RIDE | PEDAL))
        );
    }
    // bar 15 crash landing replaces ride q0, keeps ride time positions and snare returns; bar 16 standard return
    assert!(
        p3.iter()
            .any(|e| e.bar == 15 && e.note == CRASH && e.off.numerator == 0)
    );
    assert!(
        !p3.iter()
            .any(|e| e.bar == 15 && e.note == RIDE && e.off.numerator == 0)
    );
    let ride15: Vec<u32> = p3
        .iter()
        .filter(|e| e.bar == 15 && matches!(e.note, RIDE | CRASH))
        .map(|e| e.off.numerator)
        .collect();
    assert_eq!(
        ride15,
        vec![0, 3, 5, 6, 9, 11],
        "bar 15 landing fills the ride slot without losing time"
    );
    let tick15 = tick_for(P3, find(&p3, 15, 0, 3, CRASH));
    assert!(c3.hits.iter().any(|h| h.tick == tick15 && h.note == CRASH));
    assert!(p3.iter().filter(|e| e.bar == 15 && e.note == SNARE).count() == 3);
    let ride16: Vec<u32> = p3
        .iter()
        .filter(|e| e.bar == 16 && e.note == RIDE)
        .map(|e| e.off.numerator)
        .collect();
    assert_eq!(ride16, vec![0, 3, 5, 6, 9, 11]);
    assert!(p3.iter().filter(|e| e.bar == 16 && e.note == SNARE).count() == 3);
    // time continuity: ride/crash and pedal are present in all 16 bars; bar 16 is not a verbatim repeat of bar 1
    for bar in 1..=16u32 {
        assert_eq!(
            p3.iter()
                .filter(|e| e.bar == bar && matches!(e.note, RIDE | CRASH))
                .count(),
            6,
            "p3 ride time bar {bar}"
        );
        let ped: Vec<u32> = p3
            .iter()
            .filter(|e| e.bar == bar && e.note == PEDAL)
            .map(|e| e.off.numerator)
            .collect();
        assert_eq!(ped, vec![3, 9], "p3 pedal time bar {bar}");
    }
    let bar1: Vec<(u32, u8, u8)> = p3
        .iter()
        .filter(|e| e.bar == 1)
        .map(|e| (e.off.numerator, e.note, e.vel))
        .collect();
    let bar16: Vec<(u32, u8, u8)> = p3
        .iter()
        .filter(|e| e.bar == 16)
        .map(|e| (e.off.numerator, e.note, e.vel))
        .collect();
    assert_ne!(bar1, bar16, "return section is changed, not a repeated bar");
    // independent lines: snare and kick stay distinct from pedal positions and from each other in C
    for e in p3.iter().filter(|e| matches!(e.note, SNARE | KICK)) {
        if (9..=12).contains(&e.bar) {
            assert!(
                e.off.numerator != 3 && e.off.numerator != 9,
                "C comping off pedal"
            );
        }
    }
    for bar in 9..=12u32 {
        let sn: BTreeSet<u32> = p3
            .iter()
            .filter(|e| e.bar == bar && e.note == SNARE)
            .map(|e| e.off.numerator)
            .collect();
        let kk: BTreeSet<u32> = p3
            .iter()
            .filter(|e| e.bar == bar && e.note == KICK)
            .map(|e| e.off.numerator)
            .collect();
        assert!(sn.is_disjoint(&kk), "p3 complementary voices bar {bar}");
    }

    // Failing mutations: removing the bar 12 fill stroke or shifting the
    // stage 10 interpretation must not match the authored assets.
    let mut dropped = expected_set(P1);
    dropped.remove(&onset(P1, find(&p1, 12, 4, 2, HIGH)));
    assert_ne!(
        dropped,
        MusicalEvidence::from_exercise(&c1).key_set(),
        "dropped fill stroke must fail"
    );
    let mut shifted = expected_set(P3);
    shifted.remove(&onset(P3, find(&p3, 15, 0, 3, CRASH)));
    shifted.insert(onset(P3, &ev(15, 0, 3, RIDE, 85, "RH", "system")));
    assert_ne!(
        shifted,
        MusicalEvidence::from_exercise(&c3).key_set(),
        "missing bar 15 crash landing must fail"
    );
    let mut wrong_dynamic = find(&p1, 9, 0, 2, HAT).clone();
    wrong_dynamic.vel = 70;
    assert_ne!(
        wrong_dynamic.vel,
        c1.hits
            .iter()
            .find(|h| h.tick == 8 * 1920 && h.note == HAT)
            .unwrap()
            .velocity,
        "dynamic mutation must fail"
    );

    // Stage map: published stage 10, primary-only coverage, residual limits.
    let map = stage_map();
    let stage10 = map["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == 10)
        .unwrap();
    assert_eq!(stage10["unseen_evidence"], false);
    assert_eq!(stage10["missing_outcomes"], serde_json::json!([]));
    assert_eq!(stage10["first_teaching_ids"], serde_json::json!([P1]));
    assert_eq!(
        stage10["consolidation_application_ids"],
        serde_json::json!([P2, P3])
    );
    assert_eq!(
        stage10["minimum_budget"],
        serde_json::json!({"first_teaching":1,"consolidation_application":2,"primary_ids":3,"families":1})
    );
    let outcomes: BTreeSet<&str> = stage10["observable_outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        outcomes,
        ["integrated-ensemble-performance"].into_iter().collect()
    );
    assert!(
        stage10["observable_outcomes"][0]["statement"]
            .as_str()
            .unwrap()
            .contains("does not claim improvisation")
    );
    let stage10_assigned: Vec<&str> = map["assignments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["stage"] == 10 && a["disposition"] == "primary")
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    assert_eq!(stage10_assigned, vec![P1, P2, P3]);
    assert!(
        stage10_assigned
            .iter()
            .all(|id| !id.contains("assessment") && !id.starts_with("w1"))
    );
    let residual = map["special_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["key"] == "advanced-ensemble-gap")
        .unwrap();
    assert!(
        residual["description"]
            .as_str()
            .unwrap()
            .contains("does not claim improvisation")
    );
}
