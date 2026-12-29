//! Independent event-set checks for the Z05b stage 8 swing ride studies (#726).
//!
//! The four studies are reconstructed from their musical brief as literal
//! 4/4 triplet-grid events, never from the authored profile. They verify exact
//! ride gaps and selected triplet positions, LF pedal onsets on beats 2 and
//! 4, independent LH snare rests in the same bars, parent deltas, equipment
//! evidence and failing mutations for an unbroken G05 shuffle and a doubled
//! backbeat.

use rudiment_core::authoring::{
    AuthoringCatalogue, BeatOffset, EventRef, ExerciseAuthoringProfile, ExpectedAttack, Limb,
    LineRole, Meter, validate_catalogue, validate_profile,
};
use rudiment_core::authoring_validation::{
    MusicalEvidence, OnsetKey, QuarterPosition, reconcile_with_midi,
};
use rudiment_core::{Exercise, ExpectedHit, parse_midi};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const RIDE: &str = "s08_swing_ride_skip_notes";
const CHANGED: &str = "s08_swing_changed_phrase";
const PEDAL: &str = "s08_swing_pedal_backbeat";
const TRANSFER: &str = "s08_swing_sparse_snare_transfer";
const RIDE_NOTE: u8 = 51;
const PEDAL_NOTE: u8 = 44;
const SNARE_NOTE: u8 = 38;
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
    // q is a triplet position 0..11 in the bar: quarter position q/3.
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
fn ride_bars(id: &str) -> Vec<Vec<u32>> {
    match id {
        RIDE => vec![
            vec![0, 3, 5, 6, 9, 11],
            vec![0, 3, 6, 9, 11],
            vec![0, 3, 5, 6, 9],
            vec![0, 3, 6, 9],
        ],
        CHANGED | PEDAL | TRANSFER => {
            vec![std_ride(), std_ride(), changed_ride(), changed_ride()]
        }
        _ => panic!("unknown {id}"),
    }
}
fn snare_positions(bar: u32) -> Vec<u32> {
    match bar {
        1 => vec![1, 6],
        2 => vec![4, 8],
        3 => vec![0, 5],
        4 => vec![2, 7],
        _ => panic!("bar"),
    }
}
fn expected_set(id: &str) -> BTreeSet<OnsetKey> {
    let mut set = BTreeSet::new();
    for (index, positions) in ride_bars(id).iter().enumerate() {
        let bar = index as u32 + 1;
        for q in positions {
            set.insert(key(bar, *q, RIDE_NOTE));
        }
        if matches!(id, PEDAL | TRANSFER) {
            for q in [3u32, 9] {
                set.insert(key(bar, q, PEDAL_NOTE));
            }
        }
        if id == TRANSFER {
            for q in snare_positions(bar) {
                set.insert(key(bar, q, SNARE_NOTE));
            }
        }
    }
    set
}
fn expected_silences() -> BTreeSet<(u32, QuarterPosition)> {
    let mut out = BTreeSet::new();
    for bar in 1..=4u32 {
        let hits = snare_positions(bar);
        for q in 0..12u32 {
            if !hits.contains(&q) {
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
fn event_ref(bar: u32, q: u32, note: u8) -> EventRef {
    EventRef::new(bar, BeatOffset::new(q, 3), note)
}
fn hit_at(ex: &Exercise, tick: u64, note: u8) -> Option<&ExpectedHit> {
    ex.hits.iter().find(|h| h.tick == tick && h.note == note)
}
fn add_expected(profile: &mut ExerciseAuthoringProfile, bar: u32, q: u32, note: u8, limb: Limb) {
    let event = event_ref(bar, q, note);
    profile.expected_attacks.push(ExpectedAttack {
        event: event.clone(),
        line: LineRole::Reading,
    });
    profile.reading_event_selector.events.push(event.clone());
    profile
        .limb_assignments
        .push(rudiment_core::authoring::LimbAssignment { event, limb });
}

#[test]
fn stage8_swing_family_proves_ride_gaps_pedal_onsets_and_independent_snare_rests() {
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
            .filter(|p| p.exercise_id.starts_with("s08_swing_"))
            .count(),
        4
    );

    // Single primary demand per edge and explicit parent chain from G05.
    let edges = [
        (RIDE, "g05_shuffle_groove_jazz", "subdivision"),
        (CHANGED, RIDE, "displacement"),
        (PEDAL, CHANGED, "limb-relationship"),
        (TRANSFER, PEDAL, "reading-limb-demand"),
    ];
    for (id, parent, primary) in edges {
        let p = profile(id);
        assert_eq!(p.progression_parent.as_deref(), Some(parent), "{id} parent");
        assert!(p.expected_parent_edit.is_some(), "{id} parent edit");
        assert_eq!(
            p.primary_dimension.as_str(),
            primary,
            "{id} single primary demand"
        );
        assert!(
            !p.fixed_dimensions.contains_key(&p.primary_dimension),
            "{id} primary demand is not also fixed"
        );
        assert_eq!(p.family_id, "swing-ride-time");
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
    let parent_summaries: BTreeSet<String> = [RIDE, CHANGED, PEDAL, TRANSFER]
        .iter()
        .map(|id| {
            profile(id)
                .expected_parent_edit
                .unwrap()
                .summary
                .to_lowercase()
        })
        .collect();
    assert_eq!(parent_summaries.len(), 4, "distinct parent deltas");
    let ride_edit = parent_summaries
        .iter()
        .find(|summary| summary.contains("shuffle"))
        .expect("G05 contrast in first edge");
    assert!(ride_edit.contains("skip"));
    assert!(ride_edit.contains("ride"));

    let manifest_entry = |id: &str| -> serde_json::Value {
        manifest["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap()
            .clone()
    };

    for id in [RIDE, CHANGED, PEDAL, TRANSFER] {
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
        assert_eq!(entry["difficulty"], "Intermediate");
        assert_eq!(
            entry["note_count"].as_u64().unwrap() as usize,
            expected_set(id).len()
        );
        assert_eq!(entry["sha256"].as_str().unwrap(), ex.content_hash);
        assert!(entry["metadata"]["difficulty"]["features"].is_object());
        let fallback = &entry["metadata"]["equipment"]["fallback"];
        assert!(
            fallback["note"].as_str().unwrap().contains("practice pad"),
            "{id} pad fallback guidance"
        );
        assert!(
            fallback["note"]
                .as_str()
                .unwrap()
                .contains("cannot evidence"),
            "{id} states missing gear evidence"
        );
        assert_eq!(fallback["equipment"], serde_json::json!(["practice-pad"]));
        // Every hit lands on the 12-position triplet grid, at one of the
        // exact expected ride, pedal or snare positions and velocities.
        for hit in &ex.hits {
            assert_eq!((hit.tick % BAR_TICKS) % TRIPLET, 0, "{id} on triplet grid");
            let bar = (hit.tick / BAR_TICKS) as u32 + 1;
            let q = ((hit.tick % BAR_TICKS) / TRIPLET) as u32;
            assert!(
                expected_set(id).contains(&key(bar, q, hit.note)),
                "{id} unexpected hit bar {bar} q {q} note {}",
                hit.note
            );
            let expected_vel = match hit.note {
                RIDE_NOTE | PEDAL_NOTE => 80,
                SNARE_NOTE if id == TRANSFER => {
                    if q == 0 || q == 6 {
                        95
                    } else {
                        90
                    }
                }
                _ => panic!("unexpected note"),
            };
            assert_eq!(hit.velocity, expected_vel, "{id} dynamic bar {bar} q {q}");
        }
    }

    // Exact selected ride triplet positions and gaps for the selective-skip
    // study: 6, 5, 5 and 4 attacks; each bar differs from the unbroken G05
    // shuffle positions (8 attacks at q = 0,2,3,5,6,8,9,11).
    let first = profile(RIDE);
    let ex_first = parsed(RIDE);
    let expected_ride_counts = [6usize, 5, 5, 4];
    let mut gaps = Vec::new();
    let mut previous: Option<u64> = None;
    for bar in 1..=4u32 {
        let positions = &ride_bars(RIDE)[bar as usize - 1];
        assert_eq!(positions.len(), expected_ride_counts[bar as usize - 1]);
        assert!(positions.contains(&0), "bar {bar} returns to beat 1");
        // The swung skip notes are the 2/3-beat triplet positions 2, 5, 8, 11;
        // this study omits the 2a skip in bar 2, the 4a skip in bar 3 and
        // both skips in bar 4 while keeping the four quarter pulses.
        for q in positions {
            let t = tick(bar, *q);
            let h = hit_at(&ex_first, t, RIDE_NOTE).expect("ride on expected triplet position");
            assert_eq!(h.velocity, 80);
            assert_eq!(limb_for(&first, &key(bar, *q, RIDE_NOTE)), Some("RH"));
            if let Some(prev) = previous {
                gaps.push(h.tick - prev);
            }
            previous = Some(h.tick);
        }
        let mut unbroken = BTreeSet::new();
        for q in [0u32, 2, 3, 5, 6, 8, 9, 11] {
            unbroken.insert(key(bar, q, RIDE_NOTE));
        }
        let bar_ride: BTreeSet<OnsetKey> =
            positions.iter().map(|q| key(bar, *q, RIDE_NOTE)).collect();
        assert_ne!(
            bar_ride, unbroken,
            "bar {bar} is not an unbroken G05 shuffle"
        );
        assert_eq!(bar_ride.len(), positions.len());
        assert!(!bar_ride.is_empty());
    }
    assert_eq!(ex_first.hits.len(), 20);
    // Exact ride gap proof: every ride gap is a whole number of triplet
    // eighths, and the selective skips create 3-triplet (quarter) gaps where
    // the skip note is omitted and 1-triplet gaps elsewhere.
    assert!(gaps.iter().all(|gap| gap % TRIPLET == 0));
    let expected_gaps: Vec<u64> = {
        let mut ticks: Vec<u64> = Vec::new();
        for bar in 1..=4u32 {
            for q in &ride_bars(RIDE)[bar as usize - 1] {
                ticks.push(tick(bar, *q));
            }
        }
        ticks.windows(2).map(|pair| pair[1] - pair[0]).collect()
    };
    assert_eq!(gaps, expected_gaps);
    // Bar 4 skips both skip notes, so its four quarter pulses are 3-triplet gaps.
    let bar4 = tick(4, 0);
    let bar4_hits: Vec<u64> = ex_first
        .hits
        .iter()
        .filter(|h| h.tick >= bar4 && h.tick < bar4 + BAR_TICKS)
        .map(|h| h.tick)
        .collect();
    assert_eq!(
        bar4_hits,
        vec![
            bar4,
            bar4 + 3 * TRIPLET,
            bar4 + 6 * TRIPLET,
            bar4 + 9 * TRIPLET
        ]
    );
    assert!(
        bar4_hits
            .windows(2)
            .all(|pair| pair[1] - pair[0] == 3 * TRIPLET)
    );

    // Changed phrase: bars 1-2 use standard skips at 2a/4a (q 5 and 11),
    // bars 3-4 displace skips to 1a/3a (q 2 and 8), keeping six attacks/bar.
    let second = profile(CHANGED);
    let ex_second = parsed(CHANGED);
    for bar in 1..=4u32 {
        let positions: BTreeSet<OnsetKey> = ride_bars(CHANGED)[bar as usize - 1]
            .iter()
            .map(|q| key(bar, *q, RIDE_NOTE))
            .collect();
        assert_eq!(positions.len(), 6);
        if bar <= 2 {
            assert!(positions.contains(&key(bar, 5, RIDE_NOTE)));
            assert!(positions.contains(&key(bar, 11, RIDE_NOTE)));
            assert!(!positions.contains(&key(bar, 2, RIDE_NOTE)));
            assert!(!positions.contains(&key(bar, 8, RIDE_NOTE)));
        } else {
            assert!(positions.contains(&key(bar, 2, RIDE_NOTE)));
            assert!(positions.contains(&key(bar, 8, RIDE_NOTE)));
            assert!(!positions.contains(&key(bar, 5, RIDE_NOTE)));
            assert!(!positions.contains(&key(bar, 11, RIDE_NOTE)));
        }
        for q in &ride_bars(CHANGED)[bar as usize - 1] {
            assert_eq!(limb_for(&second, &key(bar, *q, RIDE_NOTE)), Some("RH"));
            assert!(hit_at(&ex_second, tick(bar, *q), RIDE_NOTE).is_some());
        }
    }
    assert_eq!(ex_second.hits.len(), 24);

    // Pedal on 2/4: exact GM44 LF onsets at quarter beats 2 and 4 (q 3 and 9)
    // in every bar while the ride attacks stay identical to the parent.
    let third = profile(PEDAL);
    let ex_third = parsed(PEDAL);
    assert_eq!(
        ex_third
            .hits
            .iter()
            .filter(|h| h.note == RIDE_NOTE)
            .map(|h| (h.tick, h.note, h.velocity))
            .collect::<Vec<_>>(),
        ex_second
            .hits
            .iter()
            .map(|h| (h.tick, h.note, h.velocity))
            .collect::<Vec<_>>(),
        "ride phrase is unchanged when pedal is added"
    );
    assert_eq!(
        ex_third
            .hits
            .iter()
            .filter(|h| h.note == PEDAL_NOTE)
            .count(),
        8
    );
    for bar in 1..=4u32 {
        for q in [3u32, 9] {
            let t = tick(bar, q);
            let hit = hit_at(&ex_third, t, PEDAL_NOTE).expect("LF pedal on beat 2 and 4");
            assert_eq!(hit.velocity, 80);
            assert_eq!(hit.articulation, rudiment_core::Articulation::Pedal);
            assert_eq!(limb_for(&third, &key(bar, q, PEDAL_NOTE)), Some("LF"));
        }
        for q in [0u32, 1, 2, 4, 5, 6, 7, 8, 10, 11] {
            assert!(hit_at(&ex_third, tick(bar, q), PEDAL_NOTE).is_none());
        }
    }

    // Transfer: sparse LH snare (two attacks per bar) with 40 explicit reading
    // rests, while RH ride and LF pedal time continue in the same bars.
    let fourth = profile(TRANSFER);
    let ex_fourth = parsed(TRANSFER);
    let silence_set: BTreeSet<(u32, QuarterPosition)> = fourth
        .expected_silences
        .iter()
        .filter(|silence| silence.line == LineRole::Reading)
        .map(|silence| {
            (
                silence.bar,
                QuarterPosition::from_beat_offset(silence.offset, fourth.meter),
            )
        })
        .collect();
    assert_eq!(silence_set, expected_silences());
    assert_eq!(fourth.expected_silences.len(), 40);
    assert_eq!(
        ex_fourth
            .hits
            .iter()
            .filter(|h| h.note == SNARE_NOTE)
            .count(),
        8
    );
    for bar in 1..=4u32 {
        let snare = snare_positions(bar);
        assert_eq!(snare.len(), 2, "sparse two snare attacks per bar");
        assert!(
            !snare.contains(&3) && !snare.contains(&9),
            "no doubled 2/4 backbeat"
        );
        for q in 0..12u32 {
            let position = QuarterPosition::new(u64::from(q), 3);
            let snare_here = snare.contains(&q);
            let rest_here = expected_silences().contains(&(bar, position));
            assert!(snare_here ^ rest_here, "position accounted once");
            if snare_here {
                let hit = hit_at(&ex_fourth, tick(bar, q), SNARE_NOTE).expect("sparse snare");
                let expected_vel = if q == 0 || q == 6 { 95 } else { 90 };
                assert_eq!(hit.velocity, expected_vel);
                assert_eq!(limb_for(&fourth, &key(bar, q, SNARE_NOTE)), Some("LH"));
            } else {
                assert!(hit_at(&ex_fourth, tick(bar, q), SNARE_NOTE).is_none());
                assert_eq!(
                    fourth
                        .expected_silences
                        .iter()
                        .filter(|s| s.bar == bar)
                        .count(),
                    10
                );
            }
        }
        // Time continues independently: at every backbeat beat (2/4, q3/q9)
        // the ride and pedal still sound while the snare is in an explicit rest.
        for q in [3u32, 9] {
            assert!(expected_silences().contains(&(bar, QuarterPosition::new(u64::from(q), 3))));
            assert!(hit_at(&ex_fourth, tick(bar, q), PEDAL_NOTE).is_some());
            assert!(hit_at(&ex_fourth, tick(bar, q), SNARE_NOTE).is_none());
            assert!(
                hit_at(&ex_fourth, tick(bar, q), RIDE_NOTE).is_some(),
                "ride continues on quarter beat at bar {bar} q {q}"
            );
        }
        // Independent rests in the same bar: several snare rests coincide
        // with ride or pedal attacks, proving time continues while the snare
        // is silent rather than the whole bar stopping.
        let rests_with_time = (0..12u32)
            .filter(|q| {
                expected_silences().contains(&(bar, QuarterPosition::new(u64::from(*q), 3)))
            })
            .filter(|q| {
                hit_at(&ex_fourth, tick(bar, *q), RIDE_NOTE).is_some()
                    || hit_at(&ex_fourth, tick(bar, *q), PEDAL_NOTE).is_some()
            })
            .count();
        assert!(
            rests_with_time >= 2,
            "bar {bar}: snare rests overlap continuing ride or pedal time"
        );
    }
    assert_eq!(
        ex_fourth
            .hits
            .iter()
            .filter(|h| h.note == RIDE_NOTE)
            .count(),
        24
    );
    assert_eq!(
        ex_fourth
            .hits
            .iter()
            .filter(|h| h.note == PEDAL_NOTE)
            .count(),
        8
    );
    assert_eq!(ex_fourth.hits.len(), 40);

    // Failing mutation: replace the selective ride study with an unbroken G05
    // shuffle ride pattern. Under a G05-only model it is coherent, but the
    // real 6/5/5/4 evidence rejects the extra and missing onsets.
    let mut g05_replacement = profile(RIDE);
    g05_replacement.expected_attacks.clear();
    g05_replacement.reading_event_selector.events.clear();
    g05_replacement.limb_assignments.clear();
    for bar in 1..=4u32 {
        for q in [0u32, 2, 3, 5, 6, 8, 9, 11] {
            add_expected(&mut g05_replacement, bar, q, RIDE_NOTE, Limb::Rh);
        }
    }
    let errors = reconcile_with_midi(&g05_replacement, &MusicalEvidence::from_exercise(&ex_first));
    assert!(!errors.is_empty(), "unbroken G05 replacement is rejected");
    // Even a plain position comparison rejects the G05 bar rhythm.
    let g05_positions: BTreeSet<OnsetKey> = [0u32, 2, 3, 5, 6, 8, 9, 11]
        .into_iter()
        .flat_map(|bar_q| (1..=4u32).map(move |bar| key(bar, bar_q, RIDE_NOTE)))
        .collect();
    assert_ne!(g05_positions, expected_set(RIDE));

    // Failing mutation: double the backbeat on the transfer study by adding
    // snare on beats 2 and 4. Real evidence has explicit rests there.
    let mut doubled = profile(TRANSFER);
    doubled
        .expected_silences
        .retain(|silence| !(silence.bar >= 1 && matches!(
            QuarterPosition::from_beat_offset(silence.offset, doubled.meter),
            offset if offset == QuarterPosition::new(1, 1) || offset == QuarterPosition::new(3, 1)
        )));
    for bar in 1..=4u32 {
        for q in [3u32, 9] {
            add_expected(&mut doubled, bar, q, SNARE_NOTE, Limb::Lh);
        }
    }
    let errors = reconcile_with_midi(&doubled, &MusicalEvidence::from_exercise(&ex_fourth));
    assert!(!errors.is_empty(), "doubled backbeat is rejected");
    // Directly prove no snare backbeat in the real asset.
    for bar in 1..=4u32 {
        for q in [3u32, 9] {
            assert!(hit_at(&ex_fourth, tick(bar, q), SNARE_NOTE).is_none());
        }
    }

    // Equipment cases and skill weights: ride required in every study, pedal
    // and snare added only where they sound; weights stay below focused
    // Groove/Limb-independence thresholds (20) with no syncopation tag.
    for (id, required) in [
        (RIDE, vec!["ride-cymbal"]),
        (CHANGED, vec!["ride-cymbal"]),
        (PEDAL, vec!["hi-hat", "hi-hat-pedal", "ride-cymbal"]),
        (
            TRANSFER,
            vec!["hi-hat", "hi-hat-pedal", "snare-drum", "ride-cymbal"],
        ),
    ] {
        let entry = manifest_entry(id);
        let equip = &entry["metadata"]["equipment"];
        for gear in required {
            assert!(
                equip.to_string().contains(gear),
                "{id} registers required equipment {gear}"
            );
        }
        for tag in entry["metadata"]["skill_tags"].as_array().unwrap() {
            let name = tag["tag"].as_str().unwrap();
            let weight = tag["weight"].as_u64().unwrap();
            assert!(
                weight < 20,
                "{id} {name} weight {weight} below focused threshold"
            );
            assert_ne!(name, "syncopation");
        }
    }

    // Stage map: both swing outcomes are primary and stage 8 carries explicit
    // contrasts and the G05 return objective. No assessment probe is added.
    let map = stage_map();
    let stage8 = map["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == 8)
        .unwrap();
    assert_eq!(stage8["unseen_evidence"], false);
    assert_eq!(stage8["missing_outcomes"], serde_json::json!([]));
    assert!(
        stage8["first_teaching_ids"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == RIDE)
    );
    for id in [CHANGED, PEDAL, TRANSFER] {
        assert!(
            stage8["consolidation_application_ids"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == id)
        );
    }
    let outcomes: BTreeSet<&str> = stage8["observable_outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        outcomes,
        BTreeSet::from(["compound-meter", "swing-repertoire"])
    );
    assert!(
        stage8["evidence"]
            .to_string()
            .to_lowercase()
            .contains("contrast"),
        "stage evidence states explicit contrasts"
    );
    for (id, role) in [
        (RIDE, "first_teaching"),
        (CHANGED, "consolidation_application"),
        (PEDAL, "consolidation_application"),
        (TRANSFER, "consolidation_application"),
    ] {
        let assignment = map["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .expect("stage 8 swing assignment");
        assert_eq!(assignment["stage"], 8);
        assert_eq!(assignment["disposition"], "primary");
        assert_eq!(assignment["role"], role);
        assert_eq!(assignment["outcome_key"], "swing-repertoire");
        assert_eq!(assignment["family"], "swing-ride-time");
        assert!(assignment["reason"].as_str().is_some_and(|r| !r.is_empty()));
    }
    let revisit = map["revisits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["occurrence_key"] == "stage-8-g05-swing-transfer")
        .expect("G05 stage 8 revisit");
    assert!(
        revisit["objective"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("swing")
    );
    assert!(
        revisit["changed_demand"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("contrast")
    );
    assert_eq!(
        map["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["disposition"] == "held_out_probe"
                && a["id"].as_str().is_some_and(|id| id.starts_with("s08_")))
            .count(),
        0,
        "no swing assessment probe"
    );
    for id in [RIDE, CHANGED, PEDAL, TRANSFER] {
        assert_ne!(
            profile(id).role,
            rudiment_core::authoring::LearningRole::Assessment
        );
    }
}
