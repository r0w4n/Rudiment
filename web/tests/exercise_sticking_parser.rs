//! Parser-to-display sticking order checks for the G03/G04 groove studies
//! (#714).
//!
//! Source MIDI files keep their own track event order: G03 emits the hat before
//! the snare at 1&, while G04 emits the snare before the hat. Sticking labels
//! must pair by selected track, tick and file rank, never by assumed
//! instrument order. These checks also prove that a swapped pair of labels is
//! caught even when the chord still contains one R and one L.

use rudiment_core::authoring::{AuthoringCatalogue, ExerciseAuthoringProfile, Limb};
use rudiment_core::authoring_validation::{MusicalEvidence, MusicalOnset, OnsetKey};
use rudiment_core::{Exercise, Hand, Instrument, parse_midi};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const G03_1AND: &str = "g03_ghost_groove_1and";
const G03_1AND_3AND: &str = "g03_ghost_groove_1and_3and";
const G04_1BAR: &str = "g04_fill_transition_1bar";
const G04_2BAR: &str = "g04_transition_two_bar_phrase";

const KICK: u8 = 36;
const SNARE: u8 = 38;
const HAT: u8 = 42;

const GHOST_VELOCITY: u8 = 45;
const BACKBEAT_VELOCITY: u8 = 80;

fn exercise_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments")
}

fn parsed(id: &str) -> Exercise {
    let data = std::fs::read(exercise_dir().join(format!("{id}.mid"))).expect("MIDI asset");
    parse_midi(&data, id, None).expect("MIDI parses")
}

fn profile(id: &str) -> ExerciseAuthoringProfile {
    let catalogue: AuthoringCatalogue = serde_json::from_str(
        &std::fs::read_to_string(exercise_dir().join("authoring-profiles.json"))
            .expect("authoring profiles"),
    )
    .expect("valid profiles");
    catalogue
        .profiles
        .into_iter()
        .find(|profile| profile.exercise_id == id)
        .unwrap_or_else(|| panic!("profile {id} exists"))
}

fn event_key(event: &rudiment_core::authoring::EventRef) -> OnsetKey {
    OnsetKey {
        bar: event.bar,
        offset: rudiment_core::authoring_validation::QuarterPosition::new(
            u64::from(event.offset.numerator),
            u64::from(event.offset.denominator),
        ),
        note: event.note,
        channel: 9,
    }
}

fn eighth_of(onset: &MusicalOnset) -> u32 {
    (onset.offset.numerator() as f64 * 2.0 / onset.offset.denominator() as f64).round() as u32
}

fn expected_limb(onset: &MusicalOnset) -> Limb {
    // Profiles join limbs to the parsed sticking labels; the groove checks
    // below independently require LH snare and RH hat in every groove bar.
    match onset.hand {
        Hand::L => Limb::Lh,
        Hand::R => Limb::Rh,
        Hand::Unknown => Limb::Rf,
    }
}

fn assert_profile_join(id: &str, exercise: &Exercise) {
    let evidence = MusicalEvidence::from_exercise(exercise);
    let profile = profile(id);
    let expected_keys: BTreeSet<OnsetKey> = profile
        .expected_attacks
        .iter()
        .map(|attack| event_key(&attack.event))
        .collect();
    assert_eq!(
        evidence.key_set(),
        expected_keys,
        "{id} profile keys match parsed MIDI"
    );
    let limbs: BTreeMap<OnsetKey, Limb> = profile
        .limb_assignments
        .iter()
        .map(|assignment| (event_key(&assignment.event), assignment.limb))
        .collect();
    assert_eq!(
        limbs.len(),
        evidence.onsets.len(),
        "{id} resolves every onset once"
    );
    for onset in &evidence.onsets {
        let key = onset.key();
        assert_eq!(
            limbs.get(&key),
            Some(&expected_limb(onset)),
            "{id} profile limb for {key}"
        );
    }
}

fn assert_simultaneous_hat_and_snare(exercise: &Exercise, id: &str) {
    let mut by_tick: BTreeMap<u64, Vec<_>> = BTreeMap::new();
    for hit in &exercise.hits {
        by_tick.entry(hit.tick).or_default().push(hit);
    }
    let mut checked = 0usize;
    for (tick, hits) in by_tick {
        let hats: Vec<_> = hits.iter().filter(|hit| hit.note == HAT).collect();
        let snares: Vec<_> = hits.iter().filter(|hit| hit.note == SNARE).collect();
        if hats.is_empty() || snares.is_empty() {
            continue;
        }
        assert_eq!(hats.len(), 1, "{id} one hat at tick {tick}");
        assert_eq!(snares.len(), 1, "{id} one snare at tick {tick}");
        // Assert the instrument-specific hand, not merely that the chord
        // contains one R and one L: a swapped pair must fail here.
        assert_eq!(hats[0].hand, Hand::R, "{id} RH hat at tick {tick}");
        assert_eq!(snares[0].hand, Hand::L, "{id} LH snare at tick {tick}");
        checked += 1;
    }
    assert!(checked > 0, "{id} has simultaneous hat/snare chords");
}

fn assert_ghosts_and_following_backbeats(
    exercise: &Exercise,
    id: &str,
    bars: &[u32],
    ghosts: &[u32],
) {
    for bar in bars {
        let bar_start = u64::from(bar - 1) * 4 * 480;
        let bar_end = bar_start + 4 * 480;
        let bar_hits: Vec<_> = exercise
            .hits
            .iter()
            .filter(|hit| hit.tick >= bar_start && hit.tick < bar_end)
            .collect();
        for ghost in ghosts {
            let ghost_tick = bar_start + u64::from(*ghost) * 240;
            let ghost_hit = bar_hits
                .iter()
                .find(|hit| hit.tick == ghost_tick && hit.note == SNARE)
                .unwrap_or_else(|| panic!("{id} bar {bar} ghost at eighth {ghost}"));
            assert_eq!(
                ghost_hit.velocity, GHOST_VELOCITY,
                "{id} bar {bar} ghost velocity"
            );
            assert_eq!(ghost_hit.hand, Hand::L, "{id} bar {bar} ghost is LH");

            // The backbeat immediately after the ghost (1& -> 2, 3& -> 4)
            // stays a LH tap at the backbeat velocity.
            let next_tick = bar_start + u64::from(*ghost + 1) * 240;
            let next = bar_hits
                .iter()
                .find(|hit| hit.tick == next_tick && hit.note == SNARE)
                .unwrap_or_else(|| panic!("{id} bar {bar} backbeat after ghost {ghost}"));
            assert_eq!(
                next.velocity, BACKBEAT_VELOCITY,
                "{id} bar {bar} backbeat velocity after ghost {ghost}"
            );
            assert_eq!(next.hand, Hand::L, "{id} bar {bar} backbeat is LH");
        }
    }
}

fn assert_g03(id: &str, ghost_eighths: &[u32]) {
    let exercise = parsed(id);
    let evidence = MusicalEvidence::from_exercise(&exercise);
    assert_profile_join(id, &exercise);

    let mut hats = 0usize;
    let mut ghosts = 0usize;
    let mut backbeats = 0usize;
    for onset in &evidence.onsets {
        match onset.instrument {
            Instrument::Kick => {
                assert_eq!(onset.hand, Hand::Unknown, "{id} F kick is not a hand");
            }
            Instrument::ClosedHat => {
                assert_eq!(onset.hand, Hand::R, "{id} hat is RH");
                assert_eq!(onset.velocity, 80, "{id} hat velocity");
                hats += 1;
            }
            Instrument::Snare => {
                assert_eq!(onset.hand, Hand::L, "{id} snare is LH");
                let eighth = eighth_of(onset);
                if ghost_eighths.contains(&eighth) {
                    assert_eq!(onset.velocity, GHOST_VELOCITY, "{id} ghost velocity");
                    ghosts += 1;
                } else {
                    assert!(
                        eighth == 2 || eighth == 6,
                        "{id} bar {} unexpected snare at eighth {eighth}",
                        onset.bar
                    );
                    assert_eq!(onset.velocity, BACKBEAT_VELOCITY, "{id} backbeat velocity");
                    backbeats += 1;
                }
            }
            other => panic!("{id} unexpected instrument {other:?}"),
        }
    }
    assert_eq!(hats, 64, "{id} eight bars of hats");
    assert_eq!(ghosts, ghost_eighths.len() * 8, "{id} ghost count");
    assert_eq!(backbeats, 16, "{id} backbeat count");
    assert_simultaneous_hat_and_snare(&exercise, id);
    let bars: Vec<u32> = (1..=8).collect();
    assert_ghosts_and_following_backbeats(&exercise, id, &bars, ghost_eighths);
}

#[test]
fn g03_ghost_studies_pair_file_order_hat_then_snare_across_eight_bars() {
    assert_g03(G03_1AND, &[1]);
    assert_g03(G03_1AND_3AND, &[1, 5]);
}

fn assert_g04(id: &str, fill_or_pickup_bars: &[u32]) {
    let exercise = parsed(id);
    let evidence = MusicalEvidence::from_exercise(&exercise);
    assert_profile_join(id, &exercise);
    assert_simultaneous_hat_and_snare(&exercise, id);

    let groove_bars: Vec<u32> = (1..=8)
        .filter(|bar| !fill_or_pickup_bars.contains(bar))
        .collect();
    assert!(!groove_bars.is_empty());

    for bar in &groove_bars {
        let onsets: Vec<_> = evidence
            .onsets
            .iter()
            .filter(|onset| onset.bar == *bar)
            .collect();
        let hats: Vec<_> = onsets
            .iter()
            .filter(|onset| onset.instrument == Instrument::ClosedHat)
            .collect();
        assert_eq!(hats.len(), 8, "{id} bar {bar} hat eighths");
        for eighth in 0..8u32 {
            let hat = hats
                .iter()
                .find(|onset| eighth_of(onset) == eighth)
                .unwrap_or_else(|| panic!("{id} bar {bar} hat eighth {eighth}"));
            assert_eq!(hat.hand, Hand::R, "{id} bar {bar} hat RH");
            assert_eq!(hat.velocity, 80, "{id} bar {bar} hat velocity");
        }
        let snares: Vec<_> = onsets
            .iter()
            .filter(|onset| onset.instrument == Instrument::Snare)
            .collect();
        assert_eq!(snares.len(), 4, "{id} bar {bar} ghost/backbeat snares");
        for eighth in [1u32, 5] {
            let ghost = snares
                .iter()
                .find(|onset| eighth_of(onset) == eighth)
                .unwrap_or_else(|| panic!("{id} bar {bar} ghost eighth {eighth}"));
            assert_eq!(ghost.hand, Hand::L, "{id} bar {bar} ghost LH");
            assert_eq!(
                ghost.velocity, GHOST_VELOCITY,
                "{id} bar {bar} ghost velocity"
            );
        }
        for eighth in [2u32, 6] {
            let backbeat = snares
                .iter()
                .find(|onset| eighth_of(onset) == eighth)
                .unwrap_or_else(|| panic!("{id} bar {bar} backbeat eighth {eighth}"));
            assert_eq!(backbeat.hand, Hand::L, "{id} bar {bar} backbeat LH");
            assert_eq!(
                backbeat.velocity, BACKBEAT_VELOCITY,
                "{id} bar {bar} backbeat velocity"
            );
        }
        let kicks: Vec<_> = onsets
            .iter()
            .filter(|onset| onset.instrument == Instrument::Kick)
            .collect();
        assert_eq!(kicks.len(), 2, "{id} bar {bar} kick pulse");
        for kick in kicks {
            assert_eq!(
                kick.hand,
                Hand::Unknown,
                "{id} bar {bar} F kick is not a hand"
            );
        }
    }
    assert_ghosts_and_following_backbeats(&exercise, id, &groove_bars, &[1, 5]);
}

#[test]
fn g04_groove_bars_pair_file_order_snare_then_hat_with_ghosts_and_backbeats() {
    assert_g04(G04_1BAR, &[4, 8]);
    assert_g04(G04_2BAR, &[4, 7, 8]);
}

fn vlq(mut value: u32, output: &mut Vec<u8>) {
    let mut buffer = vec![(value & 0x7f) as u8];
    value >>= 7;
    while value > 0 {
        buffer.push(((value & 0x7f) as u8) | 0x80);
        value >>= 7;
    }
    output.extend(buffer.iter().rev());
}

/// Build a one-bar MIDI fixture whose track event order is exactly the input
/// order for simultaneous attacks and their lyrics.
fn build_midi(events: &[(u32, u8, u8, Option<&str>)]) -> Vec<u8> {
    let mut ordered: Vec<(u32, u8, Vec<u8>)> = Vec::new();
    for (tick, note, velocity, lyric) in events {
        if let Some(text) = lyric {
            let mut bytes = vec![0xff, 0x05, text.len() as u8];
            bytes.extend_from_slice(text.as_bytes());
            ordered.push((*tick, 0, bytes));
        }
        ordered.push((*tick, 1, vec![0x99, *note, *velocity]));
        ordered.push((tick + 120, 2, vec![0x89, *note, 0]));
    }
    ordered.sort_by_key(|(tick, order, _)| (*tick, *order));
    let mut track = Vec::new();
    let mut last = 0;
    track.extend([0x00, 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40]);
    track.extend([0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08]);
    for (tick, _, bytes) in ordered {
        vlq(tick - last, &mut track);
        last = tick;
        track.extend(bytes);
    }
    vlq(4 * 4 * 480 - last, &mut track);
    track.extend([0xff, 0x2f, 0x00]);

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"MThd");
    bytes.extend_from_slice(&[0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xe0]);
    bytes.extend_from_slice(b"MTrk");
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    bytes
}

fn fixture(events: &[(u32, u8, u8, Option<&str>)]) -> Exercise {
    parse_midi(&build_midi(events), "sticking-fixture.mid", Some(0)).expect("fixture parses")
}

fn hit_at(exercise: &Exercise, tick: u64, note: u8) -> &rudiment_core::ExpectedHit {
    exercise
        .hits
        .iter()
        .find(|hit| hit.tick == tick && hit.note == note)
        .unwrap_or_else(|| panic!("tick {tick} note {note} exists"))
}

#[test]
fn swapped_label_pairs_are_rejected_even_when_each_chord_has_r_and_l() {
    // G03-style order: the hat is emitted before the snare at 1&.
    let g03_correct = fixture(&[
        (0, KICK, 90, Some("F")),
        (240, HAT, 80, Some("R")),
        (240, SNARE, GHOST_VELOCITY, Some("L")),
        (480, SNARE, BACKBEAT_VELOCITY, Some("L")),
    ]);
    assert_eq!(hit_at(&g03_correct, 240, HAT).hand, Hand::R);
    assert_eq!(hit_at(&g03_correct, 240, SNARE).hand, Hand::L);
    assert_eq!(hit_at(&g03_correct, 480, SNARE).hand, Hand::L);
    assert_eq!(hit_at(&g03_correct, 0, KICK).hand, Hand::Unknown);

    let g03_swapped = fixture(&[
        (0, KICK, 90, Some("F")),
        (240, HAT, 80, Some("L")),
        (240, SNARE, GHOST_VELOCITY, Some("R")),
        (480, SNARE, BACKBEAT_VELOCITY, Some("L")),
    ]);
    let swapped_hat = hit_at(&g03_swapped, 240, HAT).hand;
    let swapped_snare = hit_at(&g03_swapped, 240, SNARE).hand;
    assert_eq!(
        BTreeSet::from([swapped_hat, swapped_snare]),
        BTreeSet::from([Hand::R, Hand::L]),
        "the swapped chord still contains one R and one L"
    );
    assert!(
        swapped_hat != Hand::R || swapped_snare != Hand::L,
        "instrument-specific hand pairing catches the swapped G03 chord"
    );

    // G04-style order: the snare is emitted before the hat at 1&.
    let g04_correct = fixture(&[
        (240, SNARE, GHOST_VELOCITY, Some("L")),
        (240, HAT, 80, Some("R")),
        (480, SNARE, BACKBEAT_VELOCITY, Some("L")),
    ]);
    assert_eq!(hit_at(&g04_correct, 240, SNARE).hand, Hand::L);
    assert_eq!(hit_at(&g04_correct, 240, HAT).hand, Hand::R);
    assert_eq!(hit_at(&g04_correct, 480, SNARE).hand, Hand::L);

    let g04_swapped = fixture(&[
        (240, SNARE, GHOST_VELOCITY, Some("R")),
        (240, HAT, 80, Some("L")),
        (480, SNARE, BACKBEAT_VELOCITY, Some("L")),
    ]);
    let swapped_snare = hit_at(&g04_swapped, 240, SNARE).hand;
    let swapped_hat = hit_at(&g04_swapped, 240, HAT).hand;
    assert_eq!(
        BTreeSet::from([swapped_hat, swapped_snare]),
        BTreeSet::from([Hand::R, Hand::L]),
        "the swapped chord still contains one R and one L"
    );
    assert!(
        swapped_hat != Hand::R || swapped_snare != Hand::L,
        "instrument-specific hand pairing catches the swapped G04 chord"
    );
}
