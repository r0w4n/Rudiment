//! End-to-end verification of GM cymbal voices and compound meter using short
//! non-catalogue fixtures (#722). These fixtures are not public exercises and
//! do not enter the catalogue, manifest or stage map.

use rudiment_core::authoring::{AuthoringCatalogue, validate_profile};
use rudiment_core::authoring_validation::{MusicalEvidence, reconcile_with_midi};
use rudiment_core::metadata::{
    ContentSource, ContentSourceKind, Equipment, EquipmentFallback, EquipmentProfile,
    ExerciseMetadata, MetadataOverrides, validate_exercise,
};
use rudiment_core::practice::{
    BarSequence, CountIn, ExecutionStart, beats_per_bar, exercise_beats, expanded_sequence_hits,
    total_bars,
};
use rudiment_core::scoring::{InputSource, Judgement, ObservedHit, score_session};
use rudiment_core::{Articulation, Exercise, Instrument, classify_midi, parse_midi};
use std::path::{Path, PathBuf};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/compound-cymbal")
}
fn exercise(name: &str) -> Exercise {
    let bytes = std::fs::read(fixture_dir().join(name)).expect("fixture MIDI");
    parse_midi(&bytes, name, None).expect("fixture MIDI parses")
}
fn profiles() -> AuthoringCatalogue {
    serde_json::from_str(
        &std::fs::read_to_string(fixture_dir().join("profiles.json")).expect("profiles"),
    )
    .expect("profiles parse")
}
fn observed(
    ex: &Exercise,
    skip: Option<(u64, u8)>,
    voice: Option<(u64, u8, Instrument, u8)>,
) -> Vec<ObservedHit> {
    ex.hits
        .iter()
        .filter(|h| Some((h.tick, h.note)) != skip)
        .map(|h| {
            let (instrument, note) = match voice {
                Some((tick, old, instrument, new_note)) if h.tick == tick && h.note == old => {
                    (instrument, new_note)
                }
                _ => (h.instrument, h.note),
            };
            ObservedHit {
                timestamp_ms: h.beat * 1000.0,
                instrument,
                articulation: h.articulation,
                velocity: h.velocity,
                source: InputSource::Midi,
                raw_note: Some(note),
                raw_channel: Some(h.channel),
            }
        })
        .collect()
}

#[test]
fn cymbal_fixture_parses_validates_metadata_and_scores_voices() {
    let ex = exercise("cymbals-4-4.mid");
    assert_eq!((ex.meter_numerator, ex.meter_denominator), (4, 4));
    assert!((ex.tempo_bpm - 60.0).abs() < 0.01);
    assert_eq!(ex.end_tick, 2 * 1920);
    // Bar 1: kick+ride on beat 1, ride on 3, closed hat on 2 and 4. Bar 2:
    // kick+crash on 1, closed hat on 2, open hat on 3, pedal hi-hat closure on 4.
    let summary: Vec<_> = ex
        .hits
        .iter()
        .map(|h| (h.tick, h.note, h.instrument, h.articulation))
        .collect();
    assert_eq!(
        summary,
        vec![
            (0, 36, Instrument::Kick, Articulation::Center),
            (0, 51, Instrument::Ride, Articulation::Unspecified),
            (480, 42, Instrument::ClosedHat, Articulation::Closed),
            (960, 51, Instrument::Ride, Articulation::Unspecified),
            (1440, 42, Instrument::ClosedHat, Articulation::Closed),
            (1920, 36, Instrument::Kick, Articulation::Center),
            (1920, 49, Instrument::Crash, Articulation::Unspecified),
            (2400, 42, Instrument::ClosedHat, Articulation::Closed),
            (2880, 46, Instrument::OpenHat, Articulation::Open),
            (3360, 44, Instrument::ClosedHat, Articulation::Pedal),
        ]
    );
    // GM 44 is a closed-hat strike with pedal articulation, so a ClosedHat
    // observation (keyboard/demo) matches it; open hat and ride/crash remain distinct.
    assert_eq!(
        Instrument::ClosedHat.matching_identity(),
        Instrument::ClosedHat
    );
    assert_eq!(Instrument::OpenHat.matching_identity(), Instrument::OpenHat);
    assert_eq!(Instrument::Ride.matching_identity(), Instrument::Ride);
    assert_eq!(Instrument::Crash.matching_identity(), Instrument::Crash);

    // Current input mapping: default bindings only cover kick/snare/hat; unbound
    // GM ride, crash and pedal hi-hat notes fall back to the GM drum map.
    let bindings = vec![rudiment_core::MidiBinding {
        note: 36,
        channel: 10,
        instrument: Instrument::Kick,
        articulation: Articulation::Center,
    }];
    assert_eq!(
        classify_midi(51, 10, &bindings),
        (Instrument::Ride, Articulation::Unspecified)
    );
    assert_eq!(
        classify_midi(49, 10, &bindings),
        (Instrument::Crash, Articulation::Unspecified)
    );
    assert_eq!(
        classify_midi(44, 10, &bindings),
        (Instrument::ClosedHat, Articulation::Pedal)
    );
    assert_eq!(
        classify_midi(46, 10, &bindings),
        (Instrument::OpenHat, Articulation::Open)
    );

    // Profile validation and exact reconciliation against the parsed MIDI.
    let catalogue = profiles();
    let profile = catalogue
        .profiles
        .iter()
        .find(|p| p.exercise_id == "fixture_cymbals_4_4")
        .expect("profile");
    validate_profile(profile).expect("cymbal profile validates");
    let evidence = MusicalEvidence::from_exercise(&ex);
    assert_eq!(
        reconcile_with_midi(profile, &evidence),
        Vec::new(),
        "profile reconciles with parsed cymbal fixture"
    );

    // Metadata and equipment: cymbals and hi-hat pedal are explicit requirements
    // with only an explicitly disclosed practice-pad fallback.
    let mut metadata = ExerciseMetadata::computed(
        "fixture_cymbals_4_4",
        60,
        ContentSource {
            kind: ContentSourceKind::Imported,
            owner: "Fixture".into(),
            provenance: "Issue #722 original non-catalogue fixture".into(),
        },
    );
    metadata.apply_overrides(MetadataOverrides {
        equipment: Some(EquipmentProfile {
            required: vec![
                Equipment::BassDrum,
                Equipment::BassDrumPedal,
                Equipment::HiHat,
                Equipment::HiHatPedal,
                Equipment::RideCymbal,
                Equipment::CrashCymbal,
            ],
            fallback: Some(EquipmentFallback {
                equipment: vec![Equipment::PracticePad],
                note: "Without the cymbal kit, tap the ride/crash pattern on a pad and say open/pedal out loud. The fallback gives no cymbal-kit evidence.".into(),
            }),
        }),
        ..Default::default()
    });
    validate_exercise(&metadata).expect("cymbal equipment metadata validates");
    let required = &metadata.equipment.required;
    for item in [
        Equipment::RideCymbal,
        Equipment::CrashCymbal,
        Equipment::HiHatPedal,
        Equipment::HiHat,
    ] {
        assert!(required.contains(&item), "missing required {item:?}");
    }
    let fallback = metadata
        .equipment
        .fallback
        .as_ref()
        .expect("explicit fallback");
    assert_eq!(fallback.equipment, vec![Equipment::PracticePad]);
    assert!(fallback.note.contains("no cymbal-kit evidence"));

    // Canonical scoring: perfect MIDI observation scores 100; replacing the
    // crash with a ride at the same tick is wrong-voice, not a match; dropping
    // the pedal closure lowers the score.
    let perfect = score_session(&ex.hits, &observed(&ex, None, None), 60.0, 0.0, 0.0);
    assert_eq!(perfect.score, Some(100.0));
    assert_eq!(perfect.missed + perfect.wrong_instrument, 0);
    let wrong = score_session(
        &ex.hits,
        &observed(&ex, None, Some((1920, 49, Instrument::Ride, 51))),
        60.0,
        0.0,
        0.0,
    );
    assert!(
        wrong.wrong_instrument >= 1,
        "crash expected but ride struck is wrong voice"
    );
    assert!(wrong.score.unwrap() < 100.0);
    assert!(
        wrong
            .results
            .iter()
            .any(|r| r.judgement == Judgement::WrongInstrument)
    );
    let missed_pedal = score_session(
        &ex.hits,
        &observed(&ex, Some((3360, 44)), None),
        60.0,
        0.0,
        0.0,
    );
    assert!(missed_pedal.missed >= 1);
    assert!(missed_pedal.score.unwrap() < 100.0);
}

#[test]
fn compound_6_8_fixture_keeps_two_dotted_quarter_pulses_and_two_bar_loop() {
    let ex = exercise("compound-6-8.mid");
    assert_eq!((ex.meter_numerator, ex.meter_denominator), (6, 8));
    // BPM unit: quarter note = 60 BPM, so each eighth lasts 0.5 quarter = 240 ticks.
    assert!((ex.tempo_bpm - 60.0).abs() < 0.01);
    assert_eq!(ex.ticks_per_beat, 480);
    assert_eq!(beats_per_bar(&ex), 3.0);
    assert_eq!(total_bars(&ex), 2);
    assert_eq!(exercise_beats(&ex), 6.0);
    assert_eq!(ex.end_tick, 2880);
    let expected_ticks: Vec<u64> = (0..2)
        .flat_map(|bar| (0..6).map(move |eighth| bar * 1440 + eighth * 240))
        .collect();
    assert_eq!(
        ex.hits.iter().map(|h| h.tick).collect::<Vec<_>>(),
        expected_ticks
    );
    // Six eighths per bar, with the two dotted-quarter pulses accented on
    // eighths 1 and 4 (beat offsets 0 and 1.5 quarter notes).
    for bar in 0..2 {
        let bar_hits: Vec<_> = ex.hits.iter().filter(|h| h.tick / 1440 == bar).collect();
        assert_eq!(bar_hits.len(), 6, "six eighths in bar {}", bar + 1);
        assert!(bar_hits[0].accent && bar_hits[3].accent);
        assert!(
            !bar_hits[1].accent
                && !bar_hits[2].accent
                && !bar_hits[4].accent
                && !bar_hits[5].accent
        );
        assert_eq!(bar_hits[0].beat, bar as f64 * 3.0);
        assert_eq!(bar_hits[3].beat, bar as f64 * 3.0 + 1.5);
    }
    // Profile validation and reconciliation in 6/8.
    let catalogue = profiles();
    let profile = catalogue
        .profiles
        .iter()
        .find(|p| p.exercise_id == "fixture_compound_6_8")
        .expect("profile");
    validate_profile(profile).expect("6/8 profile validates");
    // Regression: eighths 3-6 of a 6/8 bar are valid, but an onset at the
    // bar end (six eighth-note beat units) is still rejected.
    let mut off_bar = profile.clone();
    off_bar.expected_attacks[0].event.offset = rudiment_core::authoring::BeatOffset::new(6, 1);
    assert!(
        validate_profile(&off_bar).is_err(),
        "6/8 onset at the bar end must stay off-bar"
    );
    let evidence = MusicalEvidence::from_exercise(&ex);
    assert_eq!(reconcile_with_midi(profile, &evidence), Vec::new());

    // Count-in: one bar = 3 quarter-note beats = 3000 ms at 60 BPM; two bars = 6 beats.
    assert_eq!(CountIn::Bars(1).beats(beats_per_bar(&ex)), 3.0);
    assert_eq!(CountIn::Bars(2).beats(beats_per_bar(&ex)), 6.0);
    let restart = ExecutionStart::resolve(CountIn::Bars(1), false);
    assert_eq!(restart.preparation_beats(beats_per_bar(&ex)), 3.0);
    assert!((3.0f64 * 60_000.0 / 60.0 - 3000.0).abs() < 0.001);

    // Two-bar loop boundary: a looped pass repeats at beat 6 (tick 2880 = 6 s).
    let sequence = BarSequence::new(&ex, &[]);
    assert_eq!(sequence.bars(), &[0, 1]);
    assert_eq!(sequence.length(), 6.0);
    assert_eq!(sequence.pass_end(), 6.0);
    let looped = expanded_sequence_hits(&ex, &sequence, 2);
    assert_eq!(looped.len(), 24);
    assert_eq!(looped[0].beat, 0.0);
    assert_eq!(looped[11].beat, 5.5);
    assert_eq!(
        looped[12].beat, 6.0,
        "second loop starts at the two-bar boundary"
    );
    assert!(looped[12].id.ends_with("-loop2"));
    assert_eq!(looped[23].beat, 11.5);
    let perfect = score_session(&ex.hits, &observed(&ex, None, None), 60.0, 0.0, 0.0);
    assert_eq!(perfect.score, Some(100.0));
    let wrong_voice = score_session(
        &ex.hits,
        &observed(&ex, None, Some((0, 51, Instrument::Crash, 49))),
        60.0,
        0.0,
        0.0,
    );
    assert!(wrong_voice.wrong_instrument >= 1);
    assert!(wrong_voice.score.unwrap() < 100.0);
}
